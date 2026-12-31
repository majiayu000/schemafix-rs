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

#[test]
fn a_link_does_not_hide_a_later_document_or_its_comments() {
    let link = "[1](https://example.invalid/doc)";
    for (raw, expected) in [
        (
            format!("{link}\n```\n```\n{link} {{\"n\":3}}"),
            json!({"n":3}),
        ),
        (format!("{link}: {{\"n\":3,}}"), json!({"n":3})),
        (
            "![1](https://example.invalid/a.png) [7,8]".to_string(),
            json!([7, 8]),
        ),
        (format!("{link}{link} ```json\n77\n```"), json!(77)),
        // No other candidate: extraction stays as it was.
        (format!("See {link}."), json!([1])),
    ] {
        let (value, _) = expect_fixed(run(&json!({}), &raw));
        assert_eq!(value, expected, "{raw:?}");
    }
}

#[test]
fn quoted_link_titles_do_not_replace_the_answer_with_a_citation_number() {
    let schema = json!({"type":"array", "items":{"type":"integer"}});
    for link in [
        r#"[1](https://example.invalid/doc "Table [3]")"#,
        r#"[1](http://example.invalid/a(b) '参考 (版)')"#,
        r#"[1](https://example.invalid/doc "page \"4\" ) [5]"  )"#,
        "[1](https://example.invalid/doc\t'appendix')",
    ] {
        for answer in [
            "[7,8] then [9]",
            "```json\n[7,8]\n```",
            "~~~json\n[7,8]\n~~~",
        ] {
            let raw = format!("See {link}:\n{answer}");
            let out = run(&schema, &raw);
            assert_eq!(out.value(), Some(&json!([7, 8])), "{raw}");
            assert_eq!(out.fixes().len(), 1);
            let fix = &out.fixes()[0];
            assert_eq!(fix.kind, FixKind::ExtractJson);
            assert_eq!(fix.before, Some(json!(raw)));
            assert_eq!(fix.after, Some(json!("[7,8]")));
        }
    }
}

#[test]
fn incomplete_links_and_standalone_citations_keep_the_first_array() {
    for raw in [
        r#"[1](https://example.invalid/doc "title")"#,
        r#"[1](https://example.invalid/doc "title" [7,8]"#,
        r#"[1](https://example.invalid/doc "title) [7,8]"#,
        r#"[1](https://example.invalid/doc "title" extra) [7,8]"#,
        r#"[1](https://example.invalid/a(b "title") [7,8]"#,
        r#"[1](https:// "title") [7,8]"#,
        "[1](https://example.invalid/doc 'line\nbreak') [7,8]",
    ] {
        let out = run(&json!({}), raw);
        assert_eq!(out.value(), Some(&json!([1])), "{raw}");
    }
}
