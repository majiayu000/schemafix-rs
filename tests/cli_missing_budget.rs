use std::process::{Command, Stdio};

#[test]
fn cli_reports_a_missing_budget_before_another_option() {
    for (tail, expected) in [
        ("--valid-only", "--max-input-bytes needs a number"),
        ("--schema=missing.json", "--max-input-bytes needs a number"),
        ("--max-input-bytes=4", "--max-input-bytes needs a number"),
        ("-1", "--max-input-bytes: not a number: -1"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_schemafix"))
            .args(["--max-input-bytes", tail])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        assert_eq!(
            String::from_utf8(out.stderr).unwrap().trim_end(),
            format!("schemafix: {expected}"),
        );
    }
}
