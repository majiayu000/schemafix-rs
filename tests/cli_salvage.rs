use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

fn run(schema: &Value, raw: &Value, args: &[&str]) -> Output {
    let path = std::env::temp_dir().join(format!(
        "schemafix-salvage-{}-{:?}.json",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&path, schema.to_string()).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(&path)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child
        .stdin
        .take()
        .unwrap()
        .write_all(raw.to_string().as_bytes());
    let output = child.wait_with_output().unwrap();
    std::fs::remove_file(path).unwrap();
    output
}

#[test]
fn explicit_cli_reports_omission_with_original_positions_and_valid_output() {
    let schema = json!({"type":"object","properties":{"rows/~":{"type":"array","items":{"type":"integer"}}}});
    let raw = json!({"rows/~":[1,"N/A","2",{},3],"run":true});
    let old = run(&schema, &raw, &[]);
    assert_eq!(old.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&old.stdout).unwrap(),
        json!({"rows/~":[1,"N/A",2,{},3],"run":true})
    );
    let got = run(&schema, &raw, &["--drop-invalid-items", "--valid-only"]);
    assert_eq!(
        got.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&got.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&got.stdout).unwrap(),
        json!({"rows/~":[1,2,3],"run":true})
    );
    let audit = String::from_utf8(got.stderr).unwrap();
    assert!(audit.contains("fixed /rows~1~0/2 string_to_number:"));
    let removed: Vec<Value> = audit
        .lines()
        .filter_map(|line| line.strip_prefix("removed "))
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[0]["path"], "/rows~1~0/1");
    assert_eq!(removed[0]["before"], "N/A");
    assert_eq!(removed[1]["path"], "/rows~1~0/3");
    assert_eq!(removed[1]["before"], json!({}));
    assert!(
        removed
            .iter()
            .all(|r| r["errors"].as_array().is_some_and(|v| !v.is_empty()))
    );
}

#[test]
fn unsuccessful_cli_omission_preserves_ordinary_output_and_diagnostics() {
    let schema = json!({"type":"array","items":{"type":"integer"},"minItems":3});
    let raw = json!([1, "N/A", 3]);
    for valid_only in [false, true] {
        let mut args = Vec::new();
        if valid_only {
            args.push("--valid-only");
        }
        let old = run(&schema, &raw, &args);
        args.push("--drop-invalid-items");
        let got = run(&schema, &raw, &args);
        assert_eq!(
            got.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&got.stderr)
        );
        assert_eq!(got.stdout, old.stdout);
        assert_eq!(got.stderr, old.stderr);
    }
}
