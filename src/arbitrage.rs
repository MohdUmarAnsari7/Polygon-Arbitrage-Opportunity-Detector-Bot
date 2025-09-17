use anyhow::Result;
use bigdecimal::BigDecimal;
use log::info;
use num_traits::Zero;
use std::collections::HashMap;
use crate::config::Config;
use crate::price_fetcher::PriceFetchResult;
use crate::database::ArbitrageOpportunity;

#[derive(Debug, Clone)]
pub struct ArbitrageSignal {
    pub base_token: String,
    pub quote_token: String,
    pub buy_dex: String,
    pub sell_dex: String,
    pub buy_price: BigDecimal,
    pub sell_price: BigDecimal,
    pub price_difference: BigDecimal,
    pub price_difference_percentage: f64,
    pub estimated_profit_usd: f64,
    pub estimated_gas_cost_usd: f64,
    pub net_profit_usd: f64,
    pub is_profitable: bool,
    pub confidence_score: f64,
}

pub struct ArbitrageDetector {
    config: Config,
}

impl ArbitrageDetector {
    pub fn new(config: Config) -> Self {
        Self { config }
    }

    pub fn detect_opportunities(
        &self,
        price_results: &[PriceFetchResult],
        estimated_gas_cost_usd: f64,
    ) -> Result<Vec<ArbitrageSignal>> {
        let mut opportunities = Vec::new();
        
        // Group prices by token pair
        let grouped_prices = self.group_prices_by_pair(price_results);

        for (pair, prices) in grouped_prices {
            if prices.len() < 2 {
                log::debug!("Skipping pair {} - insufficient price data from DEXes", pair);
                continue;
            }

            // Find all possible arbitrage combinations
            for i in 0..prices.len() {
                for j in 0..prices.len() {
                    if i == j {
                        continue;
                    }

                    let buy_result = &prices[i];
                    let sell_result = &prices[j];

                    // Check if there's a profitable arbitrage opportunity
                    if let Some(signal) = self.analyze_arbitrage_opportunity(
                        buy_result,
                        sell_result,
                        estimated_gas_cost_usd,
                    ) {
                        opportunities.push(signal);
                    }
                }
            }
        }

        // Sort by profitability
        opportunities.sort_by(|a, b| {
            b.net_profit_usd.partial_cmp(&a.net_profit_usd).unwrap_or(std::cmp::Ordering::Equal)
        });

        Ok(opportunities)
    }

    fn analyze_arbitrage_opportunity(
        &self,
        buy_result: &PriceFetchResult,
        sell_result: &PriceFetchResult,
        estimated_gas_cost_usd: f64,
    ) -> Option<ArbitrageSignal> {
        let buy_price = &buy_result.price.price;
        let sell_price = &sell_result.price.price;

        // Calculate price difference
        let price_difference = sell_price - buy_price;
        
        // Skip if sell price is not higher than buy price
        if price_difference <= BigDecimal::from(0) {
            return None;
        }

        // Calculate percentage difference
        let price_difference_percentage = if !buy_price.is_zero() {
            (price_difference.clone() / buy_price).to_string().parse::<f64>().unwrap_or(0.0) * 100.0
        } else {
            0.0
        };

        // Skip if price difference is too small
        if price_difference_percentage < self.config.trading.minimum_profit_percentage {
            return None;
        }

        // Calculate profit
        let estimated_profit_usd = self.calculate_estimated_profit(
            &price_difference,
            self.config.trading.trade_amount_usd,
        );

        let net_profit_usd = estimated_profit_usd - estimated_gas_cost_usd;
        let is_profitable = net_profit_usd > self.config.trading.minimum_profit_threshold_usd;

        // Skip if not profitable enough
        if !is_profitable {
            return None;
        }

        // Calculate confidence score based on multiple factors
        let confidence_score = self.calculate_confidence_score(
            price_difference_percentage,
            buy_result.price.liquidity_usd,
            sell_result.price.liquidity_usd,
            &buy_result.dex_name,
            &sell_result.dex_name,
        );

        Some(ArbitrageSignal {
            base_token: buy_result.base_token.clone(),
            quote_token: buy_result.quote_token.clone(),
            buy_dex: buy_result.dex_name.clone(),
            sell_dex: sell_result.dex_name.clone(),
            buy_price: buy_price.clone(),
            sell_price: sell_price.clone(),
            price_difference,
            price_difference_percentage,
            estimated_profit_usd,
            estimated_gas_cost_usd,
            net_profit_usd,
            is_profitable,
            confidence_score,
        })
    }

    fn calculate_estimated_profit(&self, price_difference: &BigDecimal, trade_amount_usd: f64) -> f64 {
        // Simple profit calculation: price_difference * trade_amount
        // In reality, this would be more complex considering slippage, fees, etc.
        let price_diff_f64 = price_difference.to_string().parse::<f64>().unwrap_or(0.0);
        price_diff_f64 * trade_amount_usd
    }

    fn calculate_confidence_score(
        &self,
        price_difference_percentage: f64,
        buy_liquidity_usd: Option<f64>,
        sell_liquidity_usd: Option<f64>,
        buy_dex: &str,
        sell_dex: &str,
    ) -> f64 {
        let mut score = 0.0;

        // Price difference factor (higher difference = higher confidence, but with diminishing returns)
        score += (price_difference_percentage / 100.0).min(0.3) * 100.0;

        // Liquidity factor
        if let (Some(buy_liq), Some(sell_liq)) = (buy_liquidity_usd, sell_liquidity_usd) {
            let min_liquidity = buy_liq.min(sell_liq);
            let liquidity_score = if min_liquidity > 100000.0 {
                30.0
            } else if min_liquidity > 50000.0 {
                20.0
            } else if min_liquidity > 10000.0 {
                10.0
            } else {
                5.0
            };
            score += liquidity_score;
        }

        // DEX reputation factor (simplified - in reality would be based on historical data)
        let dex_score = self.get_dex_reputation_score(buy_dex) + self.get_dex_reputation_score(sell_dex);
        score += dex_score;

        // Normalize to 0-100 scale
        score.min(100.0).max(0.0)
    }

    fn get_dex_reputation_score(&self, dex_name: &str) -> f64 {
        match dex_name {
            name if name.contains("Uniswap") => 15.0,
            name if name.contains("QuickSwap") => 12.0,
            name if name.contains("SushiSwap") => 10.0,
            _ => 5.0,
        }
    }

    fn group_prices_by_pair<'a>(
        &self,
        results: &'a [PriceFetchResult],
    ) -> HashMap<String, Vec<&'a PriceFetchResult>> {
        let mut grouped = HashMap::new();
        
        for result in results {
            let pair_key = format!("{}/{}", result.base_token, result.quote_token);
            grouped.entry(pair_key).or_insert_with(Vec::new).push(result);
        }

        grouped
    }

    pub fn filter_high_confidence_opportunities(
        &self,
        opportunities: Vec<ArbitrageSignal>,
        min_confidence: f64,
    ) -> Vec<ArbitrageSignal> {
        opportunities
            .into_iter()
            .filter(|op| op.confidence_score >= min_confidence)
            .collect()
    }

    pub fn format_opportunity_summary(&self, opportunity: &ArbitrageSignal) -> String {
        format!(
            "🔥 ARBITRAGE OPPORTUNITY 🔥\n\
            💱 Pair: {}/{}\n\
            📊 Buy on {} @ ${:.6}\n\
            📈 Sell on {} @ ${:.6}\n\
            💰 Price Difference: ${:.6} ({:.2}%)\n\
            🎯 Estimated Profit: ${:.2}\n\
            ⛽ Gas Cost: ${:.2}\n\
            💵 Net Profit: ${:.2}\n\
            🎖️ Confidence: {:.1}%\n\
            ═══════════════════════════════",
            opportunity.base_token,
            opportunity.quote_token,
            opportunity.buy_dex,
            opportunity.buy_price.to_string().parse::<f64>().unwrap_or(0.0),
            opportunity.sell_dex,
            opportunity.sell_price.to_string().parse::<f64>().unwrap_or(0.0),
            opportunity.price_difference.to_string().parse::<f64>().unwrap_or(0.0),
            opportunity.price_difference_percentage,
            opportunity.estimated_profit_usd,
            opportunity.estimated_gas_cost_usd,
            opportunity.net_profit_usd,
            opportunity.confidence_score
        )
    }
}

pub struct ProfitCalculator {
    config: Config,
}

impl ProfitCalculator {
    pub fn new(config: Config) -> Self {
        Self { config }
    }

    pub fn calculate_detailed_profit(
        &self,
        buy_price: &BigDecimal,
        sell_price: &BigDecimal,
        trade_amount_usd: f64,
        estimated_gas_cost_usd: f64,
    ) -> DetailedProfitCalculation {
        let price_difference = sell_price - buy_price;
        let price_difference_f64 = price_difference.to_string().parse::<f64>().unwrap_or(0.0);
        
        // Basic profit calculation
        let gross_profit = price_difference_f64 * trade_amount_usd;
        
        // DEX fees (typically 0.3% per trade)
        let buy_fee = trade_amount_usd * 0.003;
        let sell_fee = trade_amount_usd * 0.003;
        let total_dex_fees = buy_fee + sell_fee;
        
        // Slippage estimation (simplified)
        let estimated_slippage = trade_amount_usd * self.config.trading.slippage_tolerance / 100.0;
        
        // Net profit calculation
        let net_profit = gross_profit - total_dex_fees - estimated_gas_cost_usd - estimated_slippage;
        
        // ROI calculation
        let total_costs = total_dex_fees + estimated_gas_cost_usd + estimated_slippage;
        let roi_percentage = if total_costs > 0.0 {
            (net_profit / total_costs) * 100.0
        } else {
            0.0
        };

        DetailedProfitCalculation {
            gross_profit,
            dex_fees: total_dex_fees,
            gas_cost: estimated_gas_cost_usd,
            slippage_cost: estimated_slippage,
            net_profit,
            roi_percentage,
            break_even_price: buy_price.clone() + BigDecimal::from((total_costs / trade_amount_usd) as i64),
        }
    }

    pub fn estimate_maximum_profitable_trade_size(
        &self,
        buy_price: &BigDecimal,
        sell_price: &BigDecimal,
        available_liquidity_usd: f64,
        estimated_gas_cost_usd: f64,
    ) -> f64 {
        // Simplified calculation - in reality would need to consider price impact
        let price_difference = sell_price - buy_price;
        let price_diff_f64 = price_difference.to_string().parse::<f64>().unwrap_or(0.0);
        
        if price_diff_f64 <= 0.0 {
            return 0.0;
        }

        // Calculate maximum size considering fixed costs
        let _fixed_costs = estimated_gas_cost_usd;
        let variable_cost_rate = 0.006 + (self.config.trading.slippage_tolerance / 100.0); // DEX fees + slippage
        
        let max_profitable_size = (price_diff_f64 - variable_cost_rate) / variable_cost_rate;
        
        // Limit by available liquidity
        max_profitable_size.min(available_liquidity_usd * 0.1) // Use max 10% of liquidity
    }
}

#[derive(Debug, Clone)]
pub struct DetailedProfitCalculation {
    pub gross_profit: f64,
    pub dex_fees: f64,
    pub gas_cost: f64,
    pub slippage_cost: f64,
    pub net_profit: f64,
    pub roi_percentage: f64,
    pub break_even_price: BigDecimal,
}

impl DetailedProfitCalculation {
    pub fn format_summary(&self) -> String {
        format!(
            "💹 DETAILED PROFIT ANALYSIS 💹\n\
            📊 Gross Profit: ${:.2}\n\
            💸 DEX Fees: ${:.2}\n\
            ⛽ Gas Costs: ${:.2}\n\
            📉 Slippage: ${:.2}\n\
            💰 Net Profit: ${:.2}\n\
            📈 ROI: {:.2}%\n\
            ⚖️ Break-even Price: ${:.6}",
            self.gross_profit,
            self.dex_fees,
            self.gas_cost,
            self.slippage_cost,
            self.net_profit,
            self.roi_percentage,
            self.break_even_price.to_string().parse::<f64>().unwrap_or(0.0)
        )
    }
}

// Convert ArbitrageSignal to ArbitrageOpportunity for database storage
impl From<&ArbitrageSignal> for ArbitrageOpportunity {
    fn from(signal: &ArbitrageSignal) -> Self {
        ArbitrageOpportunity::new(
            signal.base_token.clone(),
            signal.quote_token.clone(),
            signal.buy_dex.clone(),
            signal.sell_dex.clone(),
            signal.buy_price.clone(),
            signal.sell_price.clone(),
            1000.0, // trade_amount_usd - would get from config
            signal.estimated_gas_cost_usd,
            0, // block_number - would get from price data
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bigdecimal::BigDecimal;

    #[test]
    fn test_detailed_profit_calculation() {
        let config = Config::default();
        let calculator = ProfitCalculator::new(config);
        
        let buy_price = BigDecimal::from(100);
        let sell_price = BigDecimal::from(102);
        let trade_amount = 1000.0;
        let gas_cost = 5.0;
        
        let result = calculator.calculate_detailed_profit(
            &buy_price,
            &sell_price,
            trade_amount,
            gas_cost,
        );
        
        assert!(result.gross_profit > 0.0);
        assert!(result.net_profit < result.gross_profit);
    }
}
