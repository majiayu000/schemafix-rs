use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(raw: &str, extra: &[&str]) -> Output {
    let path = std::env::temp_dir().join(format!("schemafix-unique-{}.json", std::process::id()));
    std::fs::write(
        &path,
        r#"{"type":"object","required":["n"],"properties":{"n":{"type":"integer"}}}"#,
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(&path)
        .arg("--valid-only")
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(err) = child.stdin.take().unwrap().write_all(raw.as_bytes()) {
        assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    }
    let output = child.wait_with_output().unwrap();
    std::fs::remove_file(path).unwrap();
    output
}

#[test]
fn only_explicit_fallback_can_rescue_a_failed_extraction() {
    for nl in ["\r", "\n", "\r\n"] {
        let raw = format!("Example: `{{}}`{nl}Final answer:{nl}```json{nl}{{\"n\": 3}}{nl}```");
        let default = run(&raw, &[]);
        assert_eq!(default.status.code(), Some(2));
        assert!(default.stdout.is_empty());
        let selected = run(&raw, &["--unique-object"]);
        assert_eq!(selected.status.code(), Some(1));
        assert_eq!(selected.stdout, b"{\"n\":3}\n");
        let audit = String::from_utf8(selected.stderr).unwrap();
        assert_eq!(audit.lines().count(), 1);
        assert!(audit.contains("extract_json"));
    }
    for raw in [
        "{}\n{\"n\":1}\n{\"n\":1}",
        "{}\n{\"n\":1}\n{\"n\":2}",
        "{}\n{\"n\":\"1\"}",
        "{}\n[{\"n\":1}]",
        "{}\n> {\"n\":1}",
        "{}\n{\"n\":2,\"\\u006e\":1}",
        "{\"n\":\"2\"}\n{\"n\":1}",
    ] {
        let a = run(raw, &[]);
        let b = run(raw, &["--unique-object"]);
        assert_eq!(
            (a.status, a.stdout, a.stderr),
            (b.status, b.stdout, b.stderr),
            "{raw}"
        );
    }
}

#[test]
fn duplicate_detection_compares_decoded_keys_in_the_same_object_only() {
    let schema = serde_json::json!({"type":"object","required":["n"]});
    let plain = schemafix::Fixer::new(&schema).unwrap();
    let select = schemafix::Fixer::new(&schema).unwrap().with_unique_object();
    for raw in [
        r#"{}
{"n":1,"a":[{"é":0,"\u00e9":1}]}"#,
        r#"{}
{"n":1,"\u00e9":0,"é":1}"#,
        r#"{"\u006b":1,"k":2}
{"n":3}"#,
    ] {
        assert_eq!(select.fix(raw), plain.fix(raw), "{raw}");
    }
    let result = select.fix(
        r#"{}
{"n":1,"a":[{"é":0},{"\u00e9":1}]}"#,
    );
    assert_eq!(
        result.value(),
        Some(&serde_json::json!({"n":1,"a":[{"é":0},{"é":1}]}))
    );
}

#[test]
fn a_repaired_example_is_not_a_strict_container() {
    let schema = serde_json::json!({"type":"object","required":["n"]});
    let plain = schemafix::Fixer::new(&schema).unwrap();
    let select = schemafix::Fixer::new(&schema).unwrap().with_unique_object();
    for example in ["[1,2,]", "{\"x\":1,}", "{'x':1}"] {
        let raw = format!("Example: {example}\n{{\"n\":1}}");
        let original = plain.fix(&raw);
        assert_eq!(original.fixes()[1].kind, schemafix::FixKind::SyntaxRepair);
        assert_eq!(select.fix(&raw), original);
    }
}
