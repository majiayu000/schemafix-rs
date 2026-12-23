use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn complete_single_quoted_inline_fenced_scalars_precede_later_prose() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("'ready'", json!("ready")),
        ("'literal ``` marker'", json!("literal ``` marker")),
        (r"'it\'s ready'", json!("it's ready")),
    ] {
        let raw = format!("Result: ```{body}```\nExample: [9]");
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&expected), "{raw:?}: {out:?}");
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
        assert_eq!(out.fixes()[1].kind, FixKind::SyntaxRepair);
    }
}

#[test]
fn inline_and_block_wrappers_preserve_complete_repairable_scalar_tokens() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let body = "'label [4] and ``` marker'";
    for raw in [
        format!("Result: ```{body}```"),
        format!("Result:\n```json\n{body}``` Done."),
        format!("Result:\n```json\n{body}\n```\nExample: [9]"),
    ] {
        let out = fixer.fix(&raw);
        assert_eq!(
            out.value(),
            Some(&json!("label [4] and ``` marker")),
            "{raw:?}"
        );
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
        assert_eq!(out.fixes()[1].kind, FixKind::SyntaxRepair);
    }
}
