mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn a_tilde_fence_keeps_the_complete_scalar_and_its_audit_text() {
    let raw = "Here is the label:\n~~~json\n\"Queue [2] ~~~ 新\"\n~~~\nDone.";
    let out = run(&json!({"type":"string"}), raw);
    assert_eq!(out.value(), Some(&json!("Queue [2] ~~~ 新")));
    assert_eq!(out.fixes().len(), 1);
    let fix = &out.fixes()[0];
    assert_eq!(fix.kind, FixKind::ExtractJson);
    assert_eq!(fix.before, Some(json!(raw)));
    assert_eq!(fix.after, Some(json!(r#""Queue [2] ~~~ 新""#)));
}

#[test]
fn tilde_fence_with_crlf_and_longer_close_still_runs_corrections() {
    let raw = "  ~~~~ json\r\n\"42\"\r\n   ~~~~~ \t\r\nSee [1].";
    let (value, kinds) = expect_fixed(run(&json!({"type":"integer"}), raw));
    assert_eq!(value, json!(42));
    assert_eq!(kinds, [FixKind::ExtractJson, FixKind::StringToNumber]);
}

#[test]
fn a_tilde_fence_does_not_require_a_language_or_closing_line() {
    let (value, kinds) = expect_fixed(run(&json!({"type":"boolean"}), "~~~\nfalse"));
    assert_eq!(value, json!(false));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn prior_documents_and_inline_tildes_keep_their_meaning() {
    for raw in [
        "Result: [1]\n~~~json\n[2]\n~~~",
        "```json\n[1]\n```\n~~~json\n[2]\n~~~",
        "/*\n~~~json\n[2]\n~~~\n*/\n[1]",
        "About ~~~ [1]\n[2]",
        "    ~~~json [1]\n[2]",
    ] {
        let (value, kinds) = expect_fixed(run(&json!({}), raw));
        assert_eq!(value, json!([1]), "{raw}");
        assert_eq!(kinds, [FixKind::ExtractJson]);
    }
}

#[test]
fn bare_cr_and_mixed_endings_preserve_the_original_fenced_body() {
    let body = "\"Claim [99] 新 ~~~\"";
    for (intro, open, close) in [
        ("\r", "\r", "\r"),
        ("\r", "\r\n", "\n"),
        ("\r\n", "\n", "\r"),
    ] {
        let raw = format!("Intro{intro}  ~~~~json{open}{body}{close}   ~~~~~ \t\rSee [7].");
        let out = run(&json!({}), &raw);
        assert_eq!(out.value(), Some(&json!("Claim [99] 新 ~~~")), "{raw:?}");
        assert_eq!(out.fixes().len(), 1);
        let fix = &out.fixes()[0];
        assert_eq!(fix.kind, FixKind::ExtractJson);
        assert_eq!(fix.before, Some(json!(raw)));
        assert_eq!(fix.after, Some(json!(body)));
    }
}

#[test]
fn mixed_ending_extraction_preserves_inner_line_breaks_and_first_document() {
    let body = "[\r\n  42,\r  27\n]";
    let raw = format!("~~~json\r{body}\r~~~\r[7]");
    let out = run(&json!({}), &raw);
    assert_eq!(out.value(), Some(&json!([42, 27])));
    assert_eq!(out.fixes()[0].after, Some(json!(body)));

    let (value, kinds) = expect_fixed(run(&json!({}), "Result: [1]\r~~~json\r[2]\r~~~"));
    assert_eq!(value, json!([1]));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}
