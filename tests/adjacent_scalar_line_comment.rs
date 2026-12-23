use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn line_comment_after_scalar_does_not_truncate_container() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("{\"a\":true// note }\n,\"b\":2}", json!({"a":true,"b":2})),
        ("[3// note ]\r\n,4]", json!([3, 4])),
        ("[null// note ]\n,false]", json!([null, false])),
        ("[1.25e+2// note ]\n,2]", json!([125.0, 2])),
    ] {
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&jsonrepair_rs::jsonrepair(body).unwrap())
                .unwrap(),
            expected,
            "repair library supports complete input {body:?}"
        );
        let outcome = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(outcome.value(), Some(&expected), "{body:?}");
        assert_eq!(outcome.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(outcome.fixes()[0].after, Some(json!(body)));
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
