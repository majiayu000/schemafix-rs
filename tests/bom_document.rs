mod common;

use common::run;
use schemafix::{FixKind, Outcome};
use serde_json::json;

#[test]
fn bom_does_not_turn_brackets_in_top_level_text_into_a_container() {
    for text in ["read [1,2] now", "文本 {内容} 示例", "A\u{feff}B [3]"] {
        let document = json!(text).to_string();
        let raw = format!("\u{feff}{document}");
        let Outcome::Fixed { value, fixes } = run(&json!({}), &raw) else {
            panic!("expected a complete JSON string for {text}");
        };
        assert_eq!(value, json!(text));
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].kind, FixKind::ExtractJson);
        assert_eq!(fixes[0].before, Some(json!(raw)));
        assert_eq!(fixes[0].after, Some(json!(document)));
    }
}

#[test]
fn only_the_transport_prefix_is_removed_and_schema_correction_still_runs() {
    let value = json!("A\u{feff}B [3]");
    assert_eq!(
        run(&json!({}), &value.to_string()),
        Outcome::Valid { value }
    );
    let schema = json!({"properties":{"x":{"type":"integer"}}});
    let out = run(&schema, "\u{feff} {\"x\":\"42\"}\n");
    assert_eq!(out.value(), Some(&json!({"x":42})));
    assert_eq!(
        out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        [FixKind::ExtractJson, FixKind::StringToNumber]
    );
}
