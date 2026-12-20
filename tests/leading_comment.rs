mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn leading_comment_brackets_are_not_the_document() {
    for raw in [
        "/* sample [1] */ {\"n\":2}",
        "// old {\"n\":1}\n{\"n\":2}",
        "# previous [1]\r\n{\"n\":2}",
        "/* old [1] *//* more {\"n\":1} */\n{\"n\":2}\nDone!",
    ] {
        let (value, kinds) = expect_fixed(run(&json!({}), raw));
        assert_eq!(value, json!({"n":2}), "{raw:?}");
        assert_eq!(kinds, [FixKind::ExtractJson]);
    }
}

#[test]
fn after_the_comments_fences_and_scalars_remain_available() {
    let fence = "\x60\x60\x60";
    let raw = format!("/* old [1] */\n{fence}json\n[2]\n{fence}\nDone");
    let (value, kinds) = expect_fixed(run(&json!({}), &raw));
    assert_eq!(value, json!([2]));
    assert_eq!(kinds, [FixKind::ExtractJson]);
    let raw = r#"/* old [1] */ "read [2] now""#;
    let (value, kinds) = expect_fixed(run(&json!({}), raw));
    assert_eq!(value, json!("read [2] now"));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn preserve_actual_data_and_do_not_strip_inline_prose() {
    let raw = r#"{"note":"/* old [1] */", "n":2}"#;
    assert!(matches!(
        run(&json!({}), raw),
        schemafix::Outcome::Valid { .. }
    ));
    let raw = r#"See issue #18: {"n":2}"#;
    let (value, kinds) = expect_fixed(run(&json!({}), raw));
    assert_eq!(value, json!({"n":2}));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}

#[test]
fn leading_line_comments_allow_bare_cr_and_crlf() {
    for (comment, ending) in [
        ("// example [1]", "\r"),
        ("# example [1]", "\r"),
        ("// example [1]", "\r\n"),
        ("# example [1]", "\n"),
    ] {
        let raw = format!("{comment}{ending}[2]");
        let out = run(&json!({}), &raw);
        assert_eq!(out.value(), Some(&json!([2])), "{raw:?}");
        assert_eq!(out.fixes().len(), 1);
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!("[2]")));
    }
}
