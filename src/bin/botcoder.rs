//! Compatibility alias for the old binary name.

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("botcoder is now vibe; the alias will be removed in a future release.");
    botcoder::run_cli().await
}
