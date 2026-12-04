//! Integration test for the language-server diagnostics client.

use botcoder::lsp::{diagnostics, LspConfig, ServerConfig};
use std::path::PathBuf;
use std::process::Command;

fn have_python() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[tokio::test]
async fn collects_published_diagnostics() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = manifest.join("tests/fixtures/lsp_server.py");
    let root = std::env::temp_dir().join(format!("vibe-lsp-test-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("Cargo.toml"), "[package]").unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();

    let config = LspConfig {
        servers: vec![ServerConfig {
            name: "fixture".to_string(),
            command: "python3".to_string(),
            args: vec!["-u".to_string(), fixture.display().to_string()],
            extensions: vec![".rs".to_string()],
            root_markers: vec!["Cargo.toml".to_string()],
        }],
    };

    let items = diagnostics(&root, &config, "src/main.rs").await.unwrap();
    assert_eq!(items.len(), 1, "diagnostics: {items:?}");
    assert_eq!(items[0].severity, "error");
    assert_eq!(items[0].line, 1);
    assert_eq!(items[0].column, 3);
}

#[tokio::test]
async fn unconfigured_extension_returns_empty() {
    let root = std::env::temp_dir().join(format!("vibe-lsp-empty-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.txt"), "x").unwrap();
    let items = diagnostics(&root, &LspConfig::default(), "a.txt")
        .await
        .unwrap();
    assert!(items.is_empty());
}
