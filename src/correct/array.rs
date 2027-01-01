//! Singleton wrapping/unwrapping and `items` recursion.

use serde_json::Value;

use super::{Corrector, has_declared_type};
use crate::fix::{Fix, FixKind, JsonPointer};

/// `[x]` where the schema declares types but no array: use `x` itself.
pub(super) fn unwrap_singleton(
    c: &mut Corrector<'_>,
    value: &mut Value,
    types: &[&str],
    path: &JsonPointer,
) {
    let single = value.as_array().is_some_and(|items| items.len() == 1);
    if !single || types.is_empty() || types.contains(&"array") {
        return;
    }
    let before = std::mem::take(value);
    *value = before[0].clone();
    c.record(Fix::replaced(
        path,
        FixKind::UnwrapSingleton,
        before,
        value.clone(),
    ));
}

/// Return the child if unwrapping alone reaches the declared leaf type.
pub(super) fn matching_singleton<'a>(
    value: &'a Value,
    declared: Option<&Value>,
) -> Option<&'a Value> {
    let declared = declared?;
    let items = value.as_array()?;
    if items.len() != 1
        || match declared {
            Value::String(name) => name == "array",
            Value::Array(names) => names.iter().any(|name| name.as_str() == Some("array")),
            _ => true,
        }
        || !super::matches_leaf_type(declared, &items[0])
    {
        return None;
    }
    Some(&items[0])
}

/// A singleton whose element already matches a non-array leaf type or union
/// needs only the unwrap. Move its child path directly into the audit.
pub(super) fn unwrap_leaf_child(
    c: &mut Corrector<'_>,
    value: &mut Value,
    declared: Option<&Value>,
    path: impl FnOnce() -> JsonPointer,
) -> bool {
    if matching_singleton(value, declared).is_none() {
        return false;
    }
    let before = std::mem::take(value);
    *value = before[0].clone();
    c.record(Fix {
        path: path(),
        kind: FixKind::UnwrapSingleton,
        before: Some(before),
        after: Some(value.clone()),
    });
    true
}

/// Wrap a non-null, non-array value in a singleton; callers check the type policy.
pub(super) fn wrap(c: &mut Corrector<'_>, value: &mut Value, path: JsonPointer) {
    let before = std::mem::take(value);
    *value = Value::Array(vec![before.clone()]);
    c.record(Fix {
        path,
        kind: FixKind::WrapInArray,
        before: Some(before),
        after: Some(value.clone()),
    });
}

pub(super) fn correct<'a>(
    c: &mut Corrector<'a>,
    value: &mut Value,
    schema: &'a Value,
    types: &[&str],
    path: &JsonPointer,
) {
    let should_wrap = types.contains(&"array")
        && !value.is_array()
        && !value.is_null()
        && !has_declared_type(value, types);
    if should_wrap {
        wrap(c, value, path.clone());
    }

    // Tuple-form `items` (an array of schemas) is left to validation.
    let (Some(items), Some(items_schema)) = (value.as_array_mut(), schema.get("items")) else {
        return;
    };
    let Some(items_keywords) = items_schema.as_object() else {
        return;
    };
    // Validation-only keywords cannot make corrections, so no item audit
    // path is needed.
    if super::assertion_only(items_keywords) {
        return;
    }
    // In 2020-12, `items` applies only after this schema object's
    // `prefixItems`. Leave tuple positions to validation, as for older
    // tuple-form `items`, rather than coercing them against the tail schema.
    let prefix_len = if c.draft == jsonschema::Draft::Draft202012 {
        schema
            .get("prefixItems")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    } else {
        0
    };
    let leaf_type = super::shared_leaf_type(items_keywords);
    let enum_only = super::enum_only(items_keywords);
    let typed_string_enum = super::typed_string_enum(items_keywords);
    for (index, item) in items.iter_mut().enumerate().skip(prefix_len) {
        if enum_only || (typed_string_enum && item.is_string()) {
            super::enum_::correct_child(c, item, items_schema, || path.child_index(index));
            continue;
        }
        if unwrap_leaf_child(c, item, leaf_type, || path.child_index(index)) {
            continue;
        }
        if super::scalar::correct_scalar_child(c, item, leaf_type, || path.child_index(index)) {
            continue;
        }
        if super::stringified::correct_container_child(c, item, leaf_type, || {
            path.child_index(index)
        }) {
            continue;
        }
        if leaf_type.is_some_and(|declared| super::matches_leaf_type(declared, item)) {
            continue;
        }
        c.correct(item, items_schema, &path.child_index(index));
    }
}
