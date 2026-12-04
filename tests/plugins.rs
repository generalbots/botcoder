//! Integration test for the external-process plugin system.

use botcoder::plugins::{PluginConfig, PluginRegistry, PluginStatus};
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
async fn loads_manifest_and_calls_tool() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/plugin_upper.py");
    let config = PluginConfig::from_value(&serde_json::json!({
        "plugins": {
            "upper": {
                "command": "python3",
                "args": ["-u", fixture.display().to_string()],
                "timeout_ms": 5000
            }
        }
    }));

    let registry = PluginRegistry::new(&root, config);
    let tools = registry.tools().await;
    assert!(
        tools.iter().any(|tool| tool.name == "plugin__upper__upper"),
        "tools: {tools:?}"
    );

    let output = registry
        .call(
            "plugin__upper__upper",
            &serde_json::json!({"text": "hello"}),
        )
        .await
        .unwrap();
    assert!(output.contains("HELLO"), "output: {output}");

    let mut logs = String::new();
    for _ in 0..50 {
        logs = registry.logs("upper").await.unwrap();
        if logs.contains("upper plugin starting") {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(logs.contains("upper plugin starting"), "{logs}");

    registry
        .notify_hook("on_tool_after", &serde_json::json!({"ok": true}))
        .await;
    registry.shutdown().await;
}

#[tokio::test]
async fn unknown_plugin_is_an_error() {
    let registry = PluginRegistry::new(&PathBuf::from("."), PluginConfig::default());
    let error = registry
        .call("plugin__missing__tool", &serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(error.contains("unknown plugin"));
}

#[tokio::test]
async fn hooks_receive_payload_and_secret_env_is_filtered() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/plugin_upper.py");
    let dir = std::env::temp_dir().join(format!("vibe-plugin-hook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let hook_log = dir.join("hooks.log");
    let _ = std::fs::remove_file(&hook_log);
    std::env::set_var("VIBE_SECRET", "leak");

    let config = PluginConfig::from_value(&serde_json::json!({
        "plugins": {
            "upper": {
                "command": "python3",
                "args": ["-u", fixture.display().to_string()],
                "env": {"HOOK_LOG": hook_log.display().to_string()},
                "timeout_ms": 5000
            }
        }
    }));

    let registry = PluginRegistry::new(&root, config);
    registry.tools().await;
    registry
        .notify_hook(
            "on_tool_after",
            &serde_json::json!({"ok": true, "output_chars": 42}),
        )
        .await;

    let mut body = String::new();
    for _ in 0..50 {
        body = std::fs::read_to_string(&hook_log).unwrap_or_default();
        if !body.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(body.contains("hook.on_tool_after"), "{body}");
    assert!(body.contains("\"ok\": true"), "{body}");
    assert!(body.contains("\"output_chars\": 42"), "{body}");
    assert!(!body.contains("leak"), "{body}");
    std::env::remove_var("VIBE_SECRET");
    registry.shutdown().await;
}

#[tokio::test]
async fn timeout_kills_and_disables_plugin() {
    if !have_python() {
        eprintln!("skipping: python3 is not available");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/plugin_slow.py");
    let config = PluginConfig::from_value(&serde_json::json!({
        "plugins": {
            "slow": {
                "command": "python3",
                "args": ["-u", fixture.display().to_string()],
                "timeout_ms": 1000
            }
        }
    }));

    let registry = PluginRegistry::new(&root, config);
    assert!(registry
        .tools()
        .await
        .iter()
        .any(|tool| tool.name == "plugin__slow__slow"));

    let error = registry
        .call("plugin__slow__slow", &serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(error.contains("timed out"), "{error}");

    let statuses = registry.describe().await;
    assert_eq!(statuses, vec![("slow".to_string(), PluginStatus::Disabled)]);
    registry.shutdown().await;
}
