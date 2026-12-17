mod common;

use common::{expect_fixed, expect_invalid_untouched, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn repairs_additional_values_without_using_the_fallback_on_known_keys() {
    let schema = json!({
        "type": "object",
        "properties": {"known":{"type":"string"}},
        "additionalProperties":{"type":"integer"}
    });
    let outcome = run(&schema, r#"{"known":"9", "x/y":"12"}"#);
    assert_eq!(
        outcome
            .fixes()
            .iter()
            .map(|fix| fix.path.as_str())
            .collect::<Vec<_>>(),
        ["/x~1y"]
    );
    let (value, kinds) = expect_fixed(outcome);
    assert_eq!(value, json!({"known":"9", "x/y":12}));
    assert_eq!(kinds, [FixKind::StringToNumber]);
}

#[test]
fn leaves_pattern_based_applicability_to_validation() {
    let schema = json!({
        "type": "object",
        "patternProperties":{"^raw":{"type":"string"}},
        "additionalProperties":{"type":"integer"}
    });
    assert_eq!(
        expect_invalid_untouched(run(&schema, r#"{"raw":"9", "extra":"12"}"#)),
        json!({"raw":"9", "extra":"12"})
    );
}

#[test]
fn repairs_additional_values_when_pattern_map_is_empty() {
    let schema = json!({
        "properties": {"known": {"type": "string"}},
        "patternProperties": {},
        "additionalProperties": {"type": "integer"}
    });
    let (value, kinds) = expect_fixed(run(&schema, r#"{"known":"9","extra":"12"}"#));
    assert_eq!(value, json!({"known":"9","extra":12}));
    assert_eq!(kinds, [FixKind::StringToNumber]);
}
