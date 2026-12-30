use schemafix::Fixer;
use serde_json::json;
use std::process::{Command, Stdio};

#[test]
fn many_audit_lines_and_retry_hint_match_library_display() {
    let schema = json!({"type": "array", "items": {"type": "integer"}});
    let dir = std::env::temp_dir().join(format!("schemafix-buffered-audit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let schema_file = dir.join("schema.json");
    let input_file = dir.join("input.json");
    std::fs::write(&schema_file, schema.to_string()).unwrap();
    let fixer = Fixer::new(&schema).unwrap();
    for last in ["42", "unknown"] {
        let mut values = vec!["42"; 1024];
        values.push(last);
        let raw = json!(values).to_string();
        std::fs::write(&input_file, &raw).unwrap();
        let outcome = fixer.fix(&raw);
        let output = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .arg("--schema")
            .arg(&schema_file)
            .stdin(Stdio::from(std::fs::File::open(&input_file).unwrap()))
            .output()
            .unwrap();
        let mut expected = String::new();
        for fix in outcome.fixes() {
            expected.push_str(&format!("fixed {fix}\n"));
        }
        if let Some(hint) = outcome.retry_hint_display() {
            expected.push_str(&format!("{hint}\n"));
        }
        assert!(expected.len() > 8192);
        assert_eq!(output.stderr, expected.as_bytes());
        assert_eq!(
            output.stdout,
            format!("{}\n", outcome.value().unwrap()).as_bytes()
        );
        assert_eq!(output.status.code(), Some(if last == "42" { 1 } else { 2 }));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
