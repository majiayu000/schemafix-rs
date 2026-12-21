use schemafix::{Fixer, Outcome};
use serde_json::json;

#[test]
fn encoded_local_pointer_resolves_the_same_property_schema() {
    let schema = json!({
        "$defs": {"café budget": {"type":"integer"}},
        "properties":{"n":{"$ref":"#/$defs/caf%C3%A9%20budget"}},
    });
    let outcome = Fixer::new(&schema).unwrap().fix(r#"{"n":"7"}"#);
    assert!(matches!(outcome, Outcome::Fixed { .. }), "{outcome:?}");
    assert_eq!(outcome.value(), Some(&json!({"n":7})));
}

#[test]
fn encoded_pointer_entering_a_resource_keeps_the_inner_default() {
    let schema = json!({
        "$id": "https://example.test/form",
        "$defs": {
            "Flag": {"type":"boolean", "default":false},
            "Row/1": {
                "$id":"row",
                "$defs":{"Flag":{"type":"boolean","default":true}},
                "properties":{"slot":{"$ref":"#/$defs/Flag"}}
            },
        },
        "properties":{"active":{"$ref":"#/$defs/Row%7E11/properties/slot"}},
        "required":["active"],
    });
    let outcome = Fixer::new(&schema).unwrap().fix("{}");
    assert!(matches!(outcome, Outcome::Fixed { .. }), "{outcome:?}");
    assert_eq!(outcome.value(), Some(&json!({"active":true})));
}
