mod common;

use common::run;
use schemafix::{JsonPointer, Outcome};
use serde_json::json;

#[test]
fn display_quotes_control_characters_without_changing_pointer_lookups() {
    for key in ["会议\n标签/一~", "阶段\r\n备注", "品类\t名称"] {
        let raw = json!({(key):"42"});
        let schema = json!({"properties":{(key):{"type":"integer"}}});
        let Outcome::Fixed { value, fixes } = run(&schema, &raw.to_string()) else {
            panic!("numeric field should be corrected")
        };
        let fix = &fixes[0];
        assert_eq!(fix.path, JsonPointer::root().child(key));
        assert_eq!(value.pointer(fix.path.as_str()), Some(&json!(42)));
        assert_eq!(fix.path.to_string(), json!(fix.path.as_str()).to_string());
        assert_eq!(fix.to_string().lines().count(), 1);
        let invalid = run(&schema, &json!({(key):"unknown"}).to_string());
        let hint = invalid.retry_hint().unwrap();
        assert_eq!(hint.lines().count(), 3);
        assert!(hint.contains(&format!("- {}: ", fix.path)));
    }
}

#[test]
fn ordinary_pointers_and_root_stay_unchanged() {
    assert_eq!(JsonPointer::root().to_string(), "(root)");
    assert_eq!(
        JsonPointer::root().child("天气/备注~").to_string(),
        "/天气~1备注~0"
    );
}
