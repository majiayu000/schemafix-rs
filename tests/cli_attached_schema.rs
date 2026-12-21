use std::process::{Command, Stdio};

#[test]
fn attached_schema_accepts_option_shaped_file_names() {
    let dir = std::env::temp_dir().join(format!("schemafix-attached-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("--help"), "{}").unwrap();
    std::fs::write(dir.join("--schema=other.json"), "{}").unwrap();
    let input = dir.join("input.json");
    std::fs::write(&input, "42").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .current_dir(&dir)
            .args(args)
            .stdin(Stdio::from(std::fs::File::open(&input).unwrap()))
            .output()
            .unwrap()
    };
    let attached = run(&["--schema=--help"]);
    let explicit = run(&["--schema", "./--help"]);
    let empty = run(&["--schema="]);
    let duplicate = run(&["--schema=--help", "--schema", "./--help"]);
    let missing = run(&["--schema", "--schema=other.json"]);
    let literal = run(&["--schema=--schema=other.json"]);
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(missing.status.code(), Some(3), "{missing:?}");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--schema needs a path"));
    assert_eq!(literal.status.code(), Some(0), "{literal:?}");
    assert_eq!(literal.stdout, attached.stdout);

    assert_eq!(attached.status.code(), Some(0), "{attached:?}");
    assert_eq!(attached.stdout, explicit.stdout);
    assert_eq!(attached.stderr, explicit.stderr);
    assert_eq!(empty.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&empty.stderr).contains("--schema needs a path"));
    assert_eq!(duplicate.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("may only be specified once"));
}
