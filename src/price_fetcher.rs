use ethers::{
    providers::{Http, Provider, Middleware},
    types::U256,
};
use anyhow::Result;
use std::sync::Arc;
use std::collections::HashMap;
use num_traits::Zero;

use crate::config::{Config, TokenConfig};
use crate::dex::{DexManager, TokenPrice, UniswapV2Fetcher};
use crate::database::{Database, PriceSnapshot};

#[derive(Debug, Clone)]
pub struct PriceFetchResult {
    pub dex_name: String,
    pub price: TokenPrice,
    pub base_token: String,
    pub quote_token: String,
}

pub struct PriceFetcherService {
    config: Config,
    dex_manager: DexManager,
    provider: Arc<Provider<Http>>,
    database: Arc<Database>,
}

impl PriceFetcherService {
    pub async fn new(config: Config, database: Arc<Database>) -> Result<Self> {
        let provider = Arc::new(Provider::<Http>::try_from(&config.network.rpc_url)?);
        let mut dex_manager = DexManager::new();

        // Initialize DEX fetchers based on configuration
        for (_dex_key, dex_config) in &config.dexes {
            match dex_config.dex_type.as_str() {
                "uniswap_v2" => {
                    let fetcher = UniswapV2Fetcher::new(provider.clone(), dex_config.clone()).await?;
                    dex_manager.add_fetcher(Box::new(fetcher));
                    log::info!("Initialized Uniswap V2 fetcher for {}", dex_config.name);
                }
                "uniswap_v3" => {
                    // TODO: Implement Uniswap V3 fetcher
                    log::warn!("Uniswap V3 fetcher not yet implemented for {}", dex_config.name);
                }
                _ => {
                    log::warn!("Unknown DEX type '{}' for {}", dex_config.dex_type, dex_config.name);
                }
            }
        }

        Ok(Self {
            config,
            dex_manager,
            provider,
            database,
        })
    }

    pub async fn fetch_all_prices(&self) -> Result<Vec<PriceFetchResult>> {
        let mut all_results = Vec::new();

        for token_pair in &self.config.trading.token_pairs {
            let base_token = self.config.tokens.get(&token_pair.base_token)
                .ok_or_else(|| anyhow::anyhow!("Base token '{}' not found in configuration", token_pair.base_token))?;
            let quote_token = self.config.tokens.get(&token_pair.quote_token)
                .ok_or_else(|| anyhow::anyhow!("Quote token '{}' not found in configuration", token_pair.quote_token))?;

            // Calculate amount to trade based on USD value
            let trade_amount = self.calculate_trade_amount(base_token, self.config.trading.trade_amount_usd);

            log::info!("Fetching prices for {}/{} pair", token_pair.base_token, token_pair.quote_token);

            match self.dex_manager.get_all_prices(base_token, quote_token, trade_amount).await {
                Ok(prices) => {
                    for (dex_name, price) in prices {
                        let result = PriceFetchResult {
                            dex_name: dex_name.clone(),
                            price: price.clone(),
                            base_token: token_pair.base_token.clone(),
                            quote_token: token_pair.quote_token.clone(),
                        };
                        all_results.push(result);

                        // Save price snapshot to database
                        let token_pair_str = format!("{}/{}", token_pair.base_token, token_pair.quote_token);
                        let snapshot = PriceSnapshot::new(
                            token_pair_str,
                            dex_name,
                            price.price,
                            price.liquidity_usd,
                            price.block_number as i64,
                        );

                        if let Err(e) = self.database.save_price_snapshot(&snapshot).await {
                            log::error!("Failed to save price snapshot: {}", e);
                        }
                    }
                }
                Err(e) => {
                    log::error!("Failed to fetch prices for {}/{}: {}", 
                               token_pair.base_token, token_pair.quote_token, e);
                }
            }
        }

        Ok(all_results)
    }

    pub async fn fetch_price_for_pair(
        &self,
        base_token_symbol: &str,
        quote_token_symbol: &str,
    ) -> Result<Vec<PriceFetchResult>> {
        let base_token = self.config.tokens.get(base_token_symbol)
            .ok_or_else(|| anyhow::anyhow!("Base token '{}' not found in configuration", base_token_symbol))?;
        let quote_token = self.config.tokens.get(quote_token_symbol)
            .ok_or_else(|| anyhow::anyhow!("Quote token '{}' not found in configuration", quote_token_symbol))?;

        let trade_amount = self.calculate_trade_amount(base_token, self.config.trading.trade_amount_usd);

        let prices = self.dex_manager.get_all_prices(base_token, quote_token, trade_amount).await?;
        let mut results = Vec::new();

        for (dex_name, price) in prices {
            let result = PriceFetchResult {
                dex_name,
                price,
                base_token: base_token_symbol.to_string(),
                quote_token: quote_token_symbol.to_string(),
            };
            results.push(result);
        }

        Ok(results)
    }

    pub async fn get_current_gas_price(&self) -> Result<U256> {
        let gas_price = self.provider.get_gas_price().await?;
        Ok(gas_price)
    }

    pub async fn estimate_gas_cost(&self) -> Result<f64> {
        let gas_price = self.get_current_gas_price().await?;
        let gas_price_gwei = gas_price.as_u64() as f64 / 1_000_000_000.0;
        let gas_limit = self.config.network.gas_limit as f64;
        
        // Simple gas cost calculation (would need MATIC/USD price in real implementation)
        // Assuming 1 MATIC = $0.80 for estimation
        let matic_usd_price = 0.80;
        let gas_cost_matic = (gas_price_gwei * gas_limit) / 1_000_000_000.0;
        let gas_cost_usd = gas_cost_matic * matic_usd_price;

        Ok(gas_cost_usd)
    }

    fn calculate_trade_amount(&self, token: &TokenConfig, usd_amount: f64) -> U256 {
        // For simplification, assume 1:1 USD ratio for stablecoins
        // In a real implementation, you would fetch the current token price
        let amount = match token.symbol.as_str() {
            "USDC" | "USDT" | "DAI" => {
                usd_amount * 10f64.powi(token.decimals as i32)
            }
            "WETH" => {
                // Assume ETH price (would need price oracle in real implementation)
                let eth_price = 2000.0; // $2000 per ETH
                (usd_amount / eth_price) * 10f64.powi(token.decimals as i32)
            }
            "WBTC" => {
                // Assume BTC price (would need price oracle in real implementation)
                let btc_price = 45000.0; // $45000 per BTC
                (usd_amount / btc_price) * 10f64.powi(token.decimals as i32)
            }
            "MATIC" => {
                // Assume MATIC price
                let matic_price = 0.80; // $0.80 per MATIC
                (usd_amount / matic_price) * 10f64.powi(token.decimals as i32)
            }
            _ => {
                // Default to 1:1 ratio
                usd_amount * 10f64.powi(token.decimals as i32)
            }
        };

        U256::from(amount as u128)
    }

    pub fn group_prices_by_pair<'a>(&self, results: &'a [PriceFetchResult]) -> HashMap<String, Vec<&'a PriceFetchResult>> {
        let mut grouped = HashMap::new();
        
        for result in results {
            let pair_key = format!("{}/{}", result.base_token, result.quote_token);
            grouped.entry(pair_key).or_insert_with(Vec::new).push(result);
        }

        grouped
    }

    pub async fn get_latest_prices_for_pair(
        &self,
        base_token: &str,
        quote_token: &str,
        hours: u32,
    ) -> Result<HashMap<String, Vec<PriceSnapshot>>> {
        let token_pair = format!("{}/{}", base_token, quote_token);
        let mut dex_prices = HashMap::new();

        for (_dex_key, dex_config) in &self.config.dexes {
            match self.database.get_price_history(&token_pair, &dex_config.name, hours).await {
                Ok(snapshots) => {
                    dex_prices.insert(dex_config.name.clone(), snapshots);
                }
                Err(e) => {
                    log::warn!("Failed to get price history for {} on {}: {}", 
                              token_pair, dex_config.name, e);
                }
            }
        }

        Ok(dex_prices)
    }

    pub fn validate_price_data<'a>(&self, results: &'a [PriceFetchResult]) -> Vec<&'a PriceFetchResult> {
        results
            .iter()
            .filter(|result| {
                // Filter out obviously invalid prices
                if result.price.price.is_zero() {
                    log::warn!("Zero price detected for {} on {}", 
                              format!("{}/{}", result.base_token, result.quote_token), 
                              result.dex_name);
                    return false;
                }

                // Add more validation rules as needed
                true
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn test_group_prices_by_pair() {
        // This would require setting up test data
        // Implementation depends on your testing strategy
    }
}
