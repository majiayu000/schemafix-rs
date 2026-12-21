use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

fn spawn(schema: &Path, max: usize) -> Child {
    Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(schema)
        .arg("--max-input-bytes")
        .arg(max.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn cli_byte_limit_precedes_utf8_decoding_only_when_oversized() {
    let schema =
        std::env::temp_dir().join(format!("schemafix-byte-budget-{}.json", std::process::id()));
    std::fs::write(&schema, "{}").unwrap();

    for (raw, want, stdout) in [
        ("\"é\"".as_bytes(), 0, "\"é\"\n".as_bytes()),
        (b"\"\xff\"", 3, b"".as_slice()),
        (b"     ", 2, b"".as_slice()),
        (b"     \xff", 2, b"".as_slice()),
    ] {
        let mut child = spawn(&schema, 4);
        child.stdin.take().unwrap().write_all(raw).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(want));
        assert_eq!(output.stdout, stdout);
        if want == 2 {
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("(root): input exceeds 4 bytes")
            );
        }
    }

    std::fs::remove_file(schema).unwrap();
}

#[test]
fn cli_rejects_repeated_byte_limits_before_opening_schema() {
    let schema = std::env::temp_dir().join(format!(
        "schemafix-missing-budget-{}.json",
        std::process::id()
    ));
    assert!(!schema.exists());
    let output = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(&schema)
        .args(["--max-input-bytes", "0", "--max-input-bytes", "10"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim_end(),
        "schemafix: --max-input-bytes may only be specified once"
    );
}

#[test]
fn cli_accepts_attached_byte_limit_and_rejects_mixed_duplicates() {
    let schema = std::env::temp_dir().join(format!(
        "schemafix-attached-budget-{}.json",
        std::process::id()
    ));
    std::fs::write(&schema, "{}").unwrap();
    let run = |args: &[&str]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .arg("--schema")
            .arg(&schema)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all("\"é\"".as_bytes());
        child.wait_with_output().unwrap()
    };
    let direct = run(&["--max-input-bytes", "4"]);
    let attached = run(&["--max-input-bytes=4"]);
    assert_eq!(direct.status.code(), Some(0));
    assert_eq!(attached.status.code(), Some(0), "{attached:?}");
    assert_eq!(direct.stdout, attached.stdout);
    assert_eq!(direct.stderr, attached.stderr);
    let too_small = run(&["--max-input-bytes=3"]);
    assert_eq!(too_small.status.code(), Some(2));
    assert!(too_small.stdout.is_empty());
    for args in [
        ["--max-input-bytes=4", "--max-input-bytes", "5"],
        ["--max-input-bytes", "5", "--max-input-bytes=4"],
    ] {
        let duplicate = run(&args);
        assert_eq!(duplicate.status.code(), Some(3));
        assert!(String::from_utf8_lossy(&duplicate.stderr).contains("may only be specified once"));
    }
    std::fs::remove_file(schema).unwrap();
}
