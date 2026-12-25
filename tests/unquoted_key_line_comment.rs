use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};

#[test]
fn unquoted_key_colon_line_comment_preserves_wrapped_object() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let mut failures = Vec::new();
    for key in ["a", "abc_1", "café", "some-key"] {
        for marker in ["//", "#"] {
            for ending in ["\n", "\r\n", "\r"] {
                let body = format!("{{{key}:{marker} }} ] note{ending}1, \"b\": 2}}");
                let expected: Value =
                    serde_json::from_str(&jsonrepair_rs::jsonrepair(&body).unwrap()).unwrap();
                let result = fixer.fix(&format!("Result: {body} Done."));
                if result.value() != Some(&expected)
                    || result.fixes().first().is_none_or(|f| {
                        f.kind != FixKind::ExtractJson || f.after != Some(json!(body))
                    })
                {
                    failures.push((body, expected, result));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} mismatches: {:?}",
        failures.len(),
        failures.first()
    );
}

#[test]
fn line_comments_after_nested_unquoted_keys_and_url_controls() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for body in [
        "{outer:[{first:0, next:// } ]\n2, end:3},4], last:5}",
        "{outer:{first:0, next:# } ]\r2}, last:5}",
        "{url:https://example.test/a, b:2}",
        "{nested:[https://example.test/a, http://example.test/b], url:https://example.test/c}",
        "{nested:{url:https://example.test/a}, url:https://example.test/b}",
        "[1,https://example.test/a,3]",
        "{url:http://example.test/a#frag, next:2}",
    ] {
        let expected: Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
        let result = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(result.value(), Some(&expected), "{body}");
        assert_eq!(result.fixes()[0].after, Some(json!(body)), "{body}");
    }
}
