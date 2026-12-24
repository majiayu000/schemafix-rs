use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn embedded_bindings_keep_resource_and_root_fallback_semantics() {
    for (draft, identifier, definitions) in [
        (
            "http://json-schema.org/draft-04/schema#",
            "id",
            "definitions",
        ),
        (
            "http://json-schema.org/draft-06/schema#",
            "$id",
            "definitions",
        ),
        (
            "http://json-schema.org/draft-07/schema#",
            "$id",
            "definitions",
        ),
        (
            "https://json-schema.org/draft/2019-09/schema",
            "$id",
            "$defs",
        ),
        (
            "https://json-schema.org/draft/2020-12/schema",
            "$id",
            "$defs",
        ),
    ] {
        let root_reference = format!("#/{definitions}/Code");
        let local_only_reference = format!("#/{definitions}/LocalOnly");
        for row_id in ["row", "https://example.test/row"] {
            let schema = json!({
                "$schema":draft,
                (identifier):"https://example.test/root",
                (definitions):{"Code":{"type":"integer"}},
                "components":{"value":{"oneOf":[{"type":"integer"},{"type":"null"}]}},
                // Literal data must not become a resource merely because it
                // has a schema-looking identifier and alternative.
                "default":{(identifier):"https://example.test/literal","anyOf":[{"type":"string"},{"type":"null"}]},
                "properties":{
                    "root":{"anyOf":[{"$ref":root_reference},{"type":"null"}]},
                    "row":{
                        (identifier):row_id,
                        (definitions):{"Code":{"type":"boolean"},"LocalOnly":{"type":"boolean"}},
                        "properties":{
                            "flag":{"oneOf":[{"$ref":root_reference},{"type":"null"}]},
                            "local":{"anyOf":[{"$ref":local_only_reference},{"type":"null"}]},
                            "child":{
                                (identifier):"child",
                                (definitions):{"Code":{"type":"string"}},
                                "properties":{"code":{"anyOf":[{"$ref":root_reference},{"type":"null"}]}}
                            }
                        }
                    },
                    "alias":{"$ref":"#/properties/row/properties/flag"},
                    "extension":{"$ref":"#/components/value"}
                }
            });
            let fixer = Fixer::new(&schema).unwrap();
            let raw = json!({"root":"5","row":{"flag":"true","local":"false","child":{"code":7}},"alias":"true","extension":"8"});
            let expected = json!({"root":5,"row":{"flag":true,"local":false,"child":{"code":"7"}},"alias":true,"extension":8});
            let outcome = fixer.fix(&raw.to_string());
            println!("PARITY {draft} {row_id} {outcome:?}");
            assert!(
                matches!(outcome, Outcome::Fixed { .. }),
                "{draft} {row_id}: {outcome:?}"
            );
            assert_eq!(outcome.value(), Some(&expected));
            assert_eq!(
                outcome
                    .fixes()
                    .iter()
                    .map(|f| (f.path.as_str(), f.kind))
                    .collect::<Vec<_>>(),
                [
                    ("/alias", FixKind::StringToBoolean),
                    ("/extension", FixKind::StringToNumber),
                    ("/root", FixKind::StringToNumber),
                    ("/row/child/code", FixKind::NumberToString),
                    ("/row/flag", FixKind::StringToBoolean),
                    ("/row/local", FixKind::StringToBoolean)
                ]
            );
            assert!(matches!(
                fixer.fix(&expected.to_string()),
                Outcome::Valid { .. }
            ));
            let invalid = fixer.fix(r#"{"root":[],"row":{"flag":"unknown","local":"maybe"}}"#);
            println!("PARITY {draft} {row_id} invalid {invalid:?}");
            assert!(matches!(invalid, Outcome::Invalid { .. }));
            assert!(invalid.fixes().is_empty());
        }
    }
}

#[test]
fn invalid_resource_references_still_fail_schema_compile() {
    for (draft, identifier, definitions) in [
        (
            "http://json-schema.org/draft-04/schema#",
            "id",
            "definitions",
        ),
        (
            "http://json-schema.org/draft-06/schema#",
            "$id",
            "definitions",
        ),
        (
            "http://json-schema.org/draft-07/schema#",
            "$id",
            "definitions",
        ),
        (
            "https://json-schema.org/draft/2019-09/schema",
            "$id",
            "$defs",
        ),
        (
            "https://json-schema.org/draft/2020-12/schema",
            "$id",
            "$defs",
        ),
    ] {
        let reference = format!("#/{definitions}/Missing");
        let missing = json!({
            "$schema":draft,
            (definitions):{"Missing":{"type":"integer"}},
            "properties":{
                "row":{(identifier):"https://example.test/row",
                    "anyOf":[{"$ref":reference},{"type":"null"}]}
            }
        });
        let malformed = json!({
            "$schema":draft,
            "properties":{"row":{(identifier):"https://[invalid","oneOf":[{"type":"integer"},{"type":"null"}]}}
        });
        for schema in [missing, malformed] {
            match Fixer::new(&schema) {
                Err(error) => println!("PARITY {draft} schema error {error:?}"),
                Ok(_) => panic!("{draft} invalid resource unexpectedly compiled: {schema}"),
            }
        }
    }
}
