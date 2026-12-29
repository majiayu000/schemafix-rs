use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Number, json};

#[test]
fn coercing_a_large_integer_must_preserve_the_emitted_decimal() {
    let fixer = Fixer::new(&json!({"type":"number"})).unwrap();
    let arbitrary = Number::from_u128(u128::MAX).is_some();
    for text in [
        "18446744073709551616",
        "-18446744073709551616",
        "1000000000000000128e+0",
    ] {
        let raw = json!(text).to_string();
        match fixer.fix(&raw) {
            Outcome::Invalid { value, fixes, .. } if !arbitrary => {
                assert_eq!(value, Some(json!(text)));
                assert!(fixes.is_empty());
            }
            Outcome::Fixed { value, fixes } if arbitrary => {
                assert_eq!(value.to_string(), text);
                assert_eq!(fixes.len(), 1);
                assert_eq!(fixes[0].kind, FixKind::StringToNumber);
            }
            other => panic!("{text}: {other:?}"),
        }
    }

    // Large native integers and exactly serializable float spellings still work.
    for text in ["18446744073709551615", "1e20", "3.125"] {
        let raw = json!(text).to_string();
        let Outcome::Fixed { value, fixes } = fixer.fix(&raw) else {
            panic!("expected exact conversion for {text}");
        };
        let expected: Number = text.parse().unwrap();
        assert_eq!(value.to_string(), expected.to_string());
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].kind, FixKind::StringToNumber);
    }

    // A matching shortest spelling alone must not accept an inexact binary integer.
    if !arbitrary {
        let out = fixer.fix(r#""1e23""#);
        assert!(matches!(out, Outcome::Invalid { .. }));
        assert!(out.fixes().is_empty());
    }
}
