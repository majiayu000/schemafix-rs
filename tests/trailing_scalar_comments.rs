mod common;

use common::{expect_fixed, run};
use schemafix::{FixKind, Outcome};
use serde_json::json;

#[test]
fn trailing_comment_examples_do_not_replace_a_complete_scalar() {
    for (raw, expected) in [
        (r#"77 // {"example":true}"#, json!(77)),
        ("false /* [3] */", json!(false)),
        ("null # [33]", json!(null)),
        ("true/* [0] */", json!(true)),
        ("42// [5]", json!(42)),
        ("-1.25e2 // [0]", json!(-125.0)),
        (
            r#""文档 [2] // \"quoted\"" /* [3] */"#,
            json!("文档 [2] // \"quoted\""),
        ),
        ("/* [1] */ true // [2]\r\n # [3]\n /* [4] */", json!(true)),
    ] {
        let (value, kinds) = expect_fixed(run(&json!({}), raw));
        assert_eq!(value, expected, "{raw:?}");
        assert_eq!(kinds, [FixKind::ExtractJson]);
    }
}

#[test]
fn document_signature_precedes_the_scalar_and_its_comments() {
    for raw in ["\u{feff}null // [7]", "\u{feff} /* [99] */ null // [7]"] {
        let (value, kinds) = expect_fixed(run(&json!({}), raw));
        assert_eq!(value, json!(null), "{raw:?}");
        assert_eq!(kinds, [FixKind::ExtractJson]);
    }
}

#[test]
fn a_scalar_requires_a_comment_only_suffix() {
    for raw in [
        "77 kg, answer: [42]",
        "77 /* estimate */ answer: [42]",
        "77 // estimate\n[42]",
        "77 // estimate\r[42]",
        "77 [42]",
    ] {
        let (value, _) = expect_fixed(run(&json!({}), raw));
        assert_eq!(value, json!([42]), "{raw:?}");
    }
    let raw = r#""read [1] // [2]""#;
    assert!(matches!(run(&json!({}), raw), Outcome::Valid { .. }));
}
