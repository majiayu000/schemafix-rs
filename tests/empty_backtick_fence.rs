mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn empty_backtick_example_does_not_hide_next_scalar() {
    let raw = "Example:\r\n````json\r\n \t\r\n`````\r\nResult:\n```json\nfalse\n```\n";
    let (value, kinds) = expect_fixed(run(&json!({"type":"boolean"}), raw));
    assert_eq!(value, json!(false));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn empty_backtick_example_does_not_hide_a_later_tilde_document() {
    let raw = "```json\n  \n```\n\n~~~json\n\"literal [1]\"\n~~~\n";
    let out = run(&json!({}), raw);
    assert_eq!(out.value(), Some(&json!("literal [1]")));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
    assert_eq!(out.fixes()[0].before, Some(json!(raw)));
    assert_eq!(out.fixes()[0].after, Some(json!("\"literal [1]\"")));
}
