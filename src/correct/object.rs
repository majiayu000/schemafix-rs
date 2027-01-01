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
    let mut additional_kind = None;
    if properties.is_some() || additional.is_some() {
        for (name, child) in object.iter_mut() {
            // A declared empty or boolean property still wins over additionalProperties.
            let (child_schema, cached) = match properties.and_then(|p| p.get(name)) {
                Some(schema) => (schema, None),
                None => {
                    let Some(schema) = additional else { continue };
                    let Some(map) = schema.as_object() else {
                        continue;
                    };
                    (
                        schema,
                        Some(*additional_kind.get_or_insert_with(|| ChildKind::classify(map))),
                    )
                }
            };
            if let Some(map) = child_schema.as_object() {
                // Preserve lazy classification of declared properties. Only
                // the shared fallback can reuse results across multiple keys.
                if cached.map_or_else(|| super::enum_only(map), |kind| kind.enum_only)
                    || (child.is_string()
                        && cached.map_or_else(
                            || super::typed_string_enum(map),
                            |kind| kind.typed_string_enum,
                        ))
                {
                    super::enum_::correct_child(c, child, child_schema, || path.child_key(name));
                } else {
                    let leaf = cached.map_or_else(|| super::leaf_type(map), |kind| kind.leaf_type);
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
                    if !cached
                        .map_or_else(|| super::assertion_only(map), |kind| kind.assertion_only)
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

// The same fallback schema is used for every unlisted key. Cache only its
// immutable classification; value-dependent checks remain per child.
#[derive(Clone, Copy)]
struct ChildKind<'a> {
    enum_only: bool,
    typed_string_enum: bool,
    leaf_type: Option<&'a Value>,
    assertion_only: bool,
}

impl<'a> ChildKind<'a> {
    fn classify(map: &'a Map<String, Value>) -> Self {
        Self {
            enum_only: super::enum_only(map),
            typed_string_enum: super::typed_string_enum(map),
            leaf_type: super::shared_leaf_type(map),
            assertion_only: super::assertion_only(map),
        }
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
fn fill_conjunctive_defaults<'a>(
    c: &mut Corrector<'a>,
    object: &mut Map<String, Value>,
    schema: &'a Value,
    path: &JsonPointer,
) {
    let Some(parts) = schema.get("allOf").and_then(Value::as_array) else {
        return;
    };
    let candidates = c
        .conjunctive_cache
        .entry(std::ptr::from_ref(schema) as usize)
        .or_insert_with(|| conjunctive_candidates(schema, parts));
    for &(name, default) in candidates.iter() {
        if object.contains_key(name) {
            continue;
        }
        object.insert(name.to_owned(), default.clone());
        c.fixes.push(Fix {
            path: path.child_key(name),
            kind: FixKind::FillDefault,
            before: None,
            after: Some(default.clone()),
        });
    }
}

// The member declarations are immutable for a correction run. Resolve
// their unconditional candidates once per visited schema; recheck presence
// and preserve declaration order on every instance.
fn conjunctive_candidates<'a>(schema: &'a Value, parts: &'a [Value]) -> Vec<(&'a str, &'a Value)> {
    let mut candidates = Vec::new();
    let members = || std::iter::once(schema).chain(parts);
    if members().any(|s| s.get("$ref").is_some()) {
        return candidates;
    }

    for member in members() {
        let Some(required) = member.get("required").and_then(Value::as_array) else {
            continue;
        };
        for name in required.iter().filter_map(Value::as_str) {
            if conjunctive_property(member, name).is_some() {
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
                candidates.push((name, default));
            }
        }
    }
    candidates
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
