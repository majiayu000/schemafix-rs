use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn adjacent_comments_do_not_end_wrapped_json_early() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("[1/* first *//* ] */,2]", json!([1, 2])),
        ("{\"x\":/* first *//* } */1,\"y\":2}", json!({"x":1,"y":2})),
        ("[1/* first */// ]\n,2]", json!([1, 2])),
        ("[1/* first */ /* ] */,2]", json!([1, 2])),
    ] {
        let raw = format!("Result: {body} Done.");
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&expected), "{body}");
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}
