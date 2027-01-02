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

fn ancestor_or_same(path: &str, target: &str) -> bool {
    target == path
        || target
            .strip_prefix(path)
            .is_some_and(|s| s.starts_with('/'))
}

// Work only in a clone of the ordinary result. Neither failed attempts nor
// partially successful groups can modify the original outcome or audit.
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
    if !plain(schema, true) {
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
    let original: Value = serde_json::from_str(raw).ok()?;
    if crate::duplicate::duplicate_key(raw).is_some() {
        return None;
    }
    let mut candidate = value.clone();
    let mut removed = Vec::new();
    if let Some(item) = items(schema) {
        omit(
            item,
            &JsonPointer::root(),
            &original,
            &mut candidate,
            fixes,
            &mut removed,
        )?;
    } else if schema.get("type")?.as_str()? == "object" {
        for (key, prop) in schema.get("properties")?.as_object()? {
            let Some(item) = items(prop) else { continue };
            let Some(rows) = candidate.get_mut(key) else {
                continue;
            };
            if !rows.is_array() {
                continue;
            }
            omit(
                item,
                &JsonPointer::root().child_key(key),
                original.get(key)?,
                rows,
                fixes,
                &mut removed,
            )?;
        }
    } else {
        return None;
    }
    Some((candidate, removed))
}

fn omit(
    item: &Value,
    path: &JsonPointer,
    original: &Value,
    corrected: &mut Value,
    fixes: &[Fix],
    removed: &mut Vec<RemovedItem>,
) -> Option<()> {
    let original = original.as_array()?;
    let rows = corrected.as_array_mut()?;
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
    for (index, (row, before)) in rows.iter().zip(original).enumerate() {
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
                before: before.clone(),
                errors,
            },
        ));
    }
    if !rejected.is_empty() && rejected.len() == rows.len() {
        return None;
    }
    let mut rejected = rejected.into_iter().peekable();
    let mut index = 0;
    rows.retain(|_| {
        let keep = rejected.peek().is_none_or(|(i, _)| *i != index);
        if !keep {
            removed.push(rejected.next().expect("matched index").1);
        }
        index += 1;
        keep
    });
    Some(())
}
