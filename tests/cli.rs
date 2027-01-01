use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const SCHEMA: &str = r#"{"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]}"#;

fn schema_file(name: &str, body: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("schemafix-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Parallel tests in this process can request the same fixture name.
    // Only uniqueness matters; no ordering of other memory is required.
    static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{id}-{name}"));
    std::fs::write(&path, body).unwrap();
    path
}

fn cli(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn run_schema(stdin: &str) -> Output {
    let path = schema_file("ok.json", SCHEMA);
    cli(&["--schema", path.to_str().unwrap()], stdin)
}

#[test]
fn exit_0_when_valid() {
    let out = run_schema(r#"{"n": 1}"#);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"{"n":1}"#);
}

#[test]
fn exit_1_when_fixed() {
    let out = run_schema(r#"{"n": "1""#);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"{"n":1}"#);
    assert!(String::from_utf8_lossy(&out.stderr).contains("string_to_number"));
}

#[test]
fn exit_2_when_invalid() {
    let out = run_schema(r#"{"n": "one"}"#);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("- /n: "));
}

#[test]
fn exit_3_on_bad_schema_or_usage() {
    let bad = schema_file("bad.json", r#"{"type": 12}"#);
    // A usage or schema error exits before reading stdin. Writing to a
    // pipe here can race the child and fail the test itself with BrokenPipe.
    for args in [
        &["--schema", bad.to_str().unwrap()][..],
        &["--schema", "/nonexistent/s.json"],
        &[],
        &["--bogus"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{args:?}");
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("schemafix: "));
    }
}

#[test]
fn closed_stdout_is_reported_for_help_and_json() {
    let fixture = schema_file("stdout.json", "true");
    for args in [vec!["--help"], vec!["--schema", fixture.to_str().unwrap()]] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(args)
            .stdin(std::fs::File::open(&fixture).unwrap())
            .stdout(writer)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3));
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(err.starts_with("schemafix: cannot write stdout:"), "{err}");
        assert!(!err.contains("panicked"), "{err}");
    }
    std::fs::remove_file(fixture).unwrap();
}

#[test]
fn repeated_fixture_names_keep_independent_contents() {
    // Hold both paths before reading either so this fails deterministically
    // if two tests can truncate each other's input between write and spawn.
    let first = schema_file("shared.json", SCHEMA);
    let second = schema_file("shared.json", r#"{"type":"string"}"#);
    assert_ne!(first, second);
    assert_eq!(std::fs::read_to_string(&first).unwrap(), SCHEMA);
    assert_eq!(
        std::fs::read_to_string(&second).unwrap(),
        r#"{"type":"string"}"#
    );
    for (path, code) in [(&first, 0), (&second, 2)] {
        let out = cli(&["--schema", path.to_str().unwrap()], r#"{"n":1}"#);
        assert_eq!(out.status.code(), Some(code));
    }
}

#[test]
fn repeated_schema_is_a_usage_error_before_opening_either_file() {
    let schema = schema_file("duplicate.json", r#"{}"#);
    let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .args(["--schema", "/nonexistent/first-schema.json", "--schema"])
        .arg(schema)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--schema may only be specified once"),
        "unexpected diagnostic: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stdout.is_empty());
}

#[test]
fn non_compiling_schema_diagnostic_names_its_source_file() {
    let bad = schema_file("invalid-keyword.json", r#"{"type": 12}"#);
    let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--schema")
        .arg(&bad)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with(&format!(
            "schemafix: cannot compile schema {}: ",
            bad.display()
        )),
        "{stderr}"
    );
    assert!(stderr.contains("12"), "{stderr}");
}

#[test]
fn missing_and_empty_schema_paths_are_usage_errors() {
    for args in [&["--schema"][..], &["--schema", ""]] {
        let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).trim_end(),
            "schemafix: --schema needs a path"
        );
    }
}

#[test]
fn schema_flag_reports_missing_value_before_another_option() {
    for option in [
        "--valid-only",
        "--no-defaults",
        "--max-input-bytes",
        "--help",
        "-h",
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(["--schema", option])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("--schema needs a path"),
            "{option}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn closed_stderr_keeps_usage_and_output_errors_at_exit_3() {
    let schema = schema_file("stderr-schema.json", SCHEMA);
    for (input, code) in [
        (r#"{"n":1}"#, 0),     // No diagnostics needed.
        (r#"{"n":"1"}"#, 3),   // Fix record.
        (r#"{"n":"one"}"#, 3), // Retry hint without a fix.
    ] {
        let input = schema_file("stderr-input.json", input);
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let status = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .arg("--schema")
            .arg(&schema)
            .stdin(std::fs::File::open(&input).unwrap())
            .stdout(Stdio::null())
            .stderr(writer)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(code), "{input:?}");
        std::fs::remove_file(input).unwrap();
    }
    std::fs::remove_file(schema).unwrap();

    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_schemafix"))
        .arg("--bogus")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(writer)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(3));
}

#[test]
fn prefix_integers_require_opt_in_and_keep_syntax_audit() {
    let path = schema_file(
        "point.json",
        r#"{"properties":{"point":{"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"integer"},{"type":"integer"}]}}}"#,
    );
    let path = path.to_str().unwrap();
    for raw in [r#"{"point":["1","2"]}"#, r#"{"point":["1","2"]"#] {
        let baseline = cli(&["--schema", path, "--valid-only"], raw);
        assert_eq!(baseline.status.code(), Some(2));
        assert!(baseline.stdout.is_empty());
        let out = cli(
            &["--schema", path, "--valid-only", "--prefix-integers"],
            raw,
        );
        let log = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{log}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            r#"{"point":[1,2]}"#
        );
        assert_eq!(log.contains("syntax_repair"), !raw.ends_with('}'));
        for index in 0..2 {
            assert!(log.contains(&format!("fixed /point/{index} string_to_number:")));
        }
    }
}
