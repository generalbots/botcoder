//! Audit log integration test.

use botcoder::permissions::{append_audit, AuditEntry};

#[test]
fn audit_appends_one_redacted_json_line() {
    let dir = std::env::temp_dir().join(format!("vibe-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("VIBE_CONFIG_DIR", &dir);

    append_audit(&AuditEntry {
        session: "sess-1",
        turn: 3,
        tool: "shell",
        summary: "cargo test --token=supersecret",
        decision: "ask",
        resolved: "allow_once",
        ok: true,
    })
    .unwrap();

    let text = std::fs::read_to_string(dir.join("audit.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(!lines[0].contains("supersecret"), "{text}");
    assert!(lines[0].contains("token=***"), "{text}");

    let record: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(record["session"], "sess-1");
    assert_eq!(record["turn"], 3);
    assert_eq!(record["tool"], "shell");
    assert_eq!(record["resolved"], "allow_once");
    assert_eq!(record["ok"], true);
}
