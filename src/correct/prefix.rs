//! A final, opt-in pass over direct tuple declarations. Keep this outside
//! combinator trials and the normal leaf/validation-only fast paths.

use serde_json::Value;
use std::collections::HashSet;

use crate::fix::{Fix, JsonPointer};

/// Immutable schema nodes that may lead to a plain integer tuple position.
/// Like the correction resource cache, addresses refer to the Fixer's boxed
/// schema. Only the actual direct schema edges visited below are indexed.
pub(crate) struct Plan(HashSet<usize>);

impl Plan {
    pub(crate) fn new(root: &Value) -> Self {
        let mut plan = Self(HashSet::new());
        plan.collect(root);
        plan
    }

    fn collect(&mut self, schema: &Value) -> bool {
        let mut reachable = false;
        if let Some(prefix) = schema.get("prefixItems").and_then(Value::as_array) {
            for slot in prefix {
                reachable |= plain_integer(slot);
                reachable |= self.collect(slot);
            }
        }
        if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
            for sub in properties.values() {
                reachable |= self.collect(sub);
            }
        }
        for key in ["items", "additionalProperties"] {
            if let Some(sub) = schema.get(key) {
                reachable |= self.collect(sub);
            }
        }
        if reachable {
            self.0.insert(std::ptr::from_ref(schema) as usize);
        }
        reachable
    }

    fn contains(&self, schema: &Value) -> bool {
        self.0.contains(&(std::ptr::from_ref(schema) as usize))
    }
}

fn plain_integer(slot: &Value) -> bool {
    slot.as_object().is_some_and(|slot| {
        slot.get("type").and_then(Value::as_str) == Some("integer")
            && slot.keys().all(|k| k == "type" || super::is_annotation(k))
    })
}

pub(crate) fn correct(
    plan: &Plan,
    value: &mut Value,
    schema: &Value,
    path: &JsonPointer,
    fixes: &mut Vec<Fix>,
) {
    if !plan.contains(schema) {
        return;
    }
    let Some(map) = schema.as_object() else {
        return;
    };
    // Only descend unambiguous paths. In particular, don't interpret
    // references, conditionals, unions or embedded schema dialects.
    if map.get("type").is_some_and(Value::is_array)
        || !map.keys().all(|key| {
            matches!(
                key.as_str(),
                "type"
                    | "properties"
                    | "required"
                    | "additionalProperties"
                    | "items"
                    | "prefixItems"
                    | "minItems"
                    | "maxItems"
                    | "uniqueItems"
                    | "$defs"
                    | "$id"
            ) || (key == "$schema" && path.as_str().is_empty())
                || super::is_annotation(key)
        })
    {
        return;
    }
    match value {
        Value::Object(object) => {
            for (name, child) in object {
                if (child.is_object() || child.is_array())
                    && let Some(sub) = schema
                        .get("properties")
                        .and_then(|p| p.get(name))
                        .or_else(|| schema.get("additionalProperties"))
                    && plan.contains(sub)
                {
                    correct(plan, child, sub, &path.child_key(name), fixes);
                }
            }
        }
        Value::Array(items) => {
            let prefix = schema.get("prefixItems").and_then(Value::as_array);
            for (index, item) in items.iter_mut().enumerate() {
                let position = prefix.and_then(|p| p.get(index));
                if position.is_some_and(plain_integer)
                    && let Some(text) = item.as_str()
                    && let Some((kind, after)) = super::scalar::convert(text, &["integer"])
                {
                    fixes.push(Fix {
                        path: path.child_index(index),
                        kind,
                        before: Some(std::mem::replace(item, after.clone())),
                        after: Some(after),
                    });
                } else if (item.is_array() || item.is_object())
                    && let Some(sub) = position.or_else(|| schema.get("items"))
                    && plan.contains(sub)
                {
                    correct(plan, item, sub, &path.child_index(index), fixes);
                }
            }
        }
        _ => {}
    }
}
