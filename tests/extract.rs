mod common;

use common::{expect_fixed, run};
use schemafix::{FixKind, Outcome};
use serde_json::json;

fn schema() -> serde_json::Value {
    json!({"type": "object", "properties": {"n": {"type": "integer"}}, "required": ["n"]})
}

#[test]
fn extracts_json_from_prose_and_fence() {
    let raw = "Here is the result:\n```json\n{\"n\": 3}\n```\nLet me know!";
    let (value, kinds) = expect_fixed(run(&schema(), raw));
    assert_eq!(value, json!({"n": 3}));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn extracts_inline_json_then_repairs_and_corrects() {
    let raw = "Sure! The arguments are: {n: '3',} Hope this helps.";
    let (value, kinds) = expect_fixed(run(&schema(), raw));
    assert_eq!(value, json!({"n": 3}));
    assert_eq!(
        kinds,
        [
            FixKind::ExtractJson,
            FixKind::SyntaxRepair,
            FixKind::StringToNumber
        ]
    );
}

#[test]
fn prose_without_json_is_invalid() {
    let outcome = run(&schema(), "I could not find that information.");
    assert!(matches!(
        outcome,
        Outcome::Invalid { value: None, .. } | Outcome::Invalid { .. }
    ));
    assert!(
        outcome
            .fixes()
            .iter()
            .all(|f| f.kind != FixKind::ExtractJson)
    );
}

#[test]
fn fence_inside_a_string_value_is_not_a_wrapper() {
    let schema = json!({"type": "object", "properties": {"note": {"type": "string"}}});
    let (value, kinds) = expect_fixed(run(&schema, r#"{"note": "use ``` fences",}"#));
    assert_eq!(value, json!({"note": "use ``` fences"}));
    assert_eq!(kinds, [FixKind::SyntaxRepair]);
}

#[test]
fn truncated_nested_output_is_not_cut_short() {
    let schema = json!({"type": "object", "properties": {
        "a": {"type": "object"}, "b": {"type": "array", "items": {"type": "integer"}}
    }, "required": ["a", "b"]});
    let (value, kinds) = expect_fixed(run(&schema, r#"{"a": {"x": 1}, "b": [1, "2""#));
    assert_eq!(value, json!({"a": {"x": 1}, "b": [1, 2]}));
    assert_eq!(kinds, [FixKind::SyntaxRepair, FixKind::StringToNumber]);
}

#[test]
fn keeps_backticks_inside_a_markdown_fenced_json_string() {
    let schema = json!({"type": "object", "properties": {
        "note": {"type": "string"},
        "id": {"type": "integer"}
    }, "required": ["note", "id"]});
    let raw = "Result:\r\n```json\r\n{\"note\": \"use ``` inline\", \"id\": 3}\r\n```  \r\nDone.";
    let (value, kinds) = expect_fixed(run(&schema, raw));
    assert_eq!(value, json!({"note": "use ``` inline", "id": 3}));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn bare_cr_backtick_wrappers_keep_complete_json_tokens() {
    let schema = json!({"type": "string"});
    let raw = "Result:\r```json\r\"label [7]\"\r``` \rDone.";
    let (value, kinds) = expect_fixed(run(&schema, raw));
    assert_eq!(value, json!("label [7]"));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn longer_backtick_fence_keeps_shorter_lines_inside_json_comments() {
    let raw = "Here:\n````json\n{ /*\n```\n*/ \"label\": \"Queue\" }\n````\nDone.";
    assert_eq!(
        run(&json!({}), raw).value(),
        Some(&json!({"label":"Queue"}))
    );
}

#[test]
fn unclosed_backtick_wrapper_keeps_complete_json_with_embedded_backticks() {
    let schema = json!({"type": "object", "required": ["note", "id"]});
    let raw = "Result:\n```json\n{\"note\": \"use ``` inline\", \"id\": 3}\n";
    let (value, kinds) = expect_fixed(run(&schema, raw));
    assert_eq!(value, json!({"note": "use ``` inline", "id": 3}));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn inline_closing_backticks_still_extract_before_trailing_prose() {
    let schema = json!({"type": "object"});
    let raw = "Result:\n```json\n{\"id\": 3}``` done";
    let (value, kinds) = expect_fixed(run(&schema, raw));
    assert_eq!(value, json!({"id": 3}));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn inline_closing_marker_after_embedded_backticks_keeps_the_document() {
    let raw = "Result:\n```json\n{\"note\": \"use ``` inline\", \"n\": 3}``` Done.";
    let out = run(&schema(), raw);
    assert_eq!(
        out.value(),
        Some(&json!({"note": "use ``` inline", "n": 3}))
    );
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
    assert_eq!(
        out.fixes()[0].after,
        Some(json!(r#"{"note": "use ``` inline", "n": 3}"#))
    );
}

#[test]
fn inline_fence_before_later_prose_lines_keeps_the_document() {
    let raw = "Result: ```{\"note\": \"literal ```\", \"id\": 3}```\r\nExample: [9]";
    let out = run(&json!({"type": "object"}), raw);
    assert_eq!(out.value(), Some(&json!({"note":"literal ```","id":3})));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
    assert_eq!(
        out.fixes()[0].after,
        Some(json!(r#"{"note": "literal ```", "id": 3}"#))
    );
}
