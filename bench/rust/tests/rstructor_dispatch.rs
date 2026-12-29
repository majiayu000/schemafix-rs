use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn unsupported_typed_schemas_abort_without_overwriting_results() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "schemafix-rstructor-{}-{stamp}",
        std::process::id()
    ));
    let schemas = dir.join("schemas");
    let corpus = dir.join("corpus.jsonl");
    let out = dir.join("out");
    fs::create_dir_all(&schemas).unwrap();
    fs::write(
        schemas.join("event.json"),
        include_str!("../../schemas/event.json"),
    )
    .unwrap();
    fs::write(schemas.join("custom.json"), r#"{"type":"integer"}"#).unwrap();
    let event = json!({
        "title":"demo","attendees":[],"location":"hall","all_day":false,"capacity":null
    });
    for tool in ["rstructor_mock", "rstructor_decode"] {
        let invoke = || {
            Command::new(env!("CARGO_BIN_EXE_schemafix-bench"))
                .arg(tool)
                .arg(&corpus)
                .arg(&schemas)
                .arg(&out)
                .arg("1")
                .output()
                .unwrap()
        };
        let record = |schema: &str| {
            json!({"id":"one","schema":schema,"raw":event.to_string()}).to_string()
        };
        fs::write(&corpus, record("event")).unwrap();
        let ok = invoke();
        assert!(
            ok.status.success(),
            "{tool}: {}",
            String::from_utf8_lossy(&ok.stderr)
        );
        let rows = out.join(format!("{tool}.jsonl"));
        let timing = out.join(format!("{tool}.timing.json"));
        let row: Value = serde_json::from_slice(&fs::read(&rows).unwrap()).unwrap();
        assert_eq!(row["output"], event, "{tool}");
        fs::write(&rows, "previous rows").unwrap();
        fs::write(&timing, "previous timing").unwrap();
        fs::write(&corpus, record("custom")).unwrap();
        let bad = invoke();
        assert!(!bad.status.success(), "{tool} silently accepted custom");
        assert!(
            String::from_utf8_lossy(&bad.stderr).contains("unsupported rstructor schema: custom")
        );
        assert_eq!(fs::read_to_string(rows).unwrap(), "previous rows");
        assert_eq!(fs::read_to_string(timing).unwrap(), "previous timing");
    }
    fs::remove_dir_all(dir).unwrap();
}
