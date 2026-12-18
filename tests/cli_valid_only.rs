use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn cli(schema: &Path, valid_only: bool, input: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_schemafix"));
    command.arg("--schema").arg(schema);
    if valid_only {
        command.arg("--valid-only");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    match child.stdin.take().unwrap().write_all(input.as_bytes()) {
        Ok(()) => {}
        // On an early option error (including older binaries), still collect
        // the exit status and diagnostics instead of racing the child.
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(error) => panic!("write test input: {error}"),
    }
    child.wait_with_output().unwrap()
}

#[test]
fn valid_only_keeps_exit_codes_and_diagnostics_but_never_prints_invalid_json() {
    let dir = std::env::temp_dir().join(format!("schemafix-valid-only-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let schema = dir.join("schema.json");
    std::fs::write(
        &schema,
        r#"{"type":"object","required":["count","name"],"properties":{"count":{"type":"integer"},"name":{"type":"string","minLength":1}}}"#,
    )
    .unwrap();

    for (input, status, ordinary_stdout) in [
        (
            r#"{"count":2,"name":"例"}"#,
            0,
            "{\"count\":2,\"name\":\"例\"}\n",
        ),
        (
            r#"{"count":"2","name":"例"}"#,
            1,
            "{\"count\":2,\"name\":\"例\"}\n",
        ),
        (
            r#"{"count":"2","name":""}"#,
            2,
            "{\"count\":2,\"name\":\"\"}\n",
        ),
        ("", 2, ""),
    ] {
        let default = cli(&schema, false, input);
        let gated = cli(&schema, true, input);
        assert_eq!(default.status.code(), Some(status), "{input:?}");
        assert_eq!(default.stdout, ordinary_stdout.as_bytes(), "{input:?}");
        assert_eq!(
            gated.status.code(),
            Some(status),
            "{input:?}: {}",
            String::from_utf8_lossy(&gated.stderr)
        );
        assert_eq!(gated.stderr, default.stderr, "{input:?}");
        if status < 2 {
            assert_eq!(gated.stdout, default.stdout, "{input:?}");
        } else {
            assert!(gated.stdout.is_empty(), "{input:?}");
            assert!(!gated.stderr.is_empty(), "{input:?}");
        }
    }

    let missing = dir.join("missing.json");
    let invalid_schema = cli(&missing, true, "");
    assert_eq!(invalid_schema.status.code(), Some(3));
    assert!(invalid_schema.stdout.is_empty());
    assert_eq!(invalid_schema.stderr, cli(&missing, false, "").stderr);
}
