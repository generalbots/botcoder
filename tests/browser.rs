//! Integration test for the browser driver adapter.

use botcoder::browser::{Browser, BrowserConfig};
use botcoder::format::FormatterSet;
use botcoder::mode::Mode;
use botcoder::permissions::Engine;
use botcoder::snapshot::SnapshotStore;
use botcoder::tools::{execute, ToolContext};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

fn have_python() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[tokio::test]
async fn drives_a_configured_browser() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = manifest.join("tests/fixtures/browser_driver.py");
    let root = std::env::temp_dir().join(format!("vibe-browser-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();

    let config = BrowserConfig {
        command: "python3".to_string(),
        args: vec!["-u".to_string(), fixture.display().to_string()],
        timeout_ms: 5000,
        screenshot_dir: ".vibe/screenshots".to_string(),
        allowed_hosts: vec!["localhost".to_string(), "127.0.0.1".to_string()],
    };

    let mut browser = Browser::start(&root, config).await.unwrap();
    assert!(browser.open("http://localhost:3000").await.is_ok());
    assert!(browser.open("https://example.com").await.is_err());
    assert_eq!(browser.text("main").await.unwrap(), "page text");
    let path = browser.screenshot(Some("shot.png")).await.unwrap();
    assert!(path.ends_with("shot.png"));
    assert!(std::path::Path::new(&path).exists());
    browser.close().await;
}

#[tokio::test]
async fn tool_keeps_browser_session_across_calls() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = manifest.join("tests/fixtures/browser_driver.py");
    let root = std::env::temp_dir().join(format!("vibe-browser-tool-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();

    let config = BrowserConfig {
        command: "python3".to_string(),
        args: vec!["-u".to_string(), fixture.display().to_string()],
        timeout_ms: 5000,
        screenshot_dir: ".vibe/screenshots".to_string(),
        allowed_hosts: vec!["localhost".to_string()],
    };
    let permissions = Engine::from_config(
        &serde_json::json!({"permissions": {"browser": "allow", "read": "allow"}}),
        Mode::Build,
        true,
        false,
    );
    let context = ToolContext::new(
        root.clone(),
        Mode::Build,
        permissions,
        Arc::new(Mutex::new(SnapshotStore::new(
            root.join(".vibe/snapshots"),
            "browser",
            1,
            false,
        ))),
        FormatterSet::default(),
    )
    .with_browser(config);

    let opened = execute(
        "browser",
        &serde_json::json!({"action": "open", "url": "http://localhost:3000"}),
        &context,
    )
    .await;
    assert!(opened.ok, "{}", opened.output);

    let text = execute(
        "browser",
        &serde_json::json!({"action": "text", "selector": "main"}),
        &context,
    )
    .await;
    assert!(text.ok, "{}", text.output);
    assert_eq!(text.output, "page text");

    let closed = execute("browser", &serde_json::json!({"action": "close"}), &context).await;
    assert!(closed.ok);
}
