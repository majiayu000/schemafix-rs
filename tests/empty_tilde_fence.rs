mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn an_empty_tilde_fence_does_not_hide_the_next_fenced_scalar() {
    let raw = "Empty example:\r\n~~~~json\r\n   \r\n~~~~~\r\nResult:\n~~~json\n\"Ready\"\n~~~\n";
    let (value, kinds) = expect_fixed(run(&json!({"type":"string"}), raw));
    assert_eq!(value, json!("Ready"));
    assert_eq!(kinds, [FixKind::ExtractJson]);
}
