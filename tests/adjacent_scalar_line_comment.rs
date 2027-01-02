use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn line_comment_after_scalar_does_not_truncate_container() {
    let fixer = Fixer::new(&json!({})).unwrap();
    // A downstream crate can enable serde_json/arbitrary_precision. It keeps
    // decimal/exponent spelling instead of serializing a binary float; assert
    // the exact representation for the active mode, not just numeric equality.
    let precise = serde_json::Number::from_u128(u128::MAX).is_some();
    for (body, ordinary, arbitrary) in [
        (
            "{\"a\":true// note }\n,\"b\":2}",
            r#"{"a":true,"b":2}"#,
            r#"{"a":true,"b":2}"#,
        ),
        ("[3// note ]\r\n,4]", "[3,4]", "[3,4]"),
        ("[null// note ]\n,false]", "[null,false]", "[null,false]"),
        ("[1.25e+2// note ]\n,2]", "[125.0,2]", "[1.25e+2,2]"),
        ("[-2.5e-1// note ]\n,3]", "[-0.25,3]", "[-2.5e-1,3]"),
        ("[1.2500// note ]\r\n,4]", "[1.25,4]", "[1.2500,4]"),
    ] {
        let expected_json = if precise { arbitrary } else { ordinary };
        let expected: serde_json::Value = serde_json::from_str(expected_json).unwrap();
        let repaired = jsonrepair_rs::jsonrepair(body).unwrap();
        let direct: serde_json::Value = serde_json::from_str(&repaired).unwrap();
        assert_eq!(
            direct, expected,
            "repair library supports complete input {body:?}"
        );
        assert_eq!(direct.to_string(), expected_json, "{body:?}");

        let raw = format!("Result: {body} Done.");
        let outcome = fixer.fix(&raw);
        assert_eq!(outcome.value(), Some(&expected), "{body:?}");
        assert_eq!(
            outcome.value().unwrap().to_string(),
            expected_json,
            "{body:?}"
        );
        let fixes = outcome.fixes();
        assert_eq!(fixes.len(), 2, "{body:?}");
        assert_eq!(fixes[0].kind, FixKind::ExtractJson);
        assert_eq!(fixes[0].path.as_str(), "");
        assert_eq!(fixes[0].before, Some(json!(raw)));
        assert_eq!(fixes[0].after, Some(json!(body)));
        assert_eq!(fixes[1].kind, FixKind::SyntaxRepair);
        assert_eq!(fixes[1].path.as_str(), "");
        assert_eq!(fixes[1].before, Some(json!(body)));
        assert_eq!(fixes[1].after, Some(json!(repaired)));
    }
}

#[test]
fn scalar_like_url_and_unquoted_slash_suffix_remain_data() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let body = r#"{"link":https://example.test/path,"name":abc//def,"value":1abc//def}"#;
    let direct: serde_json::Value =
        serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
    assert_eq!(
        fixer.fix(&format!("Result: {body} Done.")).value(),
        Some(&direct)
    );
}
