use std::io::Write;
use std::process::{Command, Output, Stdio};

fn cli(name: &str, schema: &str, raw: &str) -> Output {
    let path = std::env::temp_dir().join(format!(
        "schemafix-schema-signature-{}-{name}.json",
        std::process::id()
    ));
    std::fs::write(&path, schema).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let write = child.stdin.take().unwrap().write_all(raw.as_bytes());
    let output = child.wait_with_output().unwrap();
    std::fs::remove_file(&path).unwrap();
    if output.status.code() != Some(3) {
        write.unwrap();
    }
    output
}

#[test]
fn a_schema_file_saved_with_utf8_signature_still_compiles() {
    let schema = r#"{"properties":{"n":{"type":"integer"}},"required":["n"]}"#;
    let raw = r#"{"n":"3"}"#;
    let normal = cli("normal", schema, raw);
    let signed = cli("signed", &format!("\u{feff}{schema}"), raw);
    assert_eq!(normal.status.code(), Some(1));
    assert_eq!(
        signed.status,
        normal.status,
        "{}",
        String::from_utf8_lossy(&signed.stderr)
    );
    assert_eq!(signed.stdout, normal.stdout);
    assert_eq!(signed.stderr, normal.stderr);
    assert_eq!(signed.stdout, b"{\"n\":3}\n");
}

#[test]
fn a_schema_signature_does_not_change_interior_unicode() {
    let key = "\u{feff}weather";
    let schema = format!(
        "\u{feff}{}",
        serde_json::json!({"properties":{(key):{"type":"integer"}}})
    );
    let raw = serde_json::json!({(key):"3"}).to_string();
    let out = cli("key", &schema, &raw);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
        serde_json::json!({(key):3})
    );
}

#[test]
fn a_signature_does_not_hide_actual_schema_errors() {
    for (name, body) in [
        ("invalid", "\u{feff}{\"type\":42}"),
        ("double", "\u{feff}\u{feff}{}"),
    ] {
        let out = cli(name, body, "{}");
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("schemafix: "));
    }
}
