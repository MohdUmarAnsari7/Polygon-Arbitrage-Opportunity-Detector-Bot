# Polygon Arbitrage Bot

A Rust bot that detects arbitrage opportunities across DEXes on Polygon network by monitoring price differences and calculating potential profits.

## Features

- Multi-DEX price monitoring (QuickSwap, SushiSwap)
- Real-time arbitrage opportunity detection
- Profit calculation with gas costs and fees
- SQLite database for opportunity storage
- Configurable trading parameters

## Setup

1. Install Rust: https://rustup.rs/
2. Clone this repository
3. Build the project:
   ```bash
   cargo build --release
   ```

## Configuration

Edit `config.toml` to customize:
- RPC endpoint (default: public Polygon RPC)
- Trading pairs (WETH/USDC, WBTC/USDC)
- Minimum profit thresholds
- Check intervals

## Usage

Run the bot:
```bash
cargo run
```

The bot will continuously monitor prices and log profitable arbitrage opportunities.

## Output Example

```
🔥 ARBITRAGE OPPORTUNITY 🔥
💱 Pair: WETH/USDC
📊 Buy on QuickSwap @ $2000.12
📈 Sell on SushiSwap @ $2010.65
💵 Net Profit: $5.33
🎖️ Confidence: 78.5%
```

## Requirements

- Rust 1.70+
- Internet connection for Polygon RPC access
- ~50MB disk space for SQLite database

## Disclaimer

This bot is for educational purposes. Cryptocurrency trading involves risk. The authors are not responsible for any financial losses.
