//! Case-insensitive string `enum` matching.

use serde_json::Value;

use super::Corrector;
use crate::fix::{Fix, FixKind, JsonPointer};

pub(super) fn correct(
    c: &mut Corrector<'_>,
    value: &mut Value,
    schema: &Value,
    path: &JsonPointer,
) {
    if let Some(corrected) = matching_enum_string(value, schema) {
        replace(c, value, corrected, path.clone());
    }
}

/// For an enum-only child, do not allocate its pointer until a correction
/// is known to be necessary. Other schema keywords use the normal traversal.
pub(super) fn correct_child(
    c: &mut Corrector<'_>,
    value: &mut Value,
    schema: &Value,
    path: impl FnOnce() -> JsonPointer,
) {
    if let Some(corrected) = matching_enum_string(value, schema) {
        replace(c, value, corrected, path());
    }
}

fn replace(c: &mut Corrector<'_>, value: &mut Value, corrected: &str, path: JsonPointer) {
    let after = Value::String(corrected.to_owned());
    let before = std::mem::replace(value, after.clone());
    c.record(Fix {
        path,
        kind: FixKind::EnumCase,
        before: Some(before),
        after: Some(after),
    });
}

/// The unique enum member equal to `value` ignoring ASCII case. `None` when
/// the value already matches exactly, matches nothing, or matches several
/// members that differ only in case.
pub(super) fn matching_enum_string<'a>(value: &Value, schema: &'a Value) -> Option<&'a str> {
    let current = value.as_str()?;
    let choices = schema.get("enum")?.as_array()?;
    let mut matching = None;
    for choice in choices.iter().filter_map(Value::as_str) {
        if choice == current {
            return None;
        }
        if choice.eq_ignore_ascii_case(current) {
            match matching {
                None => matching = Some(choice),
                Some(previous) if previous == choice => {}
                Some(_) => return None,
            }
        }
    }
    matching
}
