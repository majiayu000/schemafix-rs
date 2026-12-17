use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Value, json};

fn fixed(schema: &Value, raw: &str, expected: Value, changes: &[(&str, FixKind)]) {
    let fixer = Fixer::new(schema).unwrap();
    let result = fixer.fix(raw);
    let Outcome::Fixed { value, fixes } = &result else {
        panic!("expected a repaired document, got {result:?}");
    };
    assert_eq!(*value, expected);
    let actual: Vec<_> = fixes.iter().map(|f| (f.path.as_str(), f.kind)).collect();
    assert_eq!(actual, changes);
    assert_eq!(
        fixer.fix(&expected.to_string()),
        Outcome::Valid { value: expected }
    );
}

#[test]
fn fixing_a_sibling_must_not_reinterpret_a_local_postcode() {
    let schema = json!({
        "$defs": {"Code": {"type": "integer"}},
        "properties": {
            "address": {
                "$id": "https://example.test/address",
                "$defs": {"Code": {"type": ["string", "integer"]}},
                "properties": {"postcode": {"$ref": "#/$defs/Code"}}
            },
            "days": {"$ref": "#/$defs/Code"}
        }
    });
    fixed(
        &schema,
        r#"{"address":{"postcode":"10001"},"days":"5"}"#,
        json!({"address":{"postcode":"10001"},"days":5}),
        &[("/days", FixKind::StringToNumber)],
    );
}

#[test]
fn defaults_and_chained_references_use_the_nearest_resource() {
    let schema = json!({
        "$id": "https://example.test/form",
        "$defs": {"Flag": {"type": "integer", "default": 1}},
        "properties": {
            "prefs": {
                "$id": "preferences",
                "$defs": {"Alias": {"$ref": "#/$defs/Flag"}, "Flag": {"type": "boolean", "default": false}},
                "properties": {
                    "enabled": {"$ref": "#/$defs/Alias"},
                    "shared": {"$ref": "#/$defs/Flag"}
                },
                "required": ["enabled", "shared"]
            }
        }
    });
    fixed(
        &schema,
        r#"{"prefs":{"enabled":"TRUE"}}"#,
        json!({"prefs":{"enabled":true,"shared":false}}),
        &[
            ("/prefs/enabled", FixKind::StringToBoolean),
            ("/prefs/shared", FixKind::FillDefault),
        ],
    );
}

#[test]
fn branches_and_recursive_items_keep_their_own_scope() {
    let schema = json!({
        "$defs": {
            "Flag": {"type": "integer"},
            "Row": {
                "$id": "https://example.test/row",
                "$defs": {"Flag": {"type": "boolean"}},
                "properties": {
                    "active": {"oneOf": [{"$ref": "#/$defs/Flag"}, {"type": "null"}]},
                    "children": {"type": "array", "items": {"$ref": "#"}}
                }
            }
        },
        "properties": {"first": {"$ref": "#/$defs/Row"}}
    });
    fixed(
        &schema,
        r#"{"first":{"active":"true","children":[{"active":"false"}]}}"#,
        json!({"first":{"active":true,"children":[{"active":false}]}}),
        &[
            ("/first/active", FixKind::StringToBoolean),
            ("/first/children/0/active", FixKind::StringToBoolean),
        ],
    );
}

#[test]
fn respects_dialect_specific_ids_and_plain_name_anchors() {
    for (draft, id, name, expected) in [
        ("04", "id", "https://example.test/address", json!(true)),
        ("06", "$id", "https://example.test/address", json!(true)),
        ("07", "$id", "https://example.test/address", json!(true)),
        ("04", "$id", "https://example.test/address", json!(1)),
        ("07", "id", "https://example.test/address", json!(1)),
        ("07", "$id", "#address", json!(1)),
    ] {
        let schema = json!({
            "$schema": format!("http://json-schema.org/draft-{draft}/schema#"),
            "definitions": {"Field": {"type": "integer"}},
            "properties": {"address": {
                (id): name,
                "definitions": {"Field": {"type": "boolean"}},
                "properties": {"field": {"$ref": "#/definitions/Field"}}
            }}
        });
        let (raw, kind) = if expected.is_boolean() {
            (r#"{"address":{"field":"true"}}"#, FixKind::StringToBoolean)
        } else {
            (r#"{"address":{"field":"1"}}"#, FixKind::StringToNumber)
        };
        fixed(
            &schema,
            raw,
            json!({"address":{"field":expected}}),
            &[("/address/field", kind)],
        );
    }
}

#[test]
fn a_pointer_into_a_resource_keeps_the_inner_reference_base() {
    for dialect in ["2019-09", "2020-12"] {
        let schema = json!({
            "$schema": format!("https://json-schema.org/draft/{dialect}/schema"),
            "$defs": {
                "Code": {"type": "integer", "default": 1},
                "Row": {
                    "$id": "https://example.test/row",
                    "$defs": {"Code": {"type": "boolean", "default": false}},
                    "properties": {"active": {"$ref": "#/$defs/Code"}}
                }
            },
            "properties": {
                "first": {"$ref": "#/$defs/Row/properties/active"},
                "second": {"$ref": "#/$defs/Row/properties/active"}
            },
            "required": ["first", "second"]
        });
        fixed(
            &schema,
            r#"{"first":"true"}"#,
            json!({"first":true,"second":false}),
            &[
                ("/first", FixKind::StringToBoolean),
                ("/second", FixKind::FillDefault),
            ],
        );
    }
}

#[test]
fn a_missing_local_definition_does_not_fall_back_to_the_outer_one() {
    let schema = json!({
        "$defs": {"Code": {"type": "integer"}},
        "properties": {"row": {
            "$id": "https://example.test/row",
            "properties": {"active": {"$ref": "#/$defs/Code"}}
        }}
    });
    assert!(Fixer::new(&schema).is_err());
}

#[test]
fn a_branch_borrows_definitions_from_its_own_resource() {
    for keyword in ["anyOf", "oneOf"] {
        let schema = json!({
            "$defs": {
                "Option": {"type": "integer"},
                "Row": {
                    "$id": "https://example.test/row",
                    "$defs": {"Option": {"type": "boolean"}},
                    "properties": {"part": {
                        "type": "object",
                        "properties": {"enabled": {"$ref": "#/$defs/Option"}}
                    }}
                }
            },
            (keyword): [{"$ref": "#/$defs/Row/properties/part"}, {"type":"null"}]
        });
        fixed(
            &schema,
            r#"{"enabled":"true"}"#,
            json!({"enabled":true}),
            &[("/enabled", FixKind::StringToBoolean)],
        );
    }
}

#[test]
fn a_resource_without_a_dialect_inherits_the_outer_draft() {
    let schema = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "definitions": {"Setting": {"type": "integer", "default": 4}},
        "properties": {"row": {
            "$id": "https://example.test/row",
            "definitions": {"Setting": {"type": "boolean", "default": true}},
            "properties": {"part": {"$ref": "#/definitions/Setting", "$id": "ignored"}},
            "required": ["part"]
        }}
    });
    fixed(
        &schema,
        r#"{"row":{}}"#,
        json!({"row":{"part":true}}),
        &[("/row/part", FixKind::FillDefault)],
    );
}

#[test]
fn local_alternatives_keep_draft_four_number_bounds() {
    let schema = json!({
        "$schema": "http://json-schema.org/draft-04/schema#",
        "properties": {"inner": {
            "id": "https://example.test/part",
            "oneOf": [{"type":"integer", "minimum":0, "exclusiveMinimum":true},{"type":"null"}]
        }}
    });
    fixed(
        &schema,
        r#"{"inner":"1"}"#,
        json!({"inner":1}),
        &[("/inner", FixKind::StringToNumber)],
    );
}
