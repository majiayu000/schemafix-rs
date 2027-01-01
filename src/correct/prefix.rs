//! A final, opt-in pass over direct tuple declarations. Keep this outside
//! combinator trials and the normal leaf/validation-only fast paths.

use serde_json::Value;

use crate::fix::{Fix, JsonPointer};

pub(crate) fn correct(value: &mut Value, schema: &Value, path: &JsonPointer, fixes: &mut Vec<Fix>) {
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
                {
                    correct(child, sub, &path.child_key(name), fixes);
                }
            }
        }
        Value::Array(items) => {
            let prefix = schema.get("prefixItems").and_then(Value::as_array);
            for (index, item) in items.iter_mut().enumerate() {
                let position = prefix.and_then(|p| p.get(index));
                if let Some(slot) = position.and_then(Value::as_object)
                    && slot.get("type").and_then(Value::as_str) == Some("integer")
                    && slot.keys().all(|k| k == "type" || super::is_annotation(k))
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
                {
                    correct(item, sub, &path.child_index(index), fixes);
                }
            }
        }
        _ => {}
    }
}
