use schemafix::{FixKind, FixOptions, Fixer, Outcome};
use serde_json::json;

#[test]
fn explicit_integer_slots_are_distinct_from_tail_and_unions() {
    let schema = json!({"items":{"properties":{"p~/":{
        "prefixItems":[{"type":"integer","title":"X"}, {"type":["string","integer"]}],
        "items":{"type":"boolean"}
    }}}});
    let options = FixOptions {
        fill_defaults: true,
        drop_additional_properties: false,
        max_input_bytes: None,
    };
    let fixer = Fixer::with_options(&schema, options).unwrap();
    let raw = r#"[{"p~/":["-7","2","true"]}]"#;
    assert!(matches!(fixer.fix(raw), Outcome::Invalid { .. }));
    let outcome = fixer.with_prefix_integers().fix(raw);
    let Outcome::Fixed { value, fixes } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(value, json!([{"p~/":[-7,"2",true]}]));
    assert_eq!(fixes.len(), 2);
    assert_eq!(fixes[0].path.as_str(), "/0/p~0~1/2");
    assert_eq!(fixes[1].path.as_str(), "/0/p~0~1/0");
    assert_eq!(fixes[1].kind, FixKind::StringToNumber);
    assert_eq!(fixes[1].before, Some(json!("-7")));
    assert_eq!(fixes[1].after, Some(json!(-7)));
}

#[test]
fn failed_tuple_attempt_preserves_ordinary_fixes_and_diagnostics() {
    let schema = json!({"properties":{"a/b~":{
        "prefixItems":[{"type":"integer"},{"type":"integer"}],
        "items":{"type":"boolean"}, "minItems":2,"uniqueItems":true
    }}});
    let plain = Fixer::new(&schema).unwrap();
    let enabled = Fixer::new(&schema).unwrap().with_prefix_integers();
    for raw in [
        r#"{"a/b~":["1"]}"#,
        r#"{"a/b~":["7",7,"true"]}"#,
        r#"{"a/b~":["1","2.00000000000000001","false"]"#,
        r#"{"a/b~":["1","18446744073709551616"]}"#,
        r#"{"a/b~":["1","03"]}"#,
    ] {
        let baseline = plain.fix(raw);
        assert!(matches!(baseline, Outcome::Invalid { .. }));
        assert_eq!(enabled.fix(raw), baseline, "{raw}");
    }
}

#[test]
fn no_new_corrections_for_other_drafts_constrained_or_ambiguous_slots() {
    for schema in [
        json!({"$schema":"http://json-schema.org/draft-07/schema#","prefixItems":[{"type":"integer"}],"minItems":2}),
        json!({"prefixItems":[{"type":"integer","minimum":0}]}),
        json!({"prefixItems":[{"type":"integer","enum":[7]}]}),
        json!({"prefixItems":[{"type":["integer","null"]}]}),
        json!({"prefixItems":[{"type":"number"}]}),
        json!({"prefixItems":[{"anyOf":[{"type":"integer"}]}]}),
        json!({"oneOf":[{"prefixItems":[{"type":"integer"}]}]}),
        json!({"prefixItems":[{"type":"integer"}],"items":false,"minItems":2}),
    ] {
        let fixer = Fixer::new(&schema).unwrap();
        let baseline = fixer.fix(r#"["7"]"#);
        assert_eq!(fixer.with_prefix_integers().fix(r#"["7"]"#), baseline);
    }
}

#[test]
fn exact_integer_spelling_uses_existing_scalar_policy() {
    let fixer = Fixer::new(&json!({"prefixItems":[{"type":"integer"}]}))
        .unwrap()
        .with_prefix_integers();
    for (raw, expected) in [
        (r#"["3e2"]"#, json!([300])),
        (r#"["-7.0"]"#, json!([-7])),
        (r#"["18446744073709551615"]"#, json!([u64::MAX])),
    ] {
        let result = fixer.fix(raw);
        assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
        assert_eq!(result.value(), Some(&expected));
    }
}
