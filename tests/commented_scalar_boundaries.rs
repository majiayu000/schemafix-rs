use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Value, json};

fn check(fixer: &Fixer, body: &str, expected: Value) {
    let repaired = jsonrepair_rs::jsonrepair(body).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&repaired).unwrap(),
        expected,
        "{body:?}"
    );
    let raw = format!("Result: {body} Done.");
    let Outcome::Fixed { value, fixes } = fixer.fix(&raw) else {
        panic!("expected a repaired document: {body:?}");
    };
    assert_eq!(value, expected, "{body:?}");
    assert!(
        matches!(
            fixes.as_slice(), [extract, repair] if extract.kind == FixKind::ExtractJson
                && extract.path.as_str().is_empty()
                && extract.before == Some(json!(raw))
                && extract.after == Some(json!(body))
                && repair.kind == FixKind::SyntaxRepair
                && repair.path.as_str().is_empty()
                && repair.before == Some(json!(body))
                && repair.after == Some(json!(repaired))
        ),
        "{body:?}: {fixes:?}"
    );
}

#[test]
fn comments_before_and_after_a_scalar_do_not_hide_later_values() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for prefix in [
        "/* units */",
        "/* a *//* b */ ",
        "// note\n",
        "# note\r\n",
        "// note  \r\n  ",
    ] {
        check(&fixer, &format!("[{prefix}12/* ] */,7]"), json!([12, 7]));
        check(
            &fixer,
            &format!("[0,{prefix}-1.5e2// ]\r\n,7]"),
            serde_json::from_str("[0,-1.5e2,7]").unwrap(),
        );
        check(
            &fixer,
            &format!(r#"{{"a": {prefix}true/* }} */,"b":2}}"#),
            json!({"a":true,"b":2}),
        );
        check(
            &fixer,
            &format!("[{{\"a\":{prefix}null# }}\n,\"b\":2}},3]"),
            json!([{"a":null,"b":2},3]),
        );
    }
}

#[test]
fn comments_do_not_turn_unquoted_data_into_scalar_boundaries() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for token in [
        "42#token",
        "abc42#def",
        "https://example.test/42#section",
        "trueish#tag",
    ] {
        check(
            &fixer,
            &format!("[/* label */{token},7]"),
            json!([token, 7]),
        );
    }
}
