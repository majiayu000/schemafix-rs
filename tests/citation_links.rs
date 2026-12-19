mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn citation_number_is_not_the_result_even_when_both_arrays_validate() {
    let schema = json!({"type":"array", "items":{"type":"integer"}});
    let raw = "Based on [1](https://example.invalid/doc): [7,8] then [9]";
    let outcome = run(&schema, raw);
    let (value, kinds) = expect_fixed(outcome.clone());
    assert_eq!(value, json!([7, 8]));
    assert_eq!(kinds, [FixKind::ExtractJson]);
    assert_eq!(outcome.fixes()[0].before, Some(json!(raw)));
    assert_eq!(outcome.fixes()[0].after, Some(json!("[7,8]")));
}

#[test]
fn links_before_a_document_do_not_block_further_corrections() {
    let schema = json!({"type":"object", "properties":{"n":{"type":"integer"}}});
    let prefix = "See [参考](http://example.invalid/a(b)/c) and [2](https://example.invalid/b)";
    for body in ["{\"n\":\"3\"}", "```json\n{\"n\":\"3\"}\n```"] {
        let (value, kinds) = expect_fixed(run(&schema, &format!("{prefix}:\n{body}")));
        assert_eq!(value, json!({"n":3}));
        assert_eq!(kinds, [FixKind::ExtractJson, FixKind::StringToNumber]);
    }
}

#[test]
fn keeps_real_arrays_and_link_text_inside_values() {
    for text in [
        "[7] (one sample), followed by [8]",
        "[7](one sample), followed by [8]",
        "[7](https://example.invalid/incomplete then [8]",
        "[7] then [8](https://example.invalid/doc)",
    ] {
        let (value, _) = expect_fixed(run(&json!({}), text));
        assert_eq!(value, json!([7]), "{text}");
    }
    let expected = json!({"note":"See [1](https://example.invalid/doc) for [8]"});
    let (value, _) = expect_fixed(run(&json!({}), &format!("Output: {expected}")));
    assert_eq!(value, expected);
}
