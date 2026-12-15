#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::process::Command;

// Not every Unix filesystem accepts non-UTF-8 filenames, e.g. APFS.
#[cfg(target_os = "linux")]
#[test]
fn open_schema_by_native_path_bytes_without_a_utf8_round_trip() {
    use std::io::Write;
    use std::process::Stdio;
    let mut name = format!("schemafix-native-{}-", std::process::id()).into_bytes();
    name.extend_from_slice(b"\xff.json");
    let path = std::env::temp_dir().join(OsString::from_vec(name));
    std::fs::write(&path, br#"{"type":"integer"}"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Keep the status assertion useful even on versions that exit early.
    let write = child.stdin.take().unwrap().write_all(br#""7""#);
    let out = child.wait_with_output().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    write.unwrap();
    assert_eq!(out.stdout, b"7\n");
    assert!(String::from_utf8_lossy(&out.stderr).contains("string_to_number"));
}

#[test]
fn non_text_option_or_limit_is_a_usage_error() {
    for prefix in [None, Some("--max-input-bytes")] {
        let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(prefix)
            .arg(OsString::from_vec(vec![0xff]))
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(3),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("schemafix: "));
    }
}
