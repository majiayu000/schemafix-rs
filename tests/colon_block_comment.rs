mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn block_comment_after_colon_does_not_close_the_object() {
    let raw = r#"Example: {"a":/* } ] */1,"b":2} end"#;
    let (value, kinds) = expect_fixed(run(&json!({}), raw));
    assert_eq!(value, json!({"a": 1, "b": 2}));
    assert_eq!(kinds, [FixKind::ExtractJson, FixKind::SyntaxRepair]);
}

#[test]
fn adjacent_url_slashes_are_not_a_line_comment() {
    let raw = r#"Example: {"url":https://example.test/a,"b":2} end"#;
    let (value, _) = expect_fixed(run(&json!({}), raw));
    assert_eq!(value, json!({"url": "https://example.test/a", "b": 2}));
}
