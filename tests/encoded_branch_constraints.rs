use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn encoded_definition_pointer_retains_modern_branch_assertions() {
    for draft in [
        "https://json-schema.org/draft/2019-09/schema",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        for keyword in ["anyOf", "oneOf"] {
            for (definitions, reference) in [
                ("$defs", "#/%24defs/Count"),
                ("$defs", "#/%24defs%2FCount"),
                ("definitions", "#/%64efinitions/Count"),
                ("definitions", "#/definitions%2FCount"),
            ] {
                let schema = json!({
                    "$schema": draft,
                    (definitions): {"Count": {"type": "integer"}},
                    (keyword): [
                        {"$ref": reference, "minimum": 10},
                        {"type": "array", "items": {"type": "integer"}}
                    ]
                });
                let fixer = Fixer::new(&schema).unwrap();
                let result = fixer.fix(r#""3""#);
                assert!(
                    matches!(result, Outcome::Fixed { .. }),
                    "{draft} {keyword} {reference}: {result:?}"
                );
                assert_eq!(result.value(), Some(&json!([3])));
                let fixes = result.fixes();
                assert_eq!(
                    fixes.iter().map(|fix| fix.kind).collect::<Vec<_>>(),
                    [FixKind::WrapInArray, FixKind::StringToNumber]
                );
                assert_eq!(fixes[0].before, Some(json!("3")));
                assert_eq!(fixes[0].after, Some(json!(["3"])));
                assert_eq!(fixes[1].path.as_str(), "/0");
                assert_eq!(fixes[1].after, Some(json!(3)));
                assert_eq!(fixer.fix(r#""11""#).value(), Some(&json!(11)));
                assert!(matches!(fixer.fix("[3]"), Outcome::Valid { .. }));
            }
        }
    }
}

#[test]
fn encoded_legacy_definition_pointer_ignores_sibling_assertions() {
    for keyword in ["anyOf", "oneOf"] {
        let schema = json!({
            "$schema":"http://json-schema.org/draft-07/schema#",
            "definitions":{"Count":{"type":"integer"}},
            (keyword):[
                {"$ref":"#/%64efinitions/Count","minimum":10},
                {"type":"array","items":{"type":"integer"}}
            ]
        });
        let result = Fixer::new(&schema).unwrap().fix(r#""3""#);
        assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
        assert_eq!(result.value(), Some(&json!(3)));
        assert_eq!(result.fixes().len(), 1);
        assert_eq!(result.fixes()[0].kind, FixKind::StringToNumber);
    }
}
