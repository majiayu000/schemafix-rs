//! Pipeline: raw text → extraction + syntax repair → schema correction → validation.

use serde_json::Value;
use std::borrow::Cow;

use crate::correct::{Corrector, Resources};
use crate::fix::JsonPointer;
use crate::{Outcome, SchemaError, SchemaViolation, parse};

/// Options controlling which corrections are allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixOptions {
    /// Remove properties rejected by `additionalProperties: false`. Default `false`.
    pub drop_additional_properties: bool,
    /// Fill missing `required` properties that declare a `default`. Default `true`.
    pub fill_defaults: bool,
    /// Reject inputs larger than this many bytes before parsing. Default unlimited.
    pub max_input_bytes: Option<usize>,
}

impl Default for FixOptions {
    fn default() -> Self {
        Self {
            drop_additional_properties: false,
            fill_defaults: true,
            max_input_bytes: None,
        }
    }
}

/// A compiled schema plus options; reusable across many inputs.
pub struct Fixer {
    // Boxed so node addresses (the keys of `branches`) stay put when the
    // Fixer moves.
    schema: Box<Value>,
    validator: jsonschema::Validator,
    branches: Resources,
    opts: FixOptions,
    prefix_integers: Option<crate::correct::prefix::Plan>,
    unique_object: bool,
}

impl Fixer {
    /// Compile `schema` with default options.
    pub fn new(schema: &Value) -> Result<Self, SchemaError> {
        Self::with_options(schema, FixOptions::default())
    }

    /// Compile `schema` with explicit options. Remote `$ref`s are not fetched
    /// and make compilation fail.
    pub fn with_options(schema: &Value, opts: FixOptions) -> Result<Self, SchemaError> {
        Self::with_schema(Cow::Borrowed(schema), opts)
    }

    // The typed entry point already owns the generated schema. Preserve
    // validation-before-storage for both paths, then move it when available.
    pub(crate) fn with_schema(
        schema: Cow<'_, Value>,
        opts: FixOptions,
    ) -> Result<Self, SchemaError> {
        let validator =
            jsonschema::validator_for(&schema).map_err(|err| SchemaError(err.to_string()))?;
        let schema = Box::new(schema.into_owned());
        let branches = Resources::compile(&schema);
        Ok(Self {
            schema,
            validator,
            branches,
            opts,
            prefix_integers: None,
            unique_object: false,
        })
    }

    /// Opt into lossless numeric-string correction at plain integer
    /// positions in 2020-12 `prefixItems`. The entire result must validate.
    /// Does not follow references or descend through combinators.
    #[must_use]
    pub fn with_prefix_integers(mut self) -> Self {
        self.prefix_integers = (jsonschema::Draft::default().detect(&self.schema)
            == jsonschema::Draft::Draft202012)
            .then(|| crate::correct::prefix::Plan::new(&self.schema));
        self
    }

    /// After a strict example object or array still fails ordinary correction,
    /// accept exactly one later object that validates without repair. Later
    /// objects must start on separate lines, optionally in JSON backtick
    /// fences. Unsupported text or ambiguity preserves the original outcome.
    #[must_use]
    pub fn with_unique_object(mut self) -> Self {
        self.unique_object = true;
        self
    }

    /// Run the full pipeline on raw model output.
    pub fn fix(&self, raw: &str) -> Outcome {
        let mut fixes = Vec::new();
        let parsed = self
            .check_size(raw)
            .and_then(|()| parse::parse(raw, &mut fixes));
        let mut value = match parsed {
            Ok(value) => value,
            Err(message) => {
                return Outcome::Invalid {
                    value: None,
                    fixes,
                    errors: vec![SchemaViolation {
                        path: JsonPointer::root(),
                        message,
                    }],
                };
            }
        };
        // A value that already validates is never touched by schema corrections.
        if !self.validator.is_valid(&value) {
            let prefix_len = fixes.len();
            let prefix_capacity = fixes.capacity();
            // Continue the existing parsing audit rather than collecting
            // corrections in a second buffer and appending them afterward.
            let mut corrector =
                Corrector::new(&self.schema, &self.opts, &self.branches).with_fixes(fixes);
            corrector.correct(&mut value, &self.schema, &JsonPointer::root());
            fixes = corrector.into_fixes();
            let ordinary = fixes.len();
            if let Some(plan) = &self.prefix_integers {
                crate::correct::prefix::correct(
                    plan,
                    &mut value,
                    &self.schema,
                    &JsonPointer::root(),
                    &mut fixes,
                );
            }
            // Earlier parsing fixes precede the first validation check.
            let unchanged = fixes.len() == prefix_len;
            if prefix_len != 0 && fixes.len() > prefix_capacity {
                // A large appended correction list previously grew the parse
                // buffer directly to fit. Avoid retaining a nearly empty
                // extra doubling when incremental recording crosses a boundary.
                fixes.shrink_to(fixes.len().max(prefix_capacity.saturating_mul(2)));
            }
            if unchanged || !self.validator.is_valid(&value) {
                // Prefix edits replace disjoint scalar leaves only. Undo them
                // on failure without cloning the entire candidate document.
                if fixes.len() > ordinary {
                    for fix in fixes.drain(ordinary..) {
                        *value
                            .pointer_mut(fix.path.as_str())
                            .expect("existing tuple slot") = fix.before.expect("replaced string");
                    }
                }
                if self.unique_object
                    && let Some(selected) =
                        crate::selection::select(raw, &fixes[..prefix_len], &self.validator)
                {
                    return selected;
                }
                let errors = self.violations(&value);
                return Outcome::Invalid {
                    value: Some(value),
                    fixes,
                    errors,
                };
            }
        }
        if fixes.is_empty() {
            Outcome::Valid { value }
        } else {
            Outcome::Fixed { value, fixes }
        }
    }

    /// Opt into audited omission of genuinely invalid members of plain
    /// homogeneous root arrays or directly named object array properties.
    /// Runs ordinary correction first, then considers omissions only for strict
    /// JSON with unambiguous original positions. Unsupported schema constructs,
    /// a fully rejected list, or a result that fails whole-schema validation
    /// leave the ordinary outcome unchanged.
    pub fn fix_dropping_invalid_items(&self, raw: &str) -> crate::SalvageOutcome {
        crate::salvage::attempt(&self.schema, &self.validator, raw, self.fix(raw))
    }

    fn check_size(&self, raw: &str) -> Result<(), String> {
        match self.opts.max_input_bytes {
            Some(limit) if raw.len() > limit => Err(format!("input exceeds {limit} bytes")),
            _ => Ok(()),
        }
    }

    fn violations(&self, value: &Value) -> Vec<SchemaViolation> {
        self.validator
            .iter_errors(value)
            .map(|err| SchemaViolation {
                path: JsonPointer::from(err.instance_path().as_str()),
                message: err.to_string(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;
    use serde_json::json;

    #[test]
    fn unchanged_invalid_input_only_needs_one_check_and_its_diagnostics() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let schema = json!({"type": "array", "items": {"format": "checked"}});
        let mut fixer = Fixer::new(&schema).unwrap();
        fixer.validator = jsonschema::options()
            .with_format("checked", move |text| {
                counter.fetch_add(1, Ordering::Relaxed);
                text == "ok"
            })
            .should_validate_formats(true)
            .build(&schema)
            .unwrap();

        let input = json!(["ok", "bad"]);
        assert!(!fixer.validator.is_valid(&input));
        let errors = fixer.violations(&input);
        let expected_calls = calls.swap(0, Ordering::Relaxed);
        assert!(expected_calls > 0);
        for raw in [r#"["ok","bad"]"#, r#"Result: ["ok","bad"]"#] {
            let outcome = fixer.fix(raw);
            assert_eq!(outcome.value(), Some(&input));
            assert!(
                matches!(outcome, Outcome::Invalid { errors: ref found, .. } if found == &errors)
            );
            assert_eq!(calls.swap(0, Ordering::Relaxed), expected_calls);
        }
    }
}
