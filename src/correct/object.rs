//! `properties` recursion, `required` defaults and `additionalProperties: false`.

use serde_json::{Map, Value};

use super::Corrector;
use crate::fix::{Fix, FixKind, JsonPointer};

pub(super) fn correct<'a>(
    c: &mut Corrector<'a>,
    value: &mut Value,
    schema: &'a Value,
    path: &JsonPointer,
) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let properties = schema.get("properties").and_then(Value::as_object);
    // Without patternProperties, unlisted keys unambiguously use the
    // additionalProperties schema from this same schema object.
    let additional = schema.get("additionalProperties").filter(|value| {
        value.as_object().is_some_and(|map| !map.is_empty()) && !has_pattern_properties(schema)
    });
    if properties.is_some() || additional.is_some() {
        for (name, child) in object.iter_mut() {
            // A declared empty property still wins over additionalProperties.
            if let Some(child_schema) = properties.and_then(|p| p.get(name)).or(additional)
                && let Some(map) = child_schema.as_object()
            {
                if super::enum_only(map) || (child.is_string() && super::typed_string_enum(map)) {
                    super::enum_::correct_child(c, child, child_schema, || path.child_key(name));
                } else {
                    // All child correction paths use this same immutable
                    // classification; avoid scanning the keywords repeatedly.
                    let leaf = super::leaf_type(map);
                    if super::array::unwrap_leaf_child(c, child, leaf, || path.child_key(name))
                        || super::scalar::correct_scalar_child(c, child, leaf, || {
                            path.child_key(name)
                        })
                        || super::stringified::correct_container_child(c, child, leaf, || {
                            path.child_key(name)
                        })
                    {
                        continue;
                    }
                    if !super::assertion_only(map)
                        && !leaf.is_some_and(|declared| super::matches_leaf_type(declared, child))
                    {
                        c.correct(child, child_schema, &path.child_key(name));
                    }
                }
            }
        }
    }
    if c.opts.fill_defaults {
        fill_defaults(c, object, schema, properties, path);
        fill_conjunctive_defaults(c, object, schema, path);
    }
    if c.opts.drop_additional_properties {
        drop_additional(c, object, schema, properties, path);
    }
}

fn fill_defaults<'a>(
    c: &mut Corrector<'a>,
    object: &mut Map<String, Value>,
    schema: &'a Value,
    properties: Option<&'a Map<String, Value>>,
    path: &JsonPointer,
) {
    let (Some(required), Some(properties)) =
        (schema.get("required").and_then(Value::as_array), properties)
    else {
        return;
    };
    for name in required.iter().filter_map(Value::as_str) {
        if object.contains_key(name) {
            continue;
        }
        let Some(property) = properties.get(name) else {
            continue;
        };
        let Some(default) = c.required_default(property) else {
            continue;
        };
        insert_default(c, object, name, default, path);
    }
}

/// A required key and its default can be split between unconditional
/// conjuncts. Only join direct declarations: nested alternatives and
/// reference scopes are not interchangeable with this object.
fn fill_conjunctive_defaults(
    c: &mut Corrector<'_>,
    object: &mut Map<String, Value>,
    schema: &Value,
    path: &JsonPointer,
) {
    let Some(parts) = schema.get("allOf").and_then(Value::as_array) else {
        return;
    };
    let members = || std::iter::once(schema).chain(parts);
    if members().any(|s| s.get("$ref").is_some()) {
        return;
    }

    for member in members() {
        let Some(required) = member.get("required").and_then(Value::as_array) else {
            continue;
        };
        for name in required.iter().filter_map(Value::as_str) {
            if object.contains_key(name) || conjunctive_property(member, name).is_some() {
                continue;
            }
            // Do not choose between competing definitions or interpret a
            // $ref sibling as an unconditional default in a legacy dialect.
            let mut declarations = members().filter_map(|s| conjunctive_property(s, name));
            let Some(property) = declarations.next() else {
                continue;
            };
            if declarations.any(|other| other != property) || property.get("$ref").is_some() {
                continue;
            }
            if let Some(default) = property.get("default") {
                insert_default(c, object, name, default, path);
            }
        }
    }
}

// True and annotation-only properties without a default do not compete with
// a default on another unconditional declaration. Keep unknown keywords opaque.
fn conjunctive_property<'a>(member: &'a Value, name: &str) -> Option<&'a Value> {
    let property = member.get("properties")?.get(name)?;
    if property.as_bool() == Some(true)
        || property.as_object().is_some_and(|keywords| {
            keywords
                .keys()
                .all(|key| key != "default" && super::is_annotation(key))
        })
    {
        None
    } else {
        Some(property)
    }
}

fn insert_default(
    c: &mut Corrector<'_>,
    object: &mut Map<String, Value>,
    name: &str,
    default: &Value,
    path: &JsonPointer,
) {
    object.insert(name.to_owned(), default.clone());
    c.record(Fix {
        path: path.child_key(name),
        kind: FixKind::FillDefault,
        before: None,
        after: Some(default.clone()),
    });
}

// An empty pattern map matches no keys, exactly like an absent keyword.
// Keep a conservative guard for nonempty or malformed declarations.
fn has_pattern_properties(schema: &Value) -> bool {
    schema
        .get("patternProperties")
        .is_some_and(|patterns| !patterns.as_object().is_some_and(Map::is_empty))
}

fn drop_additional(
    c: &mut Corrector<'_>,
    object: &mut Map<String, Value>,
    schema: &Value,
    properties: Option<&Map<String, Value>>,
    path: &JsonPointer,
) {
    // patternProperties would need regex matching to decide; leave such
    // objects to validation rather than guess.
    if schema.get("additionalProperties") != Some(&Value::Bool(false))
        || has_pattern_properties(schema)
    {
        return;
    }
    object.retain(|name, value| {
        if properties.is_some_and(|known| known.contains_key(name)) {
            return true;
        }
        c.record(Fix {
            path: path.child_key(name),
            kind: FixKind::DropAdditionalProperty,
            before: Some(std::mem::take(value)),
            after: None,
        });
        false
    });
}
