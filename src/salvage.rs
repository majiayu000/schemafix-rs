//! Explicit opt-in omission of invalid members in context-independent arrays.
use serde_json::Value;

use crate::{Fix, JsonPointer, Outcome, SchemaViolation};

/// An omitted member, identified in the parsed input before ordinary corrections.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovedItem {
    pub path: JsonPointer,
    pub before: Value,
    /// Validation failures after ordinary corrections, at original instance paths.
    pub errors: Vec<SchemaViolation>,
}

/// Result of the opt-in pipeline. Ordinary outcomes retain their existing contract.
#[derive(Debug, Clone, PartialEq)]
pub enum SalvageOutcome {
    /// No omission took place, including when an omission could not be proven safe.
    Unchanged(Outcome),
    /// The whole document validates after ordinary corrections and audited omissions.
    Salvaged {
        value: Value,
        /// Ordinary corrections, in pre-omission coordinates.
        fixes: Vec<Fix>,
        removed: Vec<RemovedItem>,
    },
}

// Closed allowlist: no reference/resource rebinding, dialect inheritance, or
// context-sensitive applicators. Recurse only through actual schema positions,
// not through literal enum/const/default values or property names.
fn plain(schema: &Value, root: bool) -> bool {
    let Some(obj) = schema.as_object() else {
        return schema.is_boolean();
    };
    obj.iter().all(|(key, value)| match key.as_str() {
        "$schema" if root => value == "https://json-schema.org/draft/2020-12/schema",
        "$id" if root => value.is_string(),
        "properties" => value
            .as_object()
            .is_some_and(|props| props.values().all(|s| plain(s, false))),
        "items" | "additionalProperties" => plain(value, false),
        "type" | "required" | "enum" | "const" | "default" | "title" | "description"
        | "$comment" | "examples" | "deprecated" | "readOnly" | "writeOnly" | "minimum"
        | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf" | "minLength"
        | "maxLength" | "minProperties" | "maxProperties" | "minItems" | "maxItems"
        | "uniqueItems" => true,
        _ => false,
    })
}

fn items(schema: &Value) -> Option<&Value> {
    (schema.get("type")?.as_str()? == "array")
        .then(|| schema.get("items"))
        .flatten()
        .filter(|s| s.is_object() || s.is_boolean())
}

// A successful omission must remove at least one member and retain at
// least one member of that same group. Test this necessary condition on
// the ordinary corrected value before reparsing the original input.
fn has_possible_group(schema: &Value, value: &Value) -> bool {
    let can_omit = |rows: &Value| rows.as_array().is_some_and(|rows| rows.len() > 1);
    if items(schema).is_some() {
        return can_omit(value);
    }
    schema.get("type").and_then(Value::as_str) == Some("object")
        && schema
            .get("properties")
            .and_then(Value::as_object)
            .is_some_and(|props| {
                props.iter().any(|(key, prop)| {
                    items(prop).is_some() && value.get(key).is_some_and(can_omit)
                })
            })
}

fn ancestor_or_same(path: &str, target: &str) -> bool {
    target == path
        || target
            .strip_prefix(path)
            .is_some_and(|s| s.starts_with('/'))
}

// Build a separate candidate from surviving values. Neither failed attempts
// nor partially successful groups can modify the ordinary outcome or audit.
pub(crate) fn attempt(
    schema: &Value,
    validator: &jsonschema::Validator,
    raw: &str,
    outcome: Outcome,
) -> SalvageOutcome {
    let Outcome::Invalid {
        value: Some(value),
        fixes,
        ..
    } = &outcome
    else {
        return SalvageOutcome::Unchanged(outcome);
    };
    if !has_possible_group(schema, value) || !plain(schema, true) {
        return SalvageOutcome::Unchanged(outcome);
    }
    let Some((candidate, removed)) = plan(schema, raw, value, fixes) else {
        return SalvageOutcome::Unchanged(outcome);
    };
    if removed.is_empty() || !validator.is_valid(&candidate) {
        return SalvageOutcome::Unchanged(outcome);
    }
    let Outcome::Invalid { fixes, .. } = outcome else {
        unreachable!()
    };
    SalvageOutcome::Salvaged {
        value: candidate,
        fixes,
        removed,
    }
}

fn plan(
    schema: &Value,
    raw: &str,
    value: &Value,
    fixes: &[Fix],
) -> Option<(Value, Vec<RemovedItem>)> {
    // Require a strict JSON input for unambiguous original member identity.
    // Duplicate keys likewise make the original source ambiguous.
    let mut original: Value = serde_json::from_str(raw).ok()?;
    if crate::duplicate::duplicate_key(raw).is_some() {
        return None;
    }
    let mut removed = Vec::new();
    let candidate = if let Some(item) = items(schema) {
        omit(
            item,
            &JsonPointer::root(),
            &mut original,
            value,
            fixes,
            &mut removed,
        )??
    } else if schema.get("type")?.as_str()? == "object" {
        let mut replacements = std::collections::BTreeMap::new();
        for (key, prop) in schema.get("properties")?.as_object()? {
            let Some(item) = items(prop) else { continue };
            let Some(rows) = value.get(key) else { continue };
            if !rows.is_array() {
                continue;
            }
            if let Some(replacement) = omit(
                item,
                &JsonPointer::root().child_key(key),
                original.get_mut(key)?,
                rows,
                fixes,
                &mut removed,
            )? {
                replacements.insert(key.as_str(), replacement);
            }
        }
        if replacements.is_empty() {
            return None;
        }
        // Rebuild in the ordinary result's order (also when a downstream
        // crate enables serde_json/preserve_order), moving changed lists and
        // cloning only fields that survive untouched.
        Value::Object(
            value
                .as_object()?
                .iter()
                .map(|(key, value)| {
                    let value = replacements
                        .remove(key.as_str())
                        .unwrap_or_else(|| value.clone());
                    (key.clone(), value)
                })
                .collect(),
        )
    } else {
        return None;
    };
    Some((candidate, removed))
}

// None means the group is uncertain or completely rejected; Some(None)
// means no member failed, so no replacement array needs to be allocated.
fn omit(
    item: &Value,
    path: &JsonPointer,
    original: &mut Value,
    corrected: &Value,
    fixes: &[Fix],
    removed: &mut Vec<RemovedItem>,
) -> Option<Option<Value>> {
    let original = original.as_array_mut()?;
    let rows = corrected.as_array()?;
    if original.len() != rows.len()
        || fixes
            .iter()
            .any(|f| ancestor_or_same(f.path.as_str(), path.as_str()))
    {
        return None;
    }
    // This is equivalent only under the closed plain-schema allowlist above.
    // A compilation error is uncertainty, never evidence of a bad member.
    let item_validator = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .build(item)
        .ok()?;
    let mut rejected = Vec::new();
    for (index, (row, before)) in rows.iter().zip(original.iter_mut()).enumerate() {
        let mut errors = item_validator.iter_errors(row);
        let Some(first) = errors.next() else {
            continue;
        };
        // Valid rows produce no audit, so they need no owned index pointer.
        // Continue the same iterator to preserve diagnostic order.
        let row_path = path.child_index(index);
        let errors: Vec<_> = std::iter::once(first)
            .chain(errors)
            .map(|err| SchemaViolation {
                path: JsonPointer::from(
                    format!("{}{}", row_path.as_str(), err.instance_path().as_str()).as_str(),
                ),
                message: err.to_string(),
            })
            .collect();
        rejected.push((
            index,
            RemovedItem {
                path: row_path,
                before: std::mem::take(before),
                errors,
            },
        ));
    }
    if rejected.is_empty() {
        return Some(None);
    }
    if rejected.len() == rows.len() {
        return None;
    }
    let mut survivors = Vec::with_capacity(rows.len() - rejected.len());
    let mut rejected = rejected.into_iter().peekable();
    for (index, row) in rows.iter().enumerate() {
        if rejected.peek().is_some_and(|(i, _)| *i == index) {
            removed.push(rejected.next().expect("matched index").1);
        } else {
            survivors.push(row.clone());
        }
    }
    Some(Some(Value::Array(survivors)))
}
