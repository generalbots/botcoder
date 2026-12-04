//! Integration test for the MCP stdio client against a local fixture.

use botcoder::mcp::{McpConfig, McpRegistry};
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
async fn discovers_and_calls_stdio_tool() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/mcp_echo_server.py");

    let config = McpConfig::from_value(&serde_json::json!({
        "servers": {
            "echo": {
                "transport": "stdio",
                "command": "python3",
                "args": ["-u", fixture.display().to_string()]
            }
        }
    }));

    let registry = McpRegistry::new(&root, config);
    let tools = registry.tools().await;
    assert!(
        tools.iter().any(|tool| tool.name == "echo__echo"),
        "tools: {tools:?}"
    );

    let output = registry
        .call("echo__echo", &serde_json::json!({"text": "hello"}))
        .await
        .unwrap();
    assert_eq!(output, "echo: hello");

    registry.shutdown().await;
}

#[tokio::test]
async fn unknown_server_is_an_error() {
    let registry = McpRegistry::new(&PathBuf::from("."), McpConfig::default());
    let error = registry
        .call("missing__tool", &serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(error.contains("unknown MCP server"));
}
