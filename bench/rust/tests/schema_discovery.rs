use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn rust_runner_ignores_non_schema_entries() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "schemafix-bench-discovery-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let schemas = dir.join("schemas");
    let corpus = dir.join("corpus.jsonl");
    let out = dir.join("out");
    fs::create_dir(&schemas).unwrap();
    fs::write(schemas.join("weather.json"), r#"{"type":"integer"}"#).unwrap();
    fs::write(schemas.join("weather.bak"), r#"{"type":"string"}"#).unwrap();
    fs::write(schemas.join("README.md"), "Not a JSON schema").unwrap();
    fs::create_dir(schemas.join("archive.json")).unwrap();
    fs::write(&corpus, r#"{"id":"sample","schema":"weather","raw":"42"}"#).unwrap();

    let run = Command::new(env!("CARGO_BIN_EXE_schemafix-bench"))
        .arg("jsonrepair_jsonschema")
        .arg(corpus)
        .arg(schemas)
        .arg(&out)
        .arg("1")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let row: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("jsonrepair_jsonschema.jsonl")).unwrap())
            .unwrap();
    assert_eq!(row, serde_json::json!({"id": "sample", "output": 42}));
    fs::remove_dir_all(dir).unwrap();
}
