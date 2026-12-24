use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn complete_malformed_double_quoted_scalars_preserve_internal_brackets() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (raw, expected) in [
        ("\"read [1,2]\nnow\"", json!("read [1,2]\nnow")),
        ("\"line {文}\t[4]\"", json!("line {文}\t[4]")),
        (
            "\"literal [5] and ```\ncode\"",
            json!("literal [5] and ```\ncode"),
        ),
        (
            "\"say \\\"hi\\\" [6]\rnext\"",
            json!("say \"hi\" [6]\rnext"),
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
fn complete_malformed_double_quoted_scalar_with_transport_and_comments_keeps_audit() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let body = "\"read [1]\n{2}\"";
    for raw in [
        format!("\u{feff}{body}"),
        format!("/* [99] */ {body}"),
        format!("{body} // example [99]"),
        format!("\u{feff}/* [99] */ {body} # [9]"),
    ] {
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&json!("read [1]\n{2}")), "{raw:?}");
        assert_eq!(
            out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
            [FixKind::ExtractJson, FixKind::SyntaxRepair]
        );
        assert_eq!(out.fixes()[0].before, Some(json!(raw)));
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
        assert_eq!(out.fixes()[1].before, Some(json!(body)));
    }
}

#[test]
fn double_quoted_prose_followed_by_document_is_not_a_complete_scalar() {
    let fixer = Fixer::new(&json!({})).unwrap();
    assert_eq!(
        fixer.fix("\"not the answer\" Result: [42]").value(),
        Some(&json!([42]))
    );
}
