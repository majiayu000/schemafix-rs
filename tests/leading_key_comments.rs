use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};

#[test]
fn preceding_comments_do_not_hide_unquoted_key_before_slash_comment() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let mut failures = Vec::new();
    for prefix in [
        "/* prior */",
        "/* prior *//* chained */",
        "/* prior */ ",
        "// prior\n",
        "# prior\n",
    ] {
        for key in ["name", "a.b", "café"] {
            for suffix in ["/* } ] */", "// } ]\n", "// } ]\r\n"] {
                for body in [
                    format!("{{{prefix}{key}{suffix}:1,next:2}}"),
                    format!("{{first:0,{prefix}{key}{suffix}:1,next:2}}"),
                    format!("{{outer:[{{{prefix}{key}{suffix}:1}},2],next:3}}"),
                ] {
                    let repaired = jsonrepair_rs::jsonrepair(&body).unwrap();
                    let direct: Value = serde_json::from_str(&repaired).unwrap();
                    let raw = format!("Result: {body} Done.");
                    let result = fixer.fix(&raw);
                    if result.value() != Some(&direct)
                        || !full_audit(&result, &raw, &body, &repaired)
                    {
                        failures.push((body, direct, result));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} mismatches, first {:?}",
        failures.len(),
        failures.first()
    );
}

fn full_audit(result: &schemafix::Outcome, raw: &str, body: &str, repaired: &str) -> bool {
    matches!(
        result.fixes(),
        [extract, repair] if extract.kind == FixKind::ExtractJson
            && extract.path.as_str().is_empty()
            && extract.before == Some(json!(raw))
            && extract.after == Some(json!(body))
            && repair.kind == FixKind::SyntaxRepair
            && repair.path.as_str().is_empty()
            && repair.before == Some(json!(body))
            && repair.after == Some(json!(repaired))
    )
}

#[test]
fn comment_trivia_preserves_existing_key_value_and_array_boundaries() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let mut count = 0;
    for prefix in ["", "/* leading */ ", "// leading\n", "# leading\n"] {
        for body in [
            format!("{{{prefix}name:1,next:2}}"),
            format!("{{{prefix}a.b:1,next:2}}"),
            format!("{{{prefix}\"name\"/* }} ] */:1,next:2}}"),
            format!("{{{prefix}'name'/* }} ] */:1,next:2}}"),
            format!("{{{prefix}url:https://example.test/a.b,next:2}}"),
            format!("{{{prefix}value:1.25/* }} ] */,next:2}}"),
            format!("{{{prefix}value: [1/* }} ] */,2],next:3}}"),
            format!("{{outer:{{{prefix}name:1}},next:2}}"),
            format!("[{prefix}1 /* }} ] */,2]"),
        ] {
            let repaired = jsonrepair_rs::jsonrepair(&body).unwrap();
            let expected: Value = serde_json::from_str(&repaired).unwrap();
            let raw = format!("Result: {body} Done.");
            let outcome = fixer.fix(&raw);
            assert_eq!(outcome.value(), Some(&expected), "{body}");
            assert!(
                full_audit(&outcome, &raw, &body, &repaired),
                "{body}: {outcome:?}"
            );
            count += 1;
        }
    }
    assert_eq!(count, 36);
}
