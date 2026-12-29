use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn citation_url_escapes_do_not_choose_the_returned_array() {
    let schema = json!({"type": "array", "items": {"type": "integer"}});
    let fixer = Fixer::new(&schema).unwrap();
    for (tail, expected) in [
        (r"a\(b): [7,8]", vec![7, 8]),
        (r"a\)b[2]): [7,8]", vec![7, 8]),
        (r"a\)b: [7,8]", vec![1]),
        (r"a\\(b)): [7,8]", vec![7, 8]),
        (r"a\(b)", vec![1]),
    ] {
        let raw = format!("From [1](https://example.invalid/{tail}");
        let Outcome::Fixed { value, fixes } = fixer.fix(&raw) else {
            panic!("expected a fixed array: {raw}");
        };
        assert_eq!(value, json!(expected), "{raw}");
        assert_eq!(fixes.len(), 1, "{raw}");
        assert_eq!(fixes[0].kind, FixKind::ExtractJson, "{raw}");
    }
}
