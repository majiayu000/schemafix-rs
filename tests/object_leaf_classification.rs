use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn object_child_classifications_keep_correction_and_audit_semantics() {
    let wide = json!({
        "type": ["string", "null"], "title": "Name", "description": "Demo",
        "examples": ["text"], "default": "text", "readOnly": false, "writeOnly": false,
        "deprecated": false, "minLength": 0, "maxLength": 100
    });
    let schema = json!({
        "type": "object",
        "properties": {
            "name": wide, "count": {"type": "integer"},
            "wrap": {"type": "string"}, "status": {"type": "string", "enum": ["OK"]},
            "list": {"type": "array"},
            "nested": {"type": "object", "properties": {"value": {"type":"integer"}}},
            "fixed": {"const": "yes"}, "free": {}
        },
        "additionalProperties": wide
    });
    let fixer = Fixer::new(&schema).unwrap();
    let input = json!({
        "name": null, "count": "7", "wrap": ["text"], "status":"ok",
        "list":"[1,2]", "nested":{"value":"9"}, "fixed":"yes",
        "free": [1], "another": "unchanged"
    });
    let expected = json!({
        "name": null, "count": 7, "wrap": "text", "status":"OK",
        "list":[1,2], "nested":{"value":9}, "fixed":"yes",
        "free": [1], "another": "unchanged"
    });
    let out = fixer.fix(&input.to_string());
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&expected));
    assert_eq!(out.fixes().len(), 5);
    for (path, kind, before, after) in [
        ("/count", FixKind::StringToNumber, json!("7"), json!(7)),
        (
            "/wrap",
            FixKind::UnwrapSingleton,
            json!(["text"]),
            json!("text"),
        ),
        ("/status", FixKind::EnumCase, json!("ok"), json!("OK")),
        (
            "/nested/value",
            FixKind::StringToNumber,
            json!("9"),
            json!(9),
        ),
        (
            "/list",
            FixKind::ParseStringifiedJson,
            json!("[1,2]"),
            json!([1, 2]),
        ),
    ] {
        let fix = out
            .fixes()
            .iter()
            .find(|fix| fix.path.as_str() == path)
            .unwrap();
        assert_eq!(fix.kind, kind);
        assert_eq!(fix.before.as_ref(), Some(&before));
        assert_eq!(fix.after.as_ref(), Some(&after));
    }
    assert!(matches!(
        fixer.fix(&expected.to_string()),
        Outcome::Valid { .. }
    ));
    let mut invalid = input;
    invalid["fixed"] = json!("no");
    match fixer.fix(&invalid.to_string()) {
        Outcome::Invalid {
            errors,
            value,
            fixes,
        } => {
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].path.as_str(), "/fixed");
            assert_eq!(value.unwrap()["fixed"], json!("no"));
            assert_eq!(fixes, out.fixes());
        }
        other => panic!("expected invalid outcome, got {other:?}"),
    }
}
