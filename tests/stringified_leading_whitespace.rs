use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn leading_json_whitespace_keeps_container_and_audit_exact() {
    let object = Fixer::new(&json!({"type": "object"})).unwrap();
    let array = Fixer::new(&json!({"type": "array"})).unwrap();
    for prefix in ["", " ", "\t", "\r", "\n", " \n\t\r ", "\u{feff}\r\n\t"] {
        for (fixer, document, expected) in [
            (
                &object,
                r#"{"name":"é ","n":7}"#,
                json!({"name":"é ","n":7}),
            ),
            (&array, r#"["é ",7]"#, json!(["é ", 7])),
        ] {
            let encoded = json!(format!("{prefix}{document} \r\n"));
            let outcome = fixer.fix(&encoded.to_string());
            assert!(matches!(outcome, Outcome::Fixed { .. }));
            assert_eq!(outcome.value(), Some(&expected));
            let [fix] = outcome.fixes() else {
                panic!("expected one correction")
            };
            assert_eq!(fix.kind, FixKind::ParseStringifiedJson);
            assert_eq!(fix.path.as_str(), "");
            assert_eq!(fix.before.as_ref(), Some(&encoded));
            assert_eq!(fix.after.as_ref(), Some(&expected));
        }
    }
    for text in [
        "",
        " \t\r\n ",
        "\u{feff}",
        "\u{a0}{}",
        "\u{2003}{}",
        "\u{000b}{}",
        " \u{feff}{}",
        "\u{feff}\u{feff}{}",
        " {",
        " {} x",
        " [1]",
        " 1",
    ] {
        let encoded = json!(text);
        let outcome = object.fix(&encoded.to_string());
        assert!(matches!(outcome, Outcome::Invalid { .. }), "{text:?}");
        assert_eq!(outcome.value(), Some(&encoded));
        assert!(outcome.fixes().is_empty());
    }
    let encoded = json!("  [1] trailing");
    let outcome = array.fix(&encoded.to_string());
    assert_eq!(outcome.value(), Some(&json!([encoded])));
    assert_eq!(outcome.fixes()[0].kind, FixKind::WrapInArray);
}
