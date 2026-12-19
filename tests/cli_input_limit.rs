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
