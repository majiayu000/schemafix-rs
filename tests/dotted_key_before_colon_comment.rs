use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};

#[test]
fn comments_after_unquoted_dotted_keys_preserve_wrapped_objects() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let mut failures = Vec::new();
    for key in ["a.b", "first.name", "café.zone", "v1.2", ".hidden", "a..b"] {
        for comment in [
            "/* } ] note */",
            "// } ] note\n",
            "// } ] note\r\n",
            "// } ] note\r",
        ] {
            for body in [
                format!("{{{key}{comment}: 1, next: 2}}"),
                format!("{{outer: [{{initial: 0,{key}{comment}: 1}}, 2], next: 3}}"),
            ] {
                let direct: Value =
                    serde_json::from_str(&jsonrepair_rs::jsonrepair(&body).unwrap()).unwrap();
                let expected = if body.starts_with("{outer:") {
                    json!({"outer":[{"initial":0, (key): 1}, 2], "next":3})
                } else {
                    json!({(key):1, "next":2})
                };
                if !comment.ends_with('\r') {
                    assert_eq!(direct, expected, "direct repair {body}");
                }
                let expected = direct;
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
        "{} mismatches; first: {:?}",
        failures.len(),
        failures.first()
    );
}

#[test]
fn dotted_data_and_existing_comment_boundaries_keep_their_meaning() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for body in [
        "{a:1.25/* } ] */, next:2}",
        "{url:https://example.test/a.b, next:2}",
        "{nested:[https://example.test/a.b,3], last:2}",
        "{\"a.b\":\"https://example.test/a.b/* not a comment */\", next:2}",
        "{a.b:1,next:2}",
        "{simple/* } ] */:1,next:2}",
        "{a.b/* } ] *//* [ } */:1,next:2}",
        "{nested:{café.zone/* } */:1},last:2}",
    ] {
        let expected: Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
        let raw = format!("Result: {body} Done.");
        let result = fixer.fix(&raw);
        assert_eq!(result.value(), Some(&expected), "{body}");
        assert_eq!(result.fixes()[0].after, Some(json!(body)), "{body}");
    }
}
