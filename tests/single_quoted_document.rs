use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn complete_single_quoted_scalar_preserves_internal_brackets() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (raw, expected) in [
        ("'read [1,2] now'", json!("read [1,2] now")),
        ("  'it\\'s {文} [4]'  ", json!("it's {文} [4]")),
        (
            "'literal [5] and ``` code'",
            json!("literal [5] and ``` code"),
        ),
    ] {
        let direct: serde_json::Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(raw).unwrap()).unwrap();
        assert_eq!(direct, expected, "direct repair {raw:?}");
        let out = fixer.fix(raw);
        assert_eq!(out.value(), Some(&expected), "{raw:?}");
        assert_eq!(
            out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
            [FixKind::SyntaxRepair]
        );
    }
}

#[test]
fn single_quoted_prose_with_a_later_document_still_extracts_container() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let raw = "'not the answer' Result: [42]";
    assert_eq!(fixer.fix(raw).value(), Some(&json!([42])));
}

#[test]
fn single_quoted_scalar_after_transport_and_comments_keeps_full_audit() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let body = "'read [1] and {2}'";
    for raw in [
        format!("\u{feff}{body}"),
        format!("/* [99] */ {body}"),
        format!("{body} // example [99]"),
        format!("\u{feff}/* [99] */ {body} # [9]"),
    ] {
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&json!("read [1] and {2}")), "{raw:?}");
        assert_eq!(
            out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
            [FixKind::ExtractJson, FixKind::SyntaxRepair]
        );
        assert_eq!(out.fixes()[0].before, Some(json!(raw)));
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
        assert_eq!(out.fixes()[1].before, Some(json!(body)));
    }
}
