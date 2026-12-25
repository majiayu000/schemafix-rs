use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn complete_malformed_double_quoted_fenced_scalars_keep_internal_markers() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        (
            "\"label [4]\tand ``` marker\"",
            json!("label [4]\tand ``` marker"),
        ),
        (
            "\"say \\\"hello\\\" ```\t世界\"",
            json!("say \"hello\" ```\t世界"),
        ),
    ] {
        let repaired = jsonrepair_rs::jsonrepair(body).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&repaired).unwrap(),
            expected
        );
        for raw in [
            format!("Result: ```{body}```"),
            format!("Result: ```{body}```\nExample: [9]"),
            format!("Result:\n```json\n{body}``` Done."),
            format!("Result:\n```json\n{body}\n```\nExample: [9]"),
        ] {
            let out = fixer.fix(&raw);
            assert_eq!(out.value(), Some(&expected), "{raw:?}: {out:?}");
            assert_eq!(
                out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
                [FixKind::ExtractJson, FixKind::SyntaxRepair]
            );
            assert_eq!(out.fixes()[0].before, Some(json!(raw)));
            assert_eq!(out.fixes()[0].after, Some(json!(body)));
            assert_eq!(out.fixes()[1].before, Some(json!(body)));
        }
    }
}

#[test]
fn strict_double_quoted_scalar_controls() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let out = fixer.fix("Result: ```\"literal ``` marker\"```\nExample: [9]");
    assert_eq!(out.value(), Some(&json!("literal ``` marker")));
    assert_eq!(
        out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        [FixKind::ExtractJson]
    );
    let out = fixer.fix("Result: ```\"ready\"```\nExample: [9]");
    assert_eq!(out.value(), Some(&json!("ready")));
    assert_eq!(
        out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        [FixKind::ExtractJson]
    );
}
