use sqlx::{Pool, Sqlite, SqlitePool, Row};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use bigdecimal::BigDecimal;
use num_traits::Zero;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ArbitrageOpportunity {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub base_token: String,
    pub quote_token: String,
    pub dex_buy: String,
    pub dex_sell: String,
    pub buy_price: BigDecimal,
    pub sell_price: BigDecimal,
    pub price_difference: BigDecimal,
    pub price_difference_percentage: f64,
    pub trade_amount_usd: f64,
    pub estimated_profit_usd: f64,
    pub estimated_gas_cost_usd: f64,
    pub net_profit_usd: f64,
    pub is_profitable: bool,
    pub block_number: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PriceSnapshot {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub token_pair: String,
    pub dex_name: String,
    pub price: BigDecimal,
    pub liquidity_usd: Option<f64>,
    pub block_number: i64,
}

pub struct Database {
    pool: Pool<Sqlite>,
}

impl Database {
    pub async fn new(database_url: &str) -> Result<Self> {
        let pool = SqlitePool::connect(database_url).await?;
        let db = Self { pool };
        db.migrate().await?;
        Ok(db)
    }

    pub async fn migrate(&self) -> Result<()> {
        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS arbitrage_opportunities (
                id TEXT PRIMARY KEY,
                timestamp TEXT NOT NULL,
                base_token TEXT NOT NULL,
                quote_token TEXT NOT NULL,
                dex_buy TEXT NOT NULL,
                dex_sell TEXT NOT NULL,
                buy_price TEXT NOT NULL,
                sell_price TEXT NOT NULL,
                price_difference TEXT NOT NULL,
                price_difference_percentage REAL NOT NULL,
                trade_amount_usd REAL NOT NULL,
                estimated_profit_usd REAL NOT NULL,
                estimated_gas_cost_usd REAL NOT NULL,
                net_profit_usd REAL NOT NULL,
                is_profitable BOOLEAN NOT NULL,
                block_number INTEGER NOT NULL
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS price_snapshots (
                id TEXT PRIMARY KEY,
                timestamp TEXT NOT NULL,
                token_pair TEXT NOT NULL,
                dex_name TEXT NOT NULL,
                price TEXT NOT NULL,
                liquidity_usd REAL,
                block_number INTEGER NOT NULL
            )
            "#,
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE INDEX IF NOT EXISTS idx_arbitrage_timestamp 
            ON arbitrage_opportunities(timestamp)
            "#,
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE INDEX IF NOT EXISTS idx_arbitrage_profitable 
            ON arbitrage_opportunities(is_profitable, timestamp)
            "#,
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE INDEX IF NOT EXISTS idx_price_snapshots_timestamp 
            ON price_snapshots(timestamp)
            "#,
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            CREATE INDEX IF NOT EXISTS idx_price_snapshots_token_dex 
            ON price_snapshots(token_pair, dex_name, timestamp)
            "#,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn save_arbitrage_opportunity(&self, opportunity: &ArbitrageOpportunity) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO arbitrage_opportunities (
                id, timestamp, base_token, quote_token, dex_buy, dex_sell,
                buy_price, sell_price, price_difference, price_difference_percentage,
                trade_amount_usd, estimated_profit_usd, estimated_gas_cost_usd,
                net_profit_usd, is_profitable, block_number
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&opportunity.id)
        .bind(&opportunity.timestamp)
        .bind(&opportunity.base_token)
        .bind(&opportunity.quote_token)
        .bind(&opportunity.dex_buy)
        .bind(&opportunity.dex_sell)
        .bind(&opportunity.buy_price.to_string())
        .bind(&opportunity.sell_price.to_string())
        .bind(&opportunity.price_difference.to_string())
        .bind(opportunity.price_difference_percentage)
        .bind(opportunity.trade_amount_usd)
        .bind(opportunity.estimated_profit_usd)
        .bind(opportunity.estimated_gas_cost_usd)
        .bind(opportunity.net_profit_usd)
        .bind(opportunity.is_profitable)
        .bind(opportunity.block_number)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn save_price_snapshot(&self, snapshot: &PriceSnapshot) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO price_snapshots (
                id, timestamp, token_pair, dex_name, price, liquidity_usd, block_number
            ) VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&snapshot.id)
        .bind(&snapshot.timestamp)
        .bind(&snapshot.token_pair)
        .bind(&snapshot.dex_name)
        .bind(&snapshot.price.to_string())
        .bind(snapshot.liquidity_usd)
        .bind(snapshot.block_number)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn get_recent_arbitrage_opportunities(
        &self,
        limit: u32,
        profitable_only: bool,
    ) -> Result<Vec<ArbitrageOpportunity>> {
        let query = if profitable_only {
            r#"
            SELECT * FROM arbitrage_opportunities 
            WHERE is_profitable = true 
            ORDER BY timestamp DESC 
            LIMIT ?
            "#
        } else {
            r#"
            SELECT * FROM arbitrage_opportunities 
            ORDER BY timestamp DESC 
            LIMIT ?
            "#
        };

        let rows = sqlx::query(query)
            .bind(limit as i64)
            .fetch_all(&self.pool)
            .await?;

        let mut opportunities = Vec::new();
        for row in rows {
            let opportunity = ArbitrageOpportunity {
                id: row.get("id"),
                timestamp: DateTime::parse_from_rfc3339(&row.get::<String, _>("timestamp"))?.with_timezone(&Utc),
                base_token: row.get("base_token"),
                quote_token: row.get("quote_token"),
                dex_buy: row.get("dex_buy"),
                dex_sell: row.get("dex_sell"),
                buy_price: row.get::<String, _>("buy_price").parse()?,
                sell_price: row.get::<String, _>("sell_price").parse()?,
                price_difference: row.get::<String, _>("price_difference").parse()?,
                price_difference_percentage: row.get("price_difference_percentage"),
                trade_amount_usd: row.get("trade_amount_usd"),
                estimated_profit_usd: row.get("estimated_profit_usd"),
                estimated_gas_cost_usd: row.get("estimated_gas_cost_usd"),
                net_profit_usd: row.get("net_profit_usd"),
                is_profitable: row.get("is_profitable"),
                block_number: row.get("block_number"),
            };
            opportunities.push(opportunity);
        }

        Ok(opportunities)
    }

    pub async fn get_price_history(
        &self,
        token_pair: &str,
        dex_name: &str,
        hours: u32,
    ) -> Result<Vec<PriceSnapshot>> {
        let rows = sqlx::query(
            r#"
            SELECT * FROM price_snapshots 
            WHERE token_pair = ? AND dex_name = ? 
            AND datetime(timestamp) >= datetime('now', '-' || ? || ' hours')
            ORDER BY timestamp DESC
            "#,
        )
        .bind(token_pair)
        .bind(dex_name)
        .bind(hours as i64)
        .fetch_all(&self.pool)
        .await?;

        let mut snapshots = Vec::new();
        for row in rows {
            let snapshot = PriceSnapshot {
                id: row.get("id"),
                timestamp: DateTime::parse_from_rfc3339(&row.get::<String, _>("timestamp"))?.with_timezone(&Utc),
                token_pair: row.get("token_pair"),
                dex_name: row.get("dex_name"),
                price: row.get::<String, _>("price").parse()?,
                liquidity_usd: row.get("liquidity_usd"),
                block_number: row.get("block_number"),
            };
            snapshots.push(snapshot);
        }

        Ok(snapshots)
    }

    pub async fn get_profit_stats(&self, days: u32) -> Result<ProfitStats> {
        let row = sqlx::query(
            r#"
            SELECT 
                COUNT(*) as total_opportunities,
                COUNT(CASE WHEN is_profitable = true THEN 1 END) as profitable_opportunities,
                AVG(CASE WHEN is_profitable = true THEN net_profit_usd END) as avg_profit,
                MAX(CASE WHEN is_profitable = true THEN net_profit_usd END) as max_profit,
                SUM(CASE WHEN is_profitable = true THEN net_profit_usd END) as total_profit
            FROM arbitrage_opportunities 
            WHERE datetime(timestamp) >= datetime('now', '-' || ? || ' days')
            "#,
        )
        .bind(days as i64)
        .fetch_one(&self.pool)
        .await?;

        let stats = ProfitStats {
            total_opportunities: row.get::<i64, _>("total_opportunities") as u64,
            profitable_opportunities: row.get::<i64, _>("profitable_opportunities") as u64,
            avg_profit: row.get("avg_profit"),
            max_profit: row.get("max_profit"),
            total_profit: row.get("total_profit"),
        };

        Ok(stats)
    }

    pub async fn cleanup_old_data(&self, days_to_keep: u32) -> Result<u64> {
        let result = sqlx::query(
            r#"
            DELETE FROM arbitrage_opportunities 
            WHERE datetime(timestamp) < datetime('now', '-' || ? || ' days')
            "#,
        )
        .bind(days_to_keep as i64)
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            DELETE FROM price_snapshots 
            WHERE datetime(timestamp) < datetime('now', '-' || ? || ' days')
            "#,
        )
        .bind(days_to_keep as i64)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfitStats {
    pub total_opportunities: u64,
    pub profitable_opportunities: u64,
    pub avg_profit: Option<f64>,
    pub max_profit: Option<f64>,
    pub total_profit: Option<f64>,
}

impl ArbitrageOpportunity {
    pub fn new(
        base_token: String,
        quote_token: String,
        dex_buy: String,
        dex_sell: String,
        buy_price: BigDecimal,
        sell_price: BigDecimal,
        trade_amount_usd: f64,
        estimated_gas_cost_usd: f64,
        block_number: i64,
    ) -> Self {
        let price_difference = &sell_price - &buy_price;
        let price_difference_percentage = if buy_price.is_zero() {
            0.0
        } else {
            (price_difference.clone() / &buy_price).to_string().parse::<f64>().unwrap_or(0.0) * 100.0
        };

        let estimated_profit_usd = price_difference.to_string().parse::<f64>().unwrap_or(0.0) * trade_amount_usd;
        let net_profit_usd = estimated_profit_usd - estimated_gas_cost_usd;
        let is_profitable = net_profit_usd > 0.0;

        Self {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            base_token,
            quote_token,
            dex_buy,
            dex_sell,
            buy_price,
            sell_price,
            price_difference,
            price_difference_percentage,
            trade_amount_usd,
            estimated_profit_usd,
            estimated_gas_cost_usd,
            net_profit_usd,
            is_profitable,
            block_number,
        }
    }
}

impl PriceSnapshot {
    pub fn new(
        token_pair: String,
        dex_name: String,
        price: BigDecimal,
        liquidity_usd: Option<f64>,
        block_number: i64,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            token_pair,
            dex_name,
            price,
            liquidity_usd,
            block_number,
        }
    }
}
