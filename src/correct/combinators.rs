//! `oneOf` / `anyOf`: keep a value that already matches a branch, otherwise
//! take the first branch whose corrected value validates.

use std::collections::HashMap;

use serde_json::Value;

use super::{Corrector, refs};
use crate::fix::JsonPointer;

const KEYWORDS: [(&str, bool); 2] = [("anyOf", false), ("oneOf", true)];

/// Validators for every `anyOf`/`oneOf` branch in a schema, compiled once.
/// Keyed by the branch node's address inside the (boxed, never mutated)
/// root schema; `None` marks a branch that cannot be compiled on its own.
pub(crate) struct Branches(HashMap<usize, Option<jsonschema::Validator>>);

impl Branches {
    pub(crate) fn compile(root: &Value) -> Self {
        let mut found = HashMap::new();
        collect(root, root, &mut found);
        Self(found)
    }

    fn get(&self, branch: &Value) -> Option<&jsonschema::Validator> {
        self.0.get(&address(branch))?.as_ref()
    }
}

fn address(node: &Value) -> usize {
    std::ptr::from_ref(node) as usize
}

fn collect(root: &Value, node: &Value, found: &mut HashMap<usize, Option<jsonschema::Validator>>) {
    match node {
        Value::Object(map) => {
            for (keyword, _) in KEYWORDS {
                for branch in map
                    .get(keyword)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    found.insert(address(branch), standalone(root, branch));
                }
            }
            map.values().for_each(|child| collect(root, child, found));
        }
        Value::Array(items) => items.iter().for_each(|child| collect(root, child, found)),
        _ => {}
    }
}

pub(super) fn correct(
    c: &mut Corrector<'_>,
    value: &mut Value,
    schema: &Value,
    path: &JsonPointer,
) {
    for (keyword, exactly_one) in KEYWORDS {
        if let Some(branches) = schema.get(keyword).and_then(Value::as_array) {
            correct_branches(c, value, branches, exactly_one, path);
        }
    }
}

fn correct_branches(
    c: &mut Corrector<'_>,
    value: &mut Value,
    branches: &[Value],
    exactly_one: bool,
    path: &JsonPointer,
) {
    // Most unions have only a few branches. Cache their validators without
    // allocating a list on every value while preserving branch order.
    let mut short = [None; 4];
    let inline = branches.len() <= short.len();
    if inline {
        for (slot, branch) in short.iter_mut().zip(branches) {
            *slot = c.resources.branches.get(branch);
        }
    }
    // Wide unions use borrowed lookups instead of allocating a scratch Vec
    // for each item. Small unions retain their inline lookup cache.
    let validator = |index: usize| {
        if inline {
            short[index]
        } else {
            c.resources.branches.get(&branches[index])
        }
    };
    let checks = || (0..branches.len()).filter_map(validator);
    // Any branch that already accepts the value means there is nothing to fix;
    // several accepting branches of a oneOf is an ambiguity left to validation.
    if checks().any(|check| check.is_valid(value)) {
        return;
    }
    for (index, branch) in branches.iter().enumerate() {
        let Some(check) = validator(index) else {
            continue;
        };
        // This branch already rejected the original. A false schema or
        // constant with only annotations has no correction to try. Enum
        // correction only handles strings.
        if branch == &Value::Bool(false)
            || branch.as_object().is_some_and(|keywords| {
                (keywords.contains_key("const")
                    && keywords
                        .keys()
                        .all(|key| key == "const" || super::is_annotation(key)))
                    || (!value.is_string()
                        && keywords.contains_key("enum")
                        && keywords
                            .keys()
                            .all(|key| key == "enum" || super::is_annotation(key)))
            })
        {
            continue;
        }
        let mut candidate = value.clone();
        let mut trial = c.trial();
        trial.correct(&mut candidate, branch, path);
        if !check.is_valid(&candidate) {
            continue;
        }
        if exactly_one && is_ambiguous(checks().map(|v| v.is_valid(&candidate))) {
            continue;
        }
        *value = candidate;
        for fix in trial.into_fixes() {
            c.record(fix);
        }
        return;
    }
}

impl Branches {
    /// Bind embedded alternatives to the resource that supplies their local
    /// definitions. Never substitute definitions from the enclosing document.
    pub(super) fn bind_resource(&mut self, base: &Value, draft: jsonschema::Draft, node: &Value) {
        for (key, _) in KEYWORDS {
            if let Some(branches) = node.get(key).and_then(Value::as_array) {
                for branch in branches {
                    self.0
                        .insert(address(branch), standalone_in(base, draft, branch));
                }
            }
        }
    }
}

/// Compile a branch as a standalone schema, carrying the root's dialect and
/// local definitions so `#/$defs/...` references still resolve.
fn standalone(root: &Value, branch: &Value) -> Option<jsonschema::Validator> {
    standalone_in(root, jsonschema::Draft::default().detect(root), branch)
}

fn standalone_in(
    root: &Value,
    draft: jsonschema::Draft,
    branch: &Value,
) -> Option<jsonschema::Validator> {
    let (root, resolved, draft) = refs::resolved(root, branch, draft);
    let mut schema = resolved.clone();
    if let (Some(object), Some(root_object)) = (schema.as_object_mut(), root.as_object()) {
        for key in ["$schema", "$defs", "definitions"] {
            if let Some(shared) = root_object.get(key) {
                object.entry(key).or_insert_with(|| shared.clone());
            }
        }
    }
    // A resource without $schema still inherits its enclosing dialect.
    if draft != jsonschema::Draft::default() && schema.get("$schema").is_none() {
        return jsonschema::options().with_draft(draft).build(&schema).ok();
    }
    jsonschema::validator_for(&schema).ok()
}

// The candidate already passed its own branch, so only a second match can
// disqualify it. Stop once ambiguity is established.
fn is_ambiguous(matches: impl Iterator<Item = bool>) -> bool {
    matches.filter(|matched| *matched).nth(1).is_some()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::is_ambiguous;

    #[test]
    fn ambiguity_stops_checking_after_second_match() {
        let visits = Cell::new(0);
        let matches = [true, false, true, false, true]
            .into_iter()
            .inspect(|_| visits.set(visits.get() + 1));
        assert!(is_ambiguous(matches));
        assert_eq!(visits.get(), 3);
        assert!(!is_ambiguous([false, true, false].into_iter()));
    }
}
