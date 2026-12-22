mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn citation_before_tilde_fence_does_not_hide_the_document() {
    let link = "[1](https://example.invalid/doc)";
    for (raw, body, expected) in [
        (
            format!("See {link}.\n~~~json\nfalse\n~~~"),
            "false",
            json!(false),
        ),
        (
            format!("See {link}.\r\n  ~~~~json\r\n\"a [7]\"\r\n~~~~~\r\n"),
            "\"a [7]\"",
            json!("a [7]"),
        ),
        (
            format!("{link}\n[2](http://example.invalid/x(y))\n~~~json\n[7,8]\n~~~"),
            "[7,8]",
            json!([7, 8]),
        ),
        (
            format!("{link}\n~~~json\n~~~\n~~~json\n77\n~~~"),
            "77",
            json!(77),
        ),
    ] {
        let outcome = run(&json!({}), &raw);
        let (value, kinds) = expect_fixed(outcome.clone());
        assert_eq!(value, expected, "{raw:?}");
        assert_eq!(kinds, [FixKind::ExtractJson]);
        assert_eq!(outcome.fixes()[0].before, Some(json!(raw)));
        assert_eq!(outcome.fixes()[0].after, Some(json!(body)));
    }
    for (raw, expected) in [
        (format!("See {link}.\n~~~\n~~~"), json!([1])),
        (format!("{link} [3]\n~~~json\n[7,8]\n~~~"), json!([3])),
        (
            format!("{link} ```json\n77\n```\n~~~json\n88\n~~~"),
            json!(77),
        ),
        (
            "[1](https://example.invalid/incomplete\n~~~json\nfalse\n~~~".to_string(),
            json!([1]),
        ),
    ] {
        let (value, _) = expect_fixed(run(&json!({}), &raw));
        assert_eq!(value, expected, "{raw:?}");
    }
}
