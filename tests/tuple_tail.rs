use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn tail_item_schema_never_reinterprets_a_valid_tuple_prefix() {
    // Exercise the default draft and an explicit 2020-12 declaration.
    for draft in [None, Some("https://json-schema.org/draft/2020-12/schema")] {
        let mut schema = json!({
            "prefixItems":[{"type":"string"}, {"type":"boolean"}],
            "items":{"type":"integer"}
        });
        if let Some(draft) = draft {
            schema["$schema"] = json!(draft);
        }
        let fixer = Fixer::new(&schema).unwrap();
        let result = fixer.fix(r#"["17",false,"9"]"#);
        let Outcome::Fixed { value, fixes } = result else {
            panic!("tuple repair failed: {result:?}");
        };
        assert_eq!(value, json!(["17", false, 9]));
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].path.as_str(), "/2");
        assert_eq!(fixes[0].kind, FixKind::StringToNumber);
        assert_eq!(
            fixer.fix(r#"["17"]"#),
            Outcome::Valid {
                value: json!(["17"])
            }
        );
    }
}

#[test]
fn older_drafts_ignore_unknown_prefix_items() {
    let schema = json!({
      "$schema":"http://json-schema.org/draft-07/schema#",
      "prefixItems":[{"type":"string"}],
      "items":{"type":"integer"}
    });
    let result = Fixer::new(&schema).unwrap().fix(r#"["7","9"]"#);
    let Outcome::Fixed { value, fixes } = result else {
        panic!("expected homogeneous repair, got {result:?}");
    };
    assert_eq!(value, json!([7, 9]));
    assert_eq!(
        fixes
            .iter()
            .map(|fix| fix.path.as_str())
            .collect::<Vec<_>>(),
        ["/0", "/1"]
    );
}
