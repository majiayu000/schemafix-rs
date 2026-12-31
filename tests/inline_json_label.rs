use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn labeled_inline_result_precedes_later_examples() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        (r#"{"n":1}"#, json!({"n":1})),
        (r#"["literal ``` marker"]"#, json!(["literal ``` marker"])),
        (r#""literal ``` marker""#, json!("literal ``` marker")),
        ("false", json!(false)),
        ("null", json!(null)),
        ("-42", json!(-42)),
    ] {
        for tail in ["\r\nExample: [9]", "\n[9]", "\r[9]", "", " Done."] {
            let raw = format!("Result: ```json {body}```{tail}");
            let out = fixer.fix(&raw);
            assert_eq!(out.value(), Some(&expected), "{raw:?}: {out:?}");
            assert_eq!(out.fixes().len(), 1);
            let extraction = &out.fixes()[0];
            assert_eq!(extraction.kind, FixKind::ExtractJson);
            assert_eq!(extraction.before, Some(json!(raw)));
            assert_eq!(extraction.after, Some(json!(body)));
        }
    }
}

#[test]
fn labeled_inline_result_without_following_lines_keeps_the_entire_string() {
    let fixer = Fixer::new(&json!({"type":"string"})).unwrap();
    let raw = "Answer: ````json\t\"literal ```` marker\"````";
    let out = fixer.fix(raw);
    assert_eq!(out.value(), Some(&json!("literal ```` marker")), "{out:?}");
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].after, Some(json!("\"literal ```` marker\"")));
}

#[test]
fn repair_and_coercion_follow_labeled_inline_extraction() {
    let schema = json!({"type":"object", "properties":{"n":{"type":"integer"}}, "required":["n"]});
    let raw = "Output: ```json  {n: \"4\",}```\n{\"n\":9}";
    let out = Fixer::new(&schema).unwrap().fix(raw);
    assert!(matches!(out, Outcome::Fixed { .. }), "{out:?}");
    assert_eq!(out.value(), Some(&json!({"n":4})));
    assert_eq!(out.fixes()[0].after, Some(json!("{n: \"4\",}")));
    assert_eq!(
        out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        [
            FixKind::ExtractJson,
            FixKind::SyntaxRepair,
            FixKind::StringToNumber
        ]
    );
    assert_eq!(out.fixes()[2].path.as_str(), "/n");
}

#[test]
fn info_strings_without_a_complete_labeled_inline_value_stay_multiline() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for info in [
        "json",
        "json [1]",
        "json [1] example ```",
        "json5 [1]```",
        "json[1]```",
        "json 1 2```",
    ] {
        let raw = format!("```{info}\n[9]\n```");
        let out = fixer.fix(&raw);
        assert_eq!(out.value(), Some(&json!([9])), "{raw:?}: {out:?}");
        assert_eq!(out.fixes()[0].after, Some(json!("[9]")));
    }
}
