use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn inline_scalar_wrappers_before_later_prose_keep_the_first_value() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("true", json!(true)),
        ("false", json!(false)),
        ("null", json!(null)),
        ("-42", json!(-42)),
        ("3.25", json!(3.25)),
        (r#""literal ```""#, json!("literal ```")),
    ] {
        let raw = format!("Result: ```{body}```\r\nExample: [9]");
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&expected), "{raw:?}");
        assert_eq!(out.fixes().len(), 1);
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}
