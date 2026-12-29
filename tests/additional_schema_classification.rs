use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn shared_additional_schema_preserves_declared_and_fallback_behavior() {
    let cases = [
        (
            json!({"type":"integer","title":"metric","minimum":0}),
            json!("7"),
            json!(7),
            FixKind::StringToNumber,
        ),
        (
            json!({"enum":["ready","paused"],"title":"status"}),
            json!("READY"),
            json!("ready"),
            FixKind::EnumCase,
        ),
        (
            json!({"type":"string","enum":["ready","paused"],"title":"status"}),
            json!("READY"),
            json!("ready"),
            FixKind::EnumCase,
        ),
        (
            json!({"type":"object"}),
            json!("{\"count\":3}"),
            json!({"count":3}),
            FixKind::ParseStringifiedJson,
        ),
    ];
    for (additional, input, output, kind) in cases {
        let schema = json!({"type":"object","properties":{"literal":{},"explicit":{"type":"integer"}},"additionalProperties":additional});
        let raw = json!({"literal": input, "explicit":"5", "a/~":input, "b":input});
        let found = Fixer::new(&schema).unwrap().fix(&raw.to_string());
        assert!(matches!(found, Outcome::Fixed { .. }));
        assert_eq!(
            found.value(),
            Some(&json!({"literal":input,"explicit":5,"a/~":output,"b":output}))
        );
        assert_eq!(found.fixes().len(), 3);
        assert_eq!(found.fixes()[0].path.as_str(), "/a~1~0");
        assert_eq!(found.fixes()[0].kind, kind);
        assert_eq!(found.fixes()[1].kind, kind);
        assert_eq!(found.fixes()[2].path.as_str(), "/explicit");
    }
}

#[test]
fn shared_assertion_and_complex_additional_schemas() {
    let assertion = json!({"type":"object","properties":{"explicit":{"type":"integer"}},"additionalProperties":{"minLength":2}});
    let found = Fixer::new(&assertion)
        .unwrap()
        .fix(r#"{"explicit":"5","x":"a","y":"ok"}"#);
    assert!(matches!(found, Outcome::Invalid { .. }));
    assert_eq!(found.value(), Some(&json!({"explicit":5,"x":"a","y":"ok"})));
    let nested = json!({"type":"object","properties":{"explicit":false},"additionalProperties":{"type":"object","properties":{"count":{"type":"integer"}}}});
    let found = Fixer::new(&nested)
        .unwrap()
        .fix(r#"{"explicit":{"count":"5"},"x":{"count":"7"}}"#);
    assert!(matches!(found, Outcome::Invalid { .. }));
    assert_eq!(
        found.value(),
        Some(&json!({"explicit":{"count":"5"},"x":{"count":7}}))
    );
    assert_eq!(found.fixes()[0].path.as_str(), "/x/count");
}
