use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn named_root_owns_direct_branch_definition_pointers() {
    for (draft, defs) in [
        ("http://json-schema.org/draft-07/schema#", "definitions"),
        ("https://json-schema.org/draft/2019-09/schema", "$defs"),
        ("https://json-schema.org/draft/2020-12/schema", "$defs"),
    ] {
        for keyword in ["anyOf", "oneOf"] {
            let schema = json!({
                "$schema": draft,
                "$id": "https://example.test/catalog/root",
                (defs): {"Count": {"type": "integer"}},
                (keyword): [{
                    (defs): {"Count": {"type": "boolean"}},
                    "type": "object",
                    "properties": {"count": {"$ref": format!("#/{defs}/Count")}},
                    "required": ["count"]
                }, {"type": "null"}]
            });
            let fixer = Fixer::new(&schema).unwrap();
            let result = fixer.fix(r#"{"count":"3"}"#);
            assert!(
                matches!(result, Outcome::Fixed { .. }),
                "{draft} {keyword}: {result:?}"
            );
            assert_eq!(result.value(), Some(&json!({"count": 3})));
            assert_eq!(result.fixes().len(), 1);
            assert_eq!(result.fixes()[0].path.as_str(), "/count");
            assert_eq!(result.fixes()[0].kind, FixKind::StringToNumber);
            assert!(matches!(
                fixer.fix(r#"{"count":true}"#),
                Outcome::Invalid { .. }
            ));
        }
    }
}
