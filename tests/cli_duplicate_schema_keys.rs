use std::io::Write;
use std::process::{Command, Output, Stdio};

const FLAG: &str = "--reject-duplicate-schema-keys";

fn cli(name: &str, schema: &str, strict: bool, input: &str) -> Output {
    let path =
        std::env::temp_dir().join(format!("schemafix-keys-{}-{name}.json", std::process::id()));
    std::fs::write(&path, schema).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_schemafix"));
    cmd.arg("--schema").arg(&path).arg("--valid-only");
    if strict {
        cmd.arg(FLAG);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let write = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output().unwrap();
    std::fs::remove_file(path).unwrap();
    if output.status.code() != Some(3) {
        write.unwrap();
    }
    output
}

#[test]
fn rejects_decoded_duplicates_in_any_object_before_compilation() {
    for (schema, key) in [
        (r#"{"type":"string","type":42}"#, "type"),
        (
            r#"{"allOf":[{"type":"integer","ty\u0070e":"integer"}]}"#,
            "type",
        ),
        (r#"{"properties":{"🚀":{},"\ud83d\ude80":{}}}"#, "🚀"),
        (r#"{"x":{"a/b\\c":0,"a\/b\u005cc":1}}"#, "a/b\\c"),
        (r#"{"x\n\"":0,"x\u000a\"":1}"#, "x\n\""),
        (r#"{"":0,"":1}"#, ""),
        // In arbitrary_precision builds, serde_json reserves this name in first position.
        (
            r#"{"x":null,"$serde_json::private::Number":"1","$serde_json::private::Number":"2"}"#,
            "$serde_json::private::Number",
        ),
    ] {
        let out = cli("duplicate", &format!("\u{feff}{schema}"), true, "");
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(
            err.contains(&format!(
                "duplicate key {}",
                serde_json::to_string(key).unwrap()
            )),
            "{err}"
        );
        assert_eq!(err.lines().count(), 1);
    }
}

#[test]
fn malformed_json_takes_priority_over_duplicates() {
    for schema in [r#"{"a":1,"a":2} false"#, r#"{"a":1,"a":2,}"#] {
        let normal = cli("syntax", schema, false, "");
        let strict = cli("syntax", schema, true, "");
        assert_eq!(strict.status.code(), Some(3));
        assert!(strict.stdout.is_empty());
        assert_eq!(strict.stderr, normal.stderr);
        assert!(
            String::from_utf8(strict.stderr)
                .unwrap()
                .contains("is not JSON:")
        );
    }
}

#[test]
fn scopes_are_independent_and_stdin_is_unchanged() {
    let schema = r#"{"type":"object","Type":0,"é":1,"e\u0301":2,"allOf":[{"type":"object"},{"type":"object"}],"x":"}\"type\":{\\","a":{"a":true}}"#;
    let data = r#"{"n":1,"n":7}"#;
    let normal = cli("controls", schema, false, data);
    let strict = cli("controls", schema, true, data);
    assert_eq!(strict.status.code(), Some(0));
    assert_eq!(strict.stdout, b"{\"n\":7}\n");
    assert_eq!(strict.stdout, normal.stdout);
    assert_eq!(strict.stderr, normal.stderr);
}

#[test]
fn duplicates_remain_last_wins_by_default() {
    let out = cli(
        "default",
        r#"{"type":"string","type":"integer"}"#,
        false,
        "7",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, b"7\n");
    assert!(out.stderr.is_empty());
}

#[test]
fn flag_cannot_stand_in_for_a_schema_path() {
    let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .args(["--schema", FLAG])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(out.stderr, b"schemafix: --schema needs a path\n");
}
