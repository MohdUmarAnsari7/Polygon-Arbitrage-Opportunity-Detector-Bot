use ethers::{
    abi::Abi,
    contract::Contract,
    providers::{Http, Middleware, Provider},
    types::{Address, U256},
};
use anyhow::Result;
use bigdecimal::BigDecimal;
use num_bigint::BigInt;
use num_traits::Zero;
use serde_json::json;
use std::sync::Arc;

use crate::config::{DexConfig, TokenConfig};

#[derive(Debug, Clone)]
pub struct TokenPrice {
    pub price: BigDecimal,
    pub liquidity_usd: Option<f64>,
    pub block_number: u64,
}

#[async_trait::async_trait]
pub trait DexPriceFetcher: Send + Sync {
    async fn get_token_price(
        &self,
        base_token: &TokenConfig,
        quote_token: &TokenConfig,
        amount: U256,
    ) -> Result<TokenPrice>;
    
    fn get_dex_name(&self) -> String;
}

pub struct UniswapV2Fetcher {
    provider: Arc<Provider<Http>>,
    dex_config: DexConfig,
    router_contract: Contract<Provider<Http>>,
    factory_contract: Contract<Provider<Http>>,
}

impl UniswapV2Fetcher {
    pub async fn new(provider: Arc<Provider<Http>>, dex_config: DexConfig) -> Result<Self> {
        let router_address: Address = dex_config.router_address.parse()?;
        let factory_address: Address = dex_config.factory_address.parse()?;

        let router_abi = get_uniswap_v2_router_abi();
        let factory_abi = get_uniswap_v2_factory_abi();

        let router_contract = Contract::new(router_address, router_abi, provider.clone());
        let factory_contract = Contract::new(factory_address, factory_abi, provider.clone());

        Ok(Self {
            provider,
            dex_config,
            router_contract,
            factory_contract,
        })
    }

    async fn get_pair_address(
        &self,
        token_a: &Address,
        token_b: &Address,
    ) -> Result<Option<Address>> {
        let pair_address: Address = self
            .factory_contract
            .method::<_, Address>("getPair", (*token_a, *token_b))?
            .call()
            .await?;

        if pair_address == Address::zero() {
            Ok(None)
        } else {
            Ok(Some(pair_address))
        }
    }

    async fn get_reserves(&self, pair_address: Address) -> Result<(U256, U256, u32)> {
        let pair_abi = get_uniswap_v2_pair_abi();
        let pair_contract = Contract::new(pair_address, pair_abi, self.provider.clone());

        let (reserve0, reserve1, block_timestamp_last): (U256, U256, u32) = pair_contract
            .method::<_, (U256, U256, u32)>("getReserves", ())?
            .call()
            .await?;

        Ok((reserve0, reserve1, block_timestamp_last))
    }

    async fn get_token0(&self, pair_address: Address) -> Result<Address> {
        let pair_abi = get_uniswap_v2_pair_abi();
        let pair_contract = Contract::new(pair_address, pair_abi, self.provider.clone());

        let token0: Address = pair_contract
            .method::<_, Address>("token0", ())?
            .call()
            .await?;

        Ok(token0)
    }
}

#[async_trait::async_trait]
impl DexPriceFetcher for UniswapV2Fetcher {
    async fn get_token_price(
        &self,
        base_token: &TokenConfig,
        quote_token: &TokenConfig,
        amount: U256,
    ) -> Result<TokenPrice> {
        let base_address: Address = base_token.address.parse()?;
        let quote_address: Address = quote_token.address.parse()?;

        // Get pair address
        let pair_address = match self.get_pair_address(&base_address, &quote_address).await? {
            Some(addr) => addr,
            None => return Err(anyhow::anyhow!("No pair found for tokens")),
        };

        // Get reserves
        let (reserve0, reserve1, _) = self.get_reserves(pair_address).await?;

        // Determine which token is token0
        let token0 = self.get_token0(pair_address).await?;
        let (base_reserve, quote_reserve) = if token0 == base_address {
            (reserve0, reserve1)
        } else {
            (reserve1, reserve0)
        };

        // Calculate price using x * y = k formula
        // For getting quote amount: quote_out = (amount_in * quote_reserve) / (base_reserve + amount_in)
        let amount_out = if base_reserve.is_zero() {
            U256::zero()
        } else {
            let numerator = amount * quote_reserve;
            let denominator = base_reserve + amount;
            numerator / denominator
        };

        // Convert to price per unit
        let base_decimals = BigInt::from(10u64.pow(base_token.decimals as u32));
        let quote_decimals = BigInt::from(10u64.pow(quote_token.decimals as u32));
        
        let amount_normalized = BigDecimal::from(BigInt::from(amount.as_u128() as u64)) / BigDecimal::from(base_decimals);
        let amount_out_normalized = BigDecimal::from(BigInt::from(amount_out.as_u128() as u64)) / BigDecimal::from(quote_decimals);

        let price = if amount_normalized.is_zero() {
            BigDecimal::from(0)
        } else {
            amount_out_normalized / amount_normalized
        };

        let block_number = self.provider.get_block_number().await?.as_u64();

        // Calculate liquidity in USD (simplified - would need price oracle in real implementation)
        let liquidity_usd = None; // TODO: Implement proper liquidity calculation

        Ok(TokenPrice {
            price,
            liquidity_usd,
            block_number,
        })
    }

    fn get_dex_name(&self) -> String {
        self.dex_config.name.clone()
    }
}

pub struct DexManager {
    fetchers: Vec<Box<dyn DexPriceFetcher>>,
}

impl DexManager {
    pub fn new() -> Self {
        Self {
            fetchers: Vec::new(),
        }
    }

    pub fn add_fetcher(&mut self, fetcher: Box<dyn DexPriceFetcher>) {
        self.fetchers.push(fetcher);
    }

    pub async fn get_all_prices(
        &self,
        base_token: &TokenConfig,
        quote_token: &TokenConfig,
        amount: U256,
    ) -> Result<Vec<(String, TokenPrice)>> {
        let mut prices = Vec::new();

        for fetcher in &self.fetchers {
            match fetcher.get_token_price(base_token, quote_token, amount).await {
                Ok(price) => {
                    prices.push((fetcher.get_dex_name(), price));
                }
                Err(e) => {
                    log::warn!("Failed to get price from {}: {}", fetcher.get_dex_name(), e);
                }
            }
        }

        Ok(prices)
    }
}

// ABI definitions for Uniswap V2 contracts
fn get_uniswap_v2_router_abi() -> Abi {
    serde_json::from_value(json!([
        {
            "inputs": [
                {"internalType": "uint256", "name": "amountIn", "type": "uint256"},
                {"internalType": "address[]", "name": "path", "type": "address[]"}
            ],
            "name": "getAmountsOut",
            "outputs": [
                {"internalType": "uint256[]", "name": "amounts", "type": "uint256[]"}
            ],
            "stateMutability": "view",
            "type": "function"
        },
        {
            "inputs": [],
            "name": "factory",
            "outputs": [
                {"internalType": "address", "name": "", "type": "address"}
            ],
            "stateMutability": "view",
            "type": "function"
        }
    ]))
    .expect("Failed to parse router ABI")
}

fn get_uniswap_v2_factory_abi() -> Abi {
    serde_json::from_value(json!([
        {
            "inputs": [
                {"internalType": "address", "name": "tokenA", "type": "address"},
                {"internalType": "address", "name": "tokenB", "type": "address"}
            ],
            "name": "getPair",
            "outputs": [
                {"internalType": "address", "name": "pair", "type": "address"}
            ],
            "stateMutability": "view",
            "type": "function"
        }
    ]))
    .expect("Failed to parse factory ABI")
}

fn get_uniswap_v2_pair_abi() -> Abi {
    serde_json::from_value(json!([
        {
            "inputs": [],
            "name": "getReserves",
            "outputs": [
                {"internalType": "uint112", "name": "reserve0", "type": "uint112"},
                {"internalType": "uint112", "name": "reserve1", "type": "uint112"},
                {"internalType": "uint32", "name": "blockTimestampLast", "type": "uint32"}
            ],
            "stateMutability": "view",
            "type": "function"
        },
        {
            "inputs": [],
            "name": "token0",
            "outputs": [
                {"internalType": "address", "name": "", "type": "address"}
            ],
            "stateMutability": "view",
            "type": "function"
        },
        {
            "inputs": [],
            "name": "token1",
            "outputs": [
                {"internalType": "address", "name": "", "type": "address"}
            ],
            "stateMutability": "view",
            "type": "function"
        }
    ]))
    .expect("Failed to parse pair ABI")
}

// Utility functions
pub fn calculate_amount_from_usd(usd_amount: f64, decimals: u8) -> U256 {
    let scaled_amount = usd_amount * 10f64.powi(decimals as i32);
    U256::from(scaled_amount as u64)
}

pub fn format_token_amount(amount: U256, decimals: u8) -> BigDecimal {
    let divisor = BigInt::from(10u64.pow(decimals as u32));
    let amount_big = BigInt::from(amount.as_u128() as u64);
    BigDecimal::from(amount_big) / BigDecimal::from(divisor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_amount_from_usd() {
        let amount = calculate_amount_from_usd(1000.0, 6); // USDC has 6 decimals
        assert_eq!(amount, U256::from(1000000000u64));
    }

    #[test]
    fn test_format_token_amount() {
        let amount = U256::from(1000000000u64);
        let formatted = format_token_amount(amount, 6);
        assert_eq!(formatted.to_string(), "1000");
    }
}
