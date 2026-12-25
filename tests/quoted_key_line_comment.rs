use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};
#[test]
fn quoted_key_colon_line_comments_keep_wrapped_document_whole() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let mut failures = Vec::new();
    for key in ["\"a\"", "'a'", "\"a\\u0062\"", "\"u/é~\""] {
        for spacing in ["", " ", "\t"] {
            for marker in ["//", "#"] {
                for newline in ["\n", "\r\n", "\r"] {
                    for comment in [" ] } note", " } [ sample \"text\"", " { } [ ]"] {
                        let body =
                            format!("{{{key}{spacing}:{marker}{comment}{newline}1,\"b\":2}}");
                        let expected: Value =
                            serde_json::from_str(&jsonrepair_rs::jsonrepair(&body).unwrap())
                                .unwrap();
                        let outcome = fixer.fix(&format!("Result: {body} Done."));
                        if outcome.value() != Some(&expected)
                            || outcome.fixes().first().is_none_or(|fix| {
                                fix.kind != FixKind::ExtractJson || fix.after != Some(json!(body))
                            })
                        {
                            failures.push(body);
                        }
                    }
                }
            }
        }
    }
    eprintln!("{} extraction mismatches", failures.len());
    assert!(failures.is_empty(), "first {:?}", failures.first());
}
#[test]
fn unquoted_urls_and_key_colon_block_comment_controls() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for body in [
        r#"{"a":https://example.test/a,"b":2}"#,
        r#"{"a":http://example.test/a#frag,"b":2}"#,
        r#"{"a":abc//def,"b":2}"#,
        r#"{"a":/* } ] */1,"b":2}"#,
        r#"{"a":"https://example.test/[x]","b":2}"#,
        "{\"a\": // }\n1,\"b\":2}",
    ] {
        let expected: Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
        let outcome = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(outcome.value(), Some(&expected), "{body:?}");
        assert_eq!(outcome.fixes()[0].after, Some(json!(body)));
    }
}
