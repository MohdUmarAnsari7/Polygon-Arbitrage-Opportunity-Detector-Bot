use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use anyhow::Result;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub network: NetworkConfig,
    pub dexes: HashMap<String, DexConfig>,
    pub tokens: HashMap<String, TokenConfig>,
    pub trading: TradingConfig,
    pub database: DatabaseConfig,
    pub logging: LoggingConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NetworkConfig {
    pub rpc_url: String,
    pub chain_id: u64,
    pub gas_price_gwei: f64,
    pub gas_limit: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DexConfig {
    pub name: String,
    pub router_address: String,
    pub factory_address: String,
    pub dex_type: String,
    pub fee_tier: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TokenConfig {
    pub symbol: String,
    pub address: String,
    pub decimals: u8,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TradingConfig {
    pub token_pairs: Vec<TokenPair>,
    pub trade_amount_usd: f64,
    pub minimum_profit_threshold_usd: f64,
    pub minimum_profit_percentage: f64,
    pub check_interval_seconds: u64,
    pub slippage_tolerance: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TokenPair {
    pub base_token: String,
    pub quote_token: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DatabaseConfig {
    pub database_url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LoggingConfig {
    pub level: String,
    pub file_path: Option<String>,
}

impl Config {
    pub fn from_file(config_path: &str) -> Result<Self> {
        let config_str = std::fs::read_to_string(config_path)?;
        let config: Config = toml::from_str(&config_str)?;
        Ok(config)
    }


    pub fn validate(&self) -> Result<()> {
        if self.network.rpc_url.is_empty() {
            return Err(anyhow::anyhow!("RPC URL cannot be empty"));
        }
        if self.network.chain_id == 0 {
            return Err(anyhow::anyhow!("Chain ID must be specified"));
        }
        if self.dexes.len() < 2 {
            return Err(anyhow::anyhow!("At least 2 DEXes required"));
        }
        if self.trading.token_pairs.is_empty() {
            return Err(anyhow::anyhow!("At least one token pair required"));
        }
        for pair in &self.trading.token_pairs {
            if !self.tokens.contains_key(&pair.base_token) {
                return Err(anyhow::anyhow!("Base token '{}' not found", pair.base_token));
            }
            if !self.tokens.contains_key(&pair.quote_token) {
                return Err(anyhow::anyhow!("Quote token '{}' not found", pair.quote_token));
            }
        }
        if self.trading.trade_amount_usd <= 0.0 {
            return Err(anyhow::anyhow!("Trade amount must be positive"));
        }
        if self.trading.minimum_profit_threshold_usd < 0.0 {
            return Err(anyhow::anyhow!("Minimum profit threshold cannot be negative"));
        }
        if self.trading.check_interval_seconds == 0 {
            return Err(anyhow::anyhow!("Check interval must be positive"));
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut dexes = HashMap::new();
        dexes.insert("quickswap".to_string(), DexConfig {
            name: "QuickSwap".to_string(),
            router_address: "0xa5E0829CaCEd8fFDD4De3c43696c57F7D7A678ff".to_string(),
            factory_address: "0x5757371414417b8C6CAad45bAeF941aBc7d3Ab32".to_string(),
            dex_type: "uniswap_v2".to_string(),
            fee_tier: None,
        });
        dexes.insert("sushiswap".to_string(), DexConfig {
            name: "SushiSwap".to_string(),
            router_address: "0x1b02dA8Cb0d097eB8D57A175b88c7D8b47997506".to_string(),
            factory_address: "0xc35DADB65012eC5796536bD9864eD8773aBc74C4".to_string(),
            dex_type: "uniswap_v2".to_string(),
            fee_tier: None,
        });

        let mut tokens = HashMap::new();
        tokens.insert("WETH".to_string(), TokenConfig {
            symbol: "WETH".to_string(),
            address: "0x7ceB23fD6bC0adD59E62ac25578270cFf1b9f619".to_string(),
            decimals: 18,
        });
        tokens.insert("USDC".to_string(), TokenConfig {
            symbol: "USDC".to_string(),
            address: "0x2791Bca1f2de4661ED88A30C99A7a9449Aa84174".to_string(),
            decimals: 6,
        });
        tokens.insert("WBTC".to_string(), TokenConfig {
            symbol: "WBTC".to_string(),
            address: "0x1BFD67037B42Cf73acF2047067bd4F2C47D9BfD6".to_string(),
            decimals: 8,
        });

        Self {
            network: NetworkConfig {
                rpc_url: "https://polygon-rpc.com".to_string(),
                chain_id: 137,
                gas_price_gwei: 30.0,
                gas_limit: 200000,
            },
            dexes,
            tokens,
            trading: TradingConfig {
                token_pairs: vec![
                    TokenPair {
                        base_token: "WETH".to_string(),
                        quote_token: "USDC".to_string(),
                    },
                    TokenPair {
                        base_token: "WBTC".to_string(),
                        quote_token: "USDC".to_string(),
                    },
                ],
                trade_amount_usd: 1000.0,
                minimum_profit_threshold_usd: 5.0,
                minimum_profit_percentage: 0.5,
                check_interval_seconds: 30,
                slippage_tolerance: 0.5,
            },
            database: DatabaseConfig {
                database_url: "sqlite:arbitrage_opportunities.db".to_string(),
            },
            logging: LoggingConfig {
                level: "info".to_string(),
                file_path: Some("arbitrage_bot.log".to_string()),
            },
        }
    }
}
