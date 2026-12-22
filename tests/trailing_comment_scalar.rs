use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn trailing_comments_do_not_replace_a_scalar_with_a_sample_container() {
    let fixer = Fixer::new(&json!({"type": "boolean"})).unwrap();
    for raw in [
        "true // illustrative [false]",
        "true # illustrative [false]",
        "true /* illustrative [false] */\r\n// another sample {false}",
        "/* intro */ true // illustrative [false]",
    ] {
        let outcome = fixer.fix(raw);
        assert_eq!(
            outcome.value(),
            Some(&json!(true)),
            "lost scalar before trailing comment: {raw}"
        );
        assert_eq!(outcome.fixes().len(), 1);
        assert_eq!(outcome.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(outcome.fixes()[0].before, Some(json!(raw)));
        assert_eq!(outcome.fixes()[0].after, Some(json!("true")));
    }
}
