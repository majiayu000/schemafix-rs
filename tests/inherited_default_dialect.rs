use schemafix::{FixKind, FixOptions, Fixer, Outcome};
use serde_json::{Value, json};

const OLD: &str = "http://json-schema.org/draft-07/schema#";
const NEW: &str = "https://json-schema.org/draft/2020-12/schema";

fn schema(root: &str, outer: &str, explicit_inner: bool, terminal: Option<&str>) -> Value {
    let mut target = json!({"type": "string"});
    if let Some(default) = terminal {
        target["default"] = json!(default);
    }
    let mut inner = json!({
        "$id": "urn:schemafix:inner",
        "properties": {
            "Target": target,
            "mode": {"$ref":"#/properties/Target", "default":"sibling"}
        }
    });
    if explicit_inner {
        inner["$schema"] = json!(outer);
    }
    json!({
        "$schema": root,
        "$id":"urn:schemafix:root",
        "required":["mode"],
        "properties":{
            "mode":{"$ref":"#/properties/Outer/properties/in~1ner~0/properties/mode"},
            "Outer":{"$schema":outer,"$id":"urn:schemafix:outer","properties":{"in/ner~":inner}}
        }
    })
}

#[test]
fn reference_defaults_use_the_dialect_inherited_along_the_pointer() {
    for (root, outer) in [(NEW, OLD), (OLD, NEW), (OLD, OLD), (NEW, NEW)] {
        for explicit_inner in [false, true] {
            for (terminal, expected) in [
                (None, (outer == NEW).then_some("sibling")),
                (Some("safe"), (outer == OLD).then_some("safe")),
                (Some("sibling"), Some("sibling")),
            ] {
                let schema = schema(root, outer, explicit_inner, terminal);
                let fixer = Fixer::new(&schema).unwrap();
                let outcome = fixer.fix("{}");
                if let Some(expected) = expected {
                    assert!(matches!(outcome, Outcome::Fixed { .. }));
                    assert_eq!(outcome.value(), Some(&json!({"mode":expected})));
                    let fixes = outcome.fixes();
                    assert_eq!(fixes.len(), 1);
                    assert_eq!(fixes[0].kind, FixKind::FillDefault);
                    assert_eq!(fixes[0].path.as_str(), "/mode");
                    assert_eq!(fixes[0].before, None);
                    assert_eq!(fixes[0].after, Some(json!(expected)));
                } else {
                    assert!(matches!(outcome, Outcome::Invalid { .. }));
                    assert_eq!(outcome.value(), Some(&json!({})));
                    assert!(outcome.fixes().is_empty());
                }
                assert!(matches!(
                    fixer.fix(r#"{"mode":"existing"}"#),
                    Outcome::Valid { .. }
                ));
                let opts = FixOptions {
                    fill_defaults: false,
                    ..Default::default()
                };
                let disabled = Fixer::with_options(&schema, opts).unwrap().fix("{}");
                assert!(matches!(disabled, Outcome::Invalid { .. }));
                assert!(disabled.fixes().is_empty());
            }
        }
    }
}
