//! A JSON object/array that arrived as a string, e.g. `"{\"a\": 1}"`.

use serde_json::Value;

use super::{Corrector, has_declared_type};
use crate::fix::{Fix, FixKind, JsonPointer};

pub(super) fn correct(
    c: &mut Corrector<'_>,
    value: &mut Value,
    types: &[&str],
    path: &JsonPointer,
) {
    let Some(text) = value.as_str() else {
        return;
    };
    // Only when the schema wants a container and does not accept the string as-is.
    let wants_container = types.contains(&"object") || types.contains(&"array");
    if !wants_container || types.contains(&"string") {
        return;
    }
    let Some(parsed) = parse_container(text, types) else {
        return;
    };
    let before = std::mem::replace(value, parsed.clone());
    c.record(Fix::replaced(
        path,
        FixKind::ParseStringifiedJson,
        before,
        parsed,
    ));
}

/// A string child of a container-only leaf cannot need another correction,
/// except that a rejected array parse is wrapped as a singleton. Non-string
/// array leaves also only need wrapping, without traversing a child schema.
/// Allocate the path only when recording a parse or wrap, then move it into audit.
pub(super) fn correct_container_child(
    c: &mut Corrector<'_>,
    value: &mut Value,
    declared: Option<&Value>,
    path: impl FnOnce() -> JsonPointer,
) -> bool {
    let Some(name @ ("object" | "array")) = declared.and_then(Value::as_str) else {
        return false;
    };
    let Some(text) = value.as_str() else {
        if name != "array" {
            return false;
        }
        if !value.is_array() && !value.is_null() {
            super::array::wrap(c, value, path());
        }
        return true;
    };
    if let Some(parsed) = parse_container(text, &[name]) {
        let before = std::mem::replace(value, parsed.clone());
        c.record(Fix {
            path: path(),
            kind: FixKind::ParseStringifiedJson,
            before: Some(before),
            after: Some(parsed),
        });
    } else if name == "array" {
        super::array::wrap(c, value, path());
    }
    true
}

fn parse_container(text: &str, types: &[&str]) -> Option<Value> {
    // Like top-level input, a stringified document may carry one UTF-8 signature.
    // Strip it only for parsing; the original string remains in the audit.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // A different leading token cannot deserialize to an accepted container.
    // Avoid building a potentially large rejected value in that case.
    let start = text
        .bytes()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))?;
    // The skipped bytes are exactly JSON whitespace, and hence ASCII.
    // Pass the already located token to the parser rather than rescanning.
    let text = &text[start..];
    let first = text.as_bytes().first().copied();
    if !matches!(first, Some(b'{') if types.contains(&"object"))
        && !matches!(first, Some(b'[') if types.contains(&"array"))
    {
        return None;
    }
    let Ok(parsed) = serde_json::from_str::<Value>(text) else {
        return None;
    };
    if !(parsed.is_object() || parsed.is_array()) || !has_declared_type(&parsed, types) {
        return None;
    }
    Some(parsed)
}
