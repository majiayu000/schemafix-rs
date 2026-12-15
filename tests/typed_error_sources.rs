#![cfg(feature = "schemars")]

use schemafix::{FixError, SchemaError, parse};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer};
use std::error::Error;

#[derive(Debug, PartialEq, JsonSchema)]
struct Label(String);

impl<'de> Deserialize<'de> for Label {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.is_empty() {
            return Err(serde::de::Error::custom("empty label"));
        }
        Ok(Self(text))
    }
}

#[test]
fn typed_parse_preserves_the_deserializer_error_in_the_source_chain() {
    let err = parse::<Label>(r#""""#).unwrap_err();
    assert!(matches!(&err, FixError::Deserialize(_)), "{err:?}");
    let source = err
        .source()
        .and_then(|s| s.downcast_ref::<serde_json::Error>())
        .expect("serde_json error should be discoverable through Error::source");
    assert!(source.is_data());
    assert_eq!(source.to_string(), "empty label");
    assert_eq!(err.to_string(), "deserialize failed: empty label");
    assert_eq!(
        parse::<Label>(r#""ready""#).unwrap(),
        (Label("ready".into()), vec![])
    );
}

#[test]
fn schema_errors_expose_their_source_but_outcomes_are_not_errors() {
    let err = FixError::Schema(SchemaError("bad type keyword".into()));
    let source = err
        .source()
        .and_then(|s| s.downcast_ref::<SchemaError>())
        .unwrap();
    assert_eq!(source.0, "bad type keyword");
    assert_eq!(err.to_string(), source.to_string());
    let err = parse::<Label>("{}").unwrap_err();
    assert!(matches!(err, FixError::Invalid(_)));
    assert!(err.source().is_none());
}
