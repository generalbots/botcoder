//! General Bots Vibe CLI entry point.

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    botcoder::run_cli().await
}
