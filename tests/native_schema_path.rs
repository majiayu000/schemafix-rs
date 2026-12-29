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

#[test]
fn attached_schema_preserves_non_utf8_path_bytes() {
    let dir =
        std::env::temp_dir().join(format!("schemafix-native-attached-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join(OsString::from_vec(b"missing-\xff.json".to_vec()));
    // Both missing names display identically. Make a lossy conversion hit a
    // real, invalid JSON file instead, without creating a non-UTF-8 filename.
    let lossy = dir.join("missing-\u{fffd}.json");
    std::fs::write(&lossy, b"!").unwrap();
    let mut attached = OsString::from("--schema=");
    attached.push(path.as_os_str());
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(args)
            .output()
            .unwrap()
    };
    let separate = run(&["--schema".as_ref(), path.as_os_str()]);
    let attached = run(&[&attached]);
    std::fs::remove_file(&lossy).unwrap();
    std::fs::remove_dir(&dir).unwrap();

    assert_eq!(separate.status.code(), Some(3));
    let diagnostic = String::from_utf8_lossy(&separate.stderr);
    assert!(diagnostic.contains("cannot read schema"), "{diagnostic}");
    assert_eq!(attached.status, separate.status);
    assert_eq!(attached.stdout, separate.stdout);
    assert_eq!(attached.stderr, separate.stderr);
}

#[test]
fn separate_schema_requires_a_path_before_attached_native_option() {
    let attached = OsString::from_vec(b"--schema=missing-\xff.json".to_vec());
    let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(attached)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim_end(),
        "schemafix: --schema needs a path",
        "native attached option was consumed as a schema path"
    );
}
