use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(schema: &str, input: &str, drop: bool) -> Output {
    let dir = std::env::temp_dir().join(format!("schemafix-extra-hints-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("schema.json");
    std::fs::write(&path, schema).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_schemafix"));
    command
        .args(["--valid-only", "--no-defaults", "--schema"])
        .arg(&path);
    if drop {
        command.arg("--drop-additional");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    output
}

#[test]
fn lone_additional_properties_preserves_all_unexpected_property_names() {
    for (schema, input, repaired) in [
        (
            r#"{"additionalProperties":false}"#,
            r#"{"first":1,"second":false}"#,
            "{}\n",
        ),
        (
            r#"{"properties":{"nested":{"additionalProperties":false}}}"#,
            r#"{"nested":{"first":1,"second":false}}"#,
            "{\"nested\":{}}\n",
        ),
        (
            r#"{"items":{"additionalProperties":false}}"#,
            r#"[{"first":1,"second":false}]"#,
            "[{}]\n",
        ),
    ] {
        let rejected = run(schema, input, false);
        assert_eq!(rejected.status.code(), Some(2));
        assert!(rejected.stdout.is_empty());
        let diagnostic = String::from_utf8(rejected.stderr).unwrap();
        assert!(
            diagnostic.contains("Additional properties are not allowed"),
            "{diagnostic}"
        );
        for name in ["first", "second"] {
            assert!(diagnostic.contains(name), "missing {name} in {diagnostic}");
        }
        let allowed_drop = run(schema, input, true);
        assert_eq!(allowed_drop.status.code(), Some(1));
        assert_eq!(allowed_drop.stdout, repaired.as_bytes());
    }
}
