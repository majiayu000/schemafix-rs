mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn empty_backtick_example_does_not_hide_next_scalar() {
    let raw = "Example:\r\n````json\r\n \t\r\n`````\r\nResult:\n```json\nfalse\n```\n";
    let (value, kinds) = expect_fixed(run(&json!({"type":"boolean"}), raw));
    assert_eq!(value, json!(false));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}
