use schemafix::{Fixer, Outcome};
use serde_json::json;

#[test]
fn modern_branch_reference_checks_its_sibling_constraints_before_accepting() {
    for draft in [
        "https://json-schema.org/draft/2019-09/schema",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        for keyword in ["anyOf", "oneOf"] {
            let schema = json!({
                "$schema":draft,
                "$defs":{"Count":{"type":"integer"}},
                (keyword):[
                    {"$ref":"#/$defs/Count","minimum":10},
                    {"type":"array","items":{"type":"integer"}}
                ]
            });
            let fixer = Fixer::new(&schema).unwrap();
            let result = fixer.fix(r#""3""#);
            assert!(
                matches!(result, Outcome::Fixed { .. }),
                "{draft} {keyword}: {result:?}"
            );
            assert_eq!(result.value(), Some(&json!([3])));
            assert_eq!(fixer.fix(r#""11""#).value(), Some(&json!(11)));
        }
    }
}

#[test]
fn legacy_branch_reference_ignores_its_sibling_constraints() {
    let schema = json!({
        "$schema":"http://json-schema.org/draft-07/schema#",
        "definitions":{"Count":{"type":"integer"}},
        "anyOf":[{"$ref":"#/definitions/Count","minimum":10},
                 {"type":"array","items":{"type":"integer"}}]
    });
    let result = Fixer::new(&schema).unwrap().fix(r#""3""#);
    assert!(matches!(result, Outcome::Fixed { .. }));
    assert_eq!(result.value(), Some(&json!(3)));
}
