use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn legacy_ref_sibling_does_not_undo_target_correction() {
    for draft in [
        "http://json-schema.org/draft-04/schema#",
        "http://json-schema.org/draft-06/schema#",
        "http://json-schema.org/draft-07/schema#",
    ] {
        let schema = json!({
            "$schema": draft,
            "definitions": {"count": {"type": "integer"}},
            "properties": {
                "count": {"$ref": "#/definitions/count", "type": "string"}
            }
        });
        let actual = Fixer::new(&schema).unwrap().fix(r#"{"count":"12"}"#);
        let Outcome::Fixed { value, fixes } = actual else {
            panic!("{draft}: expected ref-driven correction, got {actual:?}");
        };
        assert_eq!(value, json!({"count": 12}), "{draft}");
        assert_eq!(fixes.len(), 1, "{draft}");
        assert_eq!(fixes[0].path.as_str(), "/count");
        assert_eq!(fixes[0].kind, FixKind::StringToNumber);
    }
}

#[test]
fn modern_ref_siblings_still_supply_corrections() {
    for draft in [
        "https://json-schema.org/draft/2019-09/schema",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        let schema = json!({
            "$schema": draft,
            "$defs": {"counts": {"properties": {"count": {"type": "integer"}}}},
            "$ref": "#/$defs/counts",
            "properties": {"active": {"type": "boolean"}}
        });
        let actual = Fixer::new(&schema)
            .unwrap()
            .fix(r#"{"count":"12","active":"true"}"#);
        let Outcome::Fixed { value, fixes } = actual else {
            panic!("{draft}: expected target and sibling corrections, got {actual:?}");
        };
        assert_eq!(value, json!({"count": 12, "active": true}), "{draft}");
        assert_eq!(fixes.len(), 2, "{draft}");
        assert_eq!(fixes[0].kind, FixKind::StringToNumber);
        assert_eq!(fixes[1].kind, FixKind::StringToBoolean);
    }
}
