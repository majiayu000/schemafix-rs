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
