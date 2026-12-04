//! Live provider checks. Ignored by default so CI stays offline.
//!
//! Run manually:
//!   cargo test --test live_providers -- --ignored --nocapture
//! TokenRouter is skipped when no key is present.

use botcoder::llm::{LLMProvider, Message, OpenAiProvider};

#[tokio::test]
#[ignore]
async fn kilo_free_answers_without_a_key() {
    let provider = OpenAiProvider::new("https://api.kilo.ai/api/gateway", "");
    let completion = provider
        .complete(
            "kilo-auto/free",
            &[Message::user("Reply with exactly: KILO_FREE_OK")],
            &[],
        )
        .await
        .expect("kilo completion");
    assert!(
        completion.content.contains("KILO_FREE_OK"),
        "unexpected content: {:?}",
        completion.content
    );
}

#[tokio::test]
#[ignore]
async fn configured_provider_answers_from_local_config() {
    let config = botcoder::config::Config::load();
    let Some(active) = config.active() else {
        eprintln!("skipping: no active provider configured");
        return;
    };
    if active.api_key.trim().is_empty() && active.name == "tokenrouter" {
        eprintln!("skipping: active provider has no key");
        return;
    }
    let provider = botcoder::llm::build(&active.api_type, &active.base_url, &active.api_key);
    let completion = provider
        .complete(
            &active.default_model,
            &[Message::user("Reply with exactly: CONFIGURED_OK")],
            &[],
        )
        .await
        .expect("configured provider completion");
    assert!(
        completion.content.contains("CONFIGURED_OK"),
        "unexpected content: {:?}",
        completion.content
    );
}

#[tokio::test]
#[ignore]
async fn tokenrouter_answers_with_env_key() {
    let Ok(key) = std::env::var("TOKENROUTER_API_KEY") else {
        eprintln!("skipping: TOKENROUTER_API_KEY is not set");
        return;
    };
    if key.trim().is_empty() {
        eprintln!("skipping: TOKENROUTER_API_KEY is empty");
        return;
    }
    let model = std::env::var("VIBE_LIVE_TOKENROUTER_MODEL")
        .unwrap_or_else(|_| "deepseek/deepseek-v4.1-flash-1017-free".to_string());
    let provider = OpenAiProvider::new("https://api.tokenrouter.com/v1", &key);
    let completion = provider
        .complete(
            &model,
            &[Message::user("Reply with exactly: TOKENROUTER_OK")],
            &[],
        )
        .await
        .expect("tokenrouter completion");
    assert!(
        completion.content.contains("TOKENROUTER_OK"),
        "unexpected content: {:?}",
        completion.content
    );
}
