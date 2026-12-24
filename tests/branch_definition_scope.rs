use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn branch_local_definitions_do_not_shadow_resource_definitions() {
    for draft in [
        "https://json-schema.org/draft/2019-09/schema",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        for keyword in ["anyOf", "oneOf"] {
            let schema = json!({
                "$schema": draft,
                "$defs":{"Count":{"type":"integer"}},
                (keyword):[
                    {
                        "$defs":{"Count":{"type":"boolean"}},
                        "type":"object",
                        "properties":{"count":{"$ref":"#/$defs/Count"}},
                        "required":["count"]
                    },
                    {"type":"null"}
                ]
            });
            let fixer = Fixer::new(&schema).unwrap();
            let result = fixer.fix(r#"{"count":"3"}"#);
            assert!(
                matches!(result, Outcome::Fixed { .. }),
                "{draft} {keyword}: {result:?}"
            );
            assert_eq!(result.value(), Some(&json!({"count":3})));
            assert_eq!(result.fixes().len(), 1);
            assert_eq!(result.fixes()[0].kind, FixKind::StringToNumber);
            assert_eq!(result.fixes()[0].path.as_str(), "/count");
        }
    }
}

#[test]
fn branch_with_own_resource_keeps_its_definition_scope() {
    let schema = json!({
        "$defs":{"Count":{"type":"boolean"}},
        "anyOf":[
            {
                "$id":"https://example.test/row",
                "$defs":{"Count":{"type":"integer"}},
                "type":"object",
                "properties":{"count":{"$ref":"#/$defs/Count"}},
                "required":["count"]
            },
            {"type":"null"}
        ]
    });
    let result = Fixer::new(&schema).unwrap().fix(r#"{"count":"3"}"#);
    assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
    assert_eq!(result.value(), Some(&json!({"count":3})));
}

#[test]
fn legacy_branch_local_definitions_do_not_shadow_resource_definitions() {
    let schema = json!({
        "$schema":"http://json-schema.org/draft-07/schema#",
        "definitions":{"Count":{"type":"integer"}},
        "anyOf":[
            {
                "definitions":{"Count":{"type":"boolean"}},
                "type":"object",
                "properties":{"count":{"$ref":"#/definitions/Count"}},
                "required":["count"]
            },
            {"type":"null"}
        ]
    });
    let result = Fixer::new(&schema).unwrap().fix(r#"{"count":"3"}"#);
    assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
    assert_eq!(result.value(), Some(&json!({"count":3})));
}

#[test]
fn branch_scoped_validator_preserves_anchors_inside_nested_definitions() {
    let schema = json!({
        "$defs":{"Count":{"type":"integer"}},
        "anyOf":[
            {
                "$defs":{"Count":{"$anchor":"Flag","type":"boolean"}},
                "type":"object",
                "properties":{
                    "count":{"$ref":"#/$defs/Count"},
                    "flag":{"$ref":"#Flag"}
                },
                "required":["count","flag"]
            },
            {"type":"null"}
        ]
    });
    let result = Fixer::new(&schema)
        .unwrap()
        .fix(r#"{"count":"3","flag":"TRUE"}"#);
    assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
    assert_eq!(result.value(), Some(&json!({"count":3,"flag":true})));
    assert_eq!(result.fixes().len(), 2);
}

#[test]
fn branch_only_definitions_still_supply_named_anchors() {
    let schema = json!({
        "anyOf":[
            {
                "$defs":{"Flag":{"$anchor":"Flag","type":"boolean"}},
                "type":"object",
                "properties":{"flag":{"$ref":"#Flag"}},
                "required":["flag"]
            },
            {"type":"null"}
        ]
    });
    let result = Fixer::new(&schema).unwrap().fix(r#"{"flag":"TRUE"}"#);
    assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
    assert_eq!(result.value(), Some(&json!({"flag":true})));
}
