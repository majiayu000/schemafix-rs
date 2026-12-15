mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn comment_brackets_do_not_turn_the_first_member_into_the_entire_object() {
    for comment in ["/* } */", "// ]\n", "# ]\r\n", "/* 注释 ]\n\" */"] {
        let raw = format!(r#"{{"a":1, {comment} "b":2}}"#);
        let (value, kinds) = expect_fixed(run(&json!({}), &raw));
        assert_eq!(value, json!({"a":1,"b":2}), "{comment:?}");
        assert_eq!(kinds, [FixKind::SyntaxRepair]);
    }
}

#[test]
fn extract_the_first_array_without_counting_comment_delimiters() {
    for comment in ["/* ] */", "/* [ */", "// }\n", "# [\n"] {
        let raw = format!("摘要 [1,{comment}2] 之后 [3]");
        let (value, kinds) = expect_fixed(run(&json!({}), &raw));
        assert_eq!(value, json!([1, 2]), "{comment:?}");
        assert_eq!(kinds, [FixKind::ExtractJson, FixKind::SyntaxRepair]);
    }
}

#[test]
fn leave_quoted_markers_and_bare_urls_intact() {
    let expected = json!({"note":"/* ] */ # } // [","ok":true});
    let (value, kinds) = expect_fixed(run(&json!({}), &format!("Start {expected} end")));
    assert_eq!(value, expected);
    assert_eq!(kinds, [FixKind::ExtractJson]);
    let raw = r#"{"url":https://example.test/abc,"ok":true} rest"#;
    let (value, _) = expect_fixed(run(&json!({}), raw));
    assert_eq!(value, json!({"url":"https://example.test/abc","ok":true}));
}
