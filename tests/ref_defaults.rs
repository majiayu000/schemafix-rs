use schemafix::{FixKind, FixOptions, Fixer, Outcome};
use serde_json::{Value, json};

fn schema(draft: &str, local: Value, target: Value) -> Value {
    json!({
        "$schema": draft,
        "definitions": {"Count": target},
        "type": "object",
        "properties": {"limit": local},
        "required": ["limit"]
    })
}

#[test]
fn modern_ref_sibling_can_supply_unambiguous_required_default() {
    for draft in [
        "https://json-schema.org/draft/2019-09/schema",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        let schema = schema(
            draft,
            json!({"$ref":"#/definitions/Count","default":10}),
            json!({"type":"integer"}),
        );
        let fixer = Fixer::new(&schema).unwrap();
        let outcome = fixer.fix("{}");
        assert!(
            matches!(outcome, Outcome::Fixed { .. }),
            "{draft}: {outcome:?}"
        );
        assert_eq!(outcome.value(), Some(&json!({"limit":10})));
        let [fix] = outcome.fixes() else {
            panic!("expected one fix")
        };
        assert_eq!(fix.path.as_str(), "/limit");
        assert_eq!(fix.kind, FixKind::FillDefault);
        assert_eq!(fix.before, None);
        assert_eq!(fix.after, Some(json!(10)));
        assert!(matches!(fixer.fix(r#"{"limit":5}"#), Outcome::Valid { .. }));
        let disabled = Fixer::with_options(
            &schema,
            FixOptions {
                fill_defaults: false,
                ..FixOptions::default()
            },
        )
        .unwrap()
        .fix("{}");
        assert!(matches!(disabled, Outcome::Invalid { .. }));
        assert!(disabled.fixes().is_empty());
    }
}

#[test]
fn modern_ref_conflicting_defaults_are_not_guessed() {
    let schema = schema(
        "https://json-schema.org/draft/2020-12/schema",
        json!({"$ref":"#/definitions/Count","default":10}),
        json!({"type":"integer","default":20}),
    );
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert!(matches!(outcome, Outcome::Invalid { .. }), "{outcome:?}");
    assert_eq!(outcome.value(), Some(&json!({})));
    assert!(outcome.fixes().is_empty());
}

#[test]
fn legacy_ref_sibling_default_is_ignored() {
    let schema = schema(
        "http://json-schema.org/draft-07/schema#",
        json!({"$ref":"#/definitions/Count","default":10}),
        json!({"type":"integer","default":20}),
    );
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert_eq!(outcome.value(), Some(&json!({"limit":20})));
    assert!(matches!(outcome, Outcome::Fixed { .. }));
}

#[test]
fn same_ref_defaults_are_not_ambiguous() {
    let schema = schema(
        "https://json-schema.org/draft/2020-12/schema",
        json!({"$ref":"#/definitions/Count","default":20}),
        json!({"type":"integer","default":20}),
    );
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert_eq!(outcome.value(), Some(&json!({"limit":20})));
    assert!(matches!(outcome, Outcome::Fixed { .. }));
    assert_eq!(outcome.fixes().len(), 1);
}

#[test]
fn defaults_on_intermediate_references_use_their_resource() {
    let schema = json!({
        "$defs": {
            "Count": {"type":"integer","default":99},
            "Row": {
                "$id":"https://example.test/row",
                "$defs":{
                    "Alias":{"$ref":"#/$defs/Count","default":8},
                    "Count":{"type":"integer"}
                },
                "properties":{"limit":{"$ref":"#/$defs/Alias"}},
                "required":["limit"]
            }
        },
        "$ref":"#/$defs/Row"
    });
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert!(matches!(outcome, Outcome::Fixed { .. }), "{outcome:?}");
    assert_eq!(outcome.value(), Some(&json!({"limit":8})));
    assert_eq!(outcome.fixes().len(), 1);
}

#[test]
fn invalid_default_does_not_make_an_invalid_document_valid() {
    let schema = schema(
        "https://json-schema.org/draft/2020-12/schema",
        json!({"$ref":"#/definitions/Count","default":"ten"}),
        json!({"type":"integer"}),
    );
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert!(matches!(outcome, Outcome::Invalid { .. }));
}

#[test]
fn ignored_legacy_sibling_is_not_the_only_source_of_a_default() {
    let schema = schema(
        "http://json-schema.org/draft-07/schema#",
        json!({"$ref":"#/definitions/Count","default":10}),
        json!({"type":"integer"}),
    );
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert!(matches!(outcome, Outcome::Invalid { .. }));
    assert_eq!(outcome.value(), Some(&json!({})));
    assert!(outcome.fixes().is_empty());
}
