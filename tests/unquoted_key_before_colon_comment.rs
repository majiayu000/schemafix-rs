use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};

#[test]
fn comments_between_unquoted_key_and_colon_do_not_truncate_wrapped_json() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let mut failures = Vec::new();
    for key in ["a", "first_key", "some-key", "café"] {
        for comment in [
            "/* } ] note */",
            "// } ] note\n",
            "// } ] note\r",
            "// } ] note\r\n",
            "/* } ] */ /* [ } */",
        ] {
            for body in [
                format!("{{{key}{comment}: 1, next: 2}}"),
                format!("{{outer: [{{initial: 0,{key}{comment}: 1}}, 2], next: 3}}"),
            ] {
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
fn adjacent_comments_after_values_and_quoted_keys_keep_their_meaning() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for body in [
        "{url:https://example.test/a, next:2}",
        "[https://example.test/a, 2]",
        "{\"a\"/* } ] */:1, next:2}",
        "{a:1/* } ] */, next:2}",
        "{a:// } ]\n1, next:2}",
        "{a /* } ] */:1, next:2}",
    ] {
        let expected: Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
        let result = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(result.value(), Some(&expected), "{body}");
        assert_eq!(result.fixes()[0].after, Some(json!(body)), "{body}");
    }
}
