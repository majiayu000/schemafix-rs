#![cfg(feature = "schemars")]

use std::fmt::{self, Write};

use schemafix::{FixError, Outcome, parse};
use serde_json::json;

#[test]
fn typed_error_matches_the_owned_hint_for_multiple_violations() {
    let error = parse::<Vec<u8>>(r#"[true,"apple",null]"#).unwrap_err();
    let FixError::Invalid(outcome) = &error else {
        panic!("expected schema violations: {error:?}");
    };
    let hint = outcome.retry_hint().unwrap();
    assert!(hint.contains("/0") && hint.contains("/1") && hint.contains("/2"));
    assert_eq!(
        error.to_string(),
        format!("output does not match schema: {hint}")
    );
}

#[test]
fn manually_wrapped_valid_output_still_has_no_hint() {
    let error = FixError::Invalid(Outcome::Valid { value: json!(1) });
    assert_eq!(error.to_string(), "output does not match schema: ");
}

#[test]
fn writing_the_problems_propagates_formatter_errors() {
    struct RejectProblems;

    impl Write for RejectProblems {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            if text.contains("Problems") {
                return Err(fmt::Error);
            }
            Ok(())
        }
    }

    let error = parse::<u8>("false").unwrap_err();
    assert!(write!(RejectProblems, "{error}").is_err());
}

#[test]
fn typed_errors_expose_their_wrapped_causes() {
    use std::error::Error;

    let serde_error = serde_json::from_str::<u8>("false").unwrap_err();
    let expected = serde_error.to_string();
    let error = FixError::Deserialize(serde_error);
    assert_eq!(
        error
            .source()
            .and_then(|cause| cause.downcast_ref::<serde_json::Error>())
            .map(ToString::to_string),
        Some(expected)
    );

    let schema_error = match schemafix::Fixer::new(&json!({"type": 3})) {
        Err(error) => error,
        Ok(_) => panic!("invalid schema compiled"),
    };
    let expected = schema_error.to_string();
    let error = FixError::Schema(schema_error);
    assert_eq!(
        error
            .source()
            .and_then(|cause| cause.downcast_ref::<schemafix::SchemaError>())
            .map(ToString::to_string),
        Some(expected)
    );

    let invalid = parse::<u8>("false").unwrap_err();
    assert!(invalid.source().is_none());
}
