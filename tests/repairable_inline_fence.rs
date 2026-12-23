use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn inline_repairable_containers_precede_later_prose() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("{count: 3,}", json!({"count":3})),
        (
            "['first', 'literal ``` marker',]",
            json!(["first", "literal ``` marker"]),
        ),
    ] {
        let raw = format!("Result: ```{body}```\nExample: [9]");
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&expected), "{raw:?}");
        assert_eq!(
            out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
            [FixKind::ExtractJson, FixKind::SyntaxRepair]
        );
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}

#[test]
fn repairable_container_with_inline_close_keeps_embedded_marker() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let body = r#"{"note":"literal ``` marker", "count": 3,}"#;
    let raw = format!("Result:\n```json\n{body}``` Done.");
    let out = fixer.fix(&raw);
    assert_eq!(
        out.value(),
        Some(&json!({"note":"literal ``` marker","count":3}))
    );
    assert_eq!(out.fixes()[0].after, Some(json!(body)));
}
