use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Value, json};

#[test]
fn integer_or_array_repairs_agree_with_the_validators_number_type() {
    let schema = json!({
        "type": "object",
        "properties": {"n": {"type": ["integer", "array"]}, "k": {"type": "integer"}}
    });
    let fixer = Fixer::new(&schema).unwrap();
    let integer = jsonschema::validator_for(&json!({"type": "integer"})).unwrap();
    for raw in [
        "42",
        "42.0",
        "0.5",
        "18446744073709551616.5",
        "-18446744073709551616.5",
        "1e-400",
        "1e400",
        "-1e400",
    ] {
        // A default serde_json build cannot represent the overflowing literals.
        let Ok(n) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let wraps = !integer.is_valid(&n);
        let expected = if wraps { json!([n]) } else { n };
        let input = format!(r#"{{"n":{raw},"k":"7"}}"#);
        let Outcome::Fixed { value, fixes } = fixer.fix(&input) else {
            panic!("union was not repaired for {raw}");
        };
        assert_eq!(value, json!({"n": expected, "k": 7}), "{raw}");
        assert_eq!(fixes.len(), 1 + usize::from(wraps), "{raw}");
        assert_eq!(
            fixes.iter().any(|f| f.path.as_str() == "/n" && f.kind == FixKind::WrapInArray),
            wraps,
            "{raw}"
        );
    }
}
