use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn a_tilde_example_inside_a_trailing_comment_is_not_the_document() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for raw in [
        "true /* sample:\n~~~json\nfalse\n~~~\n*/",
        "/* intro */ \ntrue /* sample:\n~~~json\nfalse\n~~~\n*/",
        "true /* sample:\r~~~json\rfalse\r~~~\r*/",
    ] {
        let outcome = fixer.fix(raw);
        assert_eq!(
            outcome.value(),
            Some(&json!(true)),
            "trailing comment fence displaced the document: {raw}"
        );
        assert_eq!(outcome.fixes().len(), 1);
        assert_eq!(outcome.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(outcome.fixes()[0].before, Some(json!(raw)));
        assert_eq!(outcome.fixes()[0].after, Some(json!("true")));
    }

    let raw = "Example:\n~~~json\nfalse\n~~~";
    let outcome = fixer.fix(raw);
    assert_eq!(outcome.value(), Some(&json!(false)));
}
