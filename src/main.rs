pub mod config;
pub mod database;
pub mod dex;
pub mod price_fetcher;
pub mod arbitrage;

use anyhow::Result;
use log::{info, error, warn};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::sleep;

use config::Config;
use database::Database;
use price_fetcher::PriceFetcherService;
use arbitrage::ArbitrageDetector;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    env_logger::Builder::from_default_env()
        .filter_level(log::LevelFilter::Info)
        .init();

    info!("🚀 Starting Polygon Arbitrage Bot");

    let config = load_configuration()?;
    config.validate()?; 
    info!("✅ Configuration validated");

    let database = Arc::new(Database::new(&config.database.database_url).await?);
    info!("🗄️ Database initialized");

    let price_fetcher = PriceFetcherService::new(config.clone(), database.clone()).await?;
    let arbitrage_detector = ArbitrageDetector::new(config.clone());
    info!("💱 Services initialized");

    let check_interval = Duration::from_secs(config.trading.check_interval_seconds);
    info!("⏰ Starting bot loop ({}s intervals)", config.trading.check_interval_seconds);

    let mut iteration_count = 0u64;
    loop {
        iteration_count += 1;
        info!("🔄 Iteration #{}", iteration_count);

        match run_arbitrage_check(&price_fetcher, &arbitrage_detector, &database).await {
            Ok(count) => {
                if count == 0 {
                    info!("📊 No opportunities found");
                } else {
                    info!("🎯 Found {} opportunities", count);
                }
            }
            Err(e) => error!("❌ Check failed: {}", e),
        }

        if iteration_count % 100 == 0 {
            if let Ok(deleted) = database.cleanup_old_data(30).await {
                info!("🧹 Cleaned {} old records", deleted);
            }
        }

        sleep(check_interval).await;
    }
}

pub async fn run_arbitrage_check(
    price_fetcher: &PriceFetcherService,
    arbitrage_detector: &ArbitrageDetector,
    database: &Arc<Database>,
) -> Result<usize> {
    let price_results = price_fetcher.fetch_all_prices().await?;
    
    if price_results.is_empty() {
        warn!("⚠️ No price data received");
        return Ok(0);
    }
    
    let _valid_prices = price_fetcher.validate_price_data(&price_results);
    let estimated_gas_cost = price_fetcher.estimate_gas_cost().await.unwrap_or(10.0);
    let opportunities = arbitrage_detector.detect_opportunities(&price_results, estimated_gas_cost)?;
    
    let mut profitable_count = 0;
    
    for opportunity in opportunities {
        if opportunity.is_profitable {
            profitable_count += 1;
            info!("\n{}", arbitrage_detector.format_opportunity_summary(&opportunity));
            
            let db_opportunity = (&opportunity).into();
            if let Err(e) = database.save_arbitrage_opportunity(&db_opportunity).await {
                error!("❌ Failed to save opportunity: {}", e);
            }
        }
    }
    
    Ok(profitable_count)
}

fn load_configuration() -> Result<Config> {
    match Config::from_file("config.toml") {
        Ok(config) => {
            info!("📋 Configuration loaded from file");
            Ok(config)
        }
        Err(e) => {
            warn!("⚠️ Failed to load config file: {}", e);
            info!("📋 Using default configuration");
            Ok(Config::default())
        }
    }
}
