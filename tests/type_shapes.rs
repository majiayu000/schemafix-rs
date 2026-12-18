use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn single_type_and_equivalent_type_list_produce_the_same_fixes() {
    for (name, input, expected, kind) in [
        ("integer", json!("4"), json!(4), FixKind::StringToNumber),
        (
            "number",
            json!("1.25"),
            json!(1.25),
            FixKind::StringToNumber,
        ),
        (
            "boolean",
            json!("TRUE"),
            json!(true),
            FixKind::StringToBoolean,
        ),
        ("string", json!(17), json!("17"), FixKind::NumberToString),
        ("null", json!("null"), json!(null), FixKind::StringToNull),
        (
            "object",
            json!("{\"id\":1}"),
            json!({"id":1}),
            FixKind::ParseStringifiedJson,
        ),
        ("array", json!(3), json!([3]), FixKind::WrapInArray),
    ] {
        let fix = |ty| {
            let schema = json!({"type":"array", "items":{"type":ty}});
            Fixer::new(&schema)
                .unwrap()
                .fix(&json!([input, expected]).to_string())
        };
        let out = fix(json!(name));
        assert_eq!(out, fix(json!([name])), "{name}");
        assert!(matches!(out, Outcome::Fixed { .. }), "{name}: {out:?}");
        assert_eq!(out.value(), Some(&json!([expected, expected])));
        assert_eq!(out.fixes().len(), 1);
        assert_eq!(out.fixes()[0].path.as_str(), "/0");
        assert_eq!(out.fixes()[0].kind, kind);
    }
}

#[test]
fn unions_and_untyped_siblings_do_not_reuse_a_previous_item_type() {
    let schema = json!({"items":{"properties":{
        "a":{"type":"integer"},
        "b":{"type":["integer","string"]},
        "c":{}
    }}});
    let out = Fixer::new(&schema)
        .unwrap()
        .fix(r#"[{"a":"4","b":"4","c":"4"}]"#);
    assert_eq!(out.value(), Some(&json!([{"a":4,"b":"4","c":"4"}])));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].path.as_str(), "/0/a");
}
