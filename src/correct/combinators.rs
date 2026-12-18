//! `oneOf` / `anyOf`: keep a value that already matches a branch, otherwise
//! take the first branch whose corrected value validates.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{Corrector, refs};
use crate::fix::JsonPointer;

const KEYWORDS: [(&str, bool); 2] = [("anyOf", false), ("oneOf", true)];

/// Validators for `anyOf`/`oneOf` branches reachable by correction, compiled once.
/// Keyed by the branch node's address inside the (boxed, never mutated)
/// root schema; `None` marks a branch that cannot be compiled on its own.
pub(crate) struct Branches(HashMap<usize, Option<jsonschema::Validator>>);

impl Branches {
    pub(crate) fn compile(root: &Value) -> Self {
        let mut found = HashMap::new();
        // Mirror Corrector's schema edges. Literal examples, enum members and
        // defaults can themselves contain keys named "anyOf" or "oneOf".
        let mut pending = vec![root];
        let mut visited = HashSet::new();
        while let Some(node) = pending.pop() {
            if !node.is_object() || !visited.insert(address(node)) {
                continue;
            }
            // Follow even pointers outside $defs. Shared and recursive targets
            // need only be visited once.
            pending.extend(refs::target(root, node));
            if let Some(properties) = node.get("properties").and_then(Value::as_object) {
                pending.extend(properties.values());
            }
            pending.extend(node.get("items"));
            if let Some(all) = node.get("allOf").and_then(Value::as_array) {
                pending.extend(all);
            }
            for (keyword, _) in KEYWORDS {
                if let Some(branches) = node.get(keyword).and_then(Value::as_array) {
                    for branch in branches {
                        found.insert(address(branch), standalone(root, branch));
                        pending.push(branch);
                    }
                }
            }
        }
        Self(found)
    }

    fn get(&self, branch: &Value) -> Option<&jsonschema::Validator> {
        self.0.get(&address(branch))?.as_ref()
    }
}

fn address(node: &Value) -> usize {
    std::ptr::from_ref(node) as usize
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
    let checks: Vec<_> = branches
        .iter()
        .map(|branch| c.resources.branches.get(branch))
        .collect();
    // Any branch that already accepts the value means there is nothing to fix;
    // several accepting branches of a oneOf is an ambiguity left to validation.
    if checks.iter().flatten().any(|check| check.is_valid(value)) {
        return;
    }
    for (branch, check) in branches.iter().zip(&checks) {
        let Some(check) = check else {
            continue;
        };
        let mut candidate = value.clone();
        let mut trial = c.trial();
        trial.correct(&mut candidate, branch, path);
        if !check.is_valid(&candidate) {
            continue;
        }
        if exactly_one
            && checks
                .iter()
                .flatten()
                .filter(|v| v.is_valid(&candidate))
                .count()
                != 1
        {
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

#[cfg(test)]
mod tests {
    use super::Branches;
    use crate::{Fixer, Outcome};
    use serde_json::json;

    #[test]
    fn literal_data_is_not_compiled_as_alternative_schemas() {
        let schema = json!({
            "examples": [{"anyOf": [true, false]}],
            "default": {"oneOf": [{"type": "number"}]},
            "properties": {
                "examples": {"anyOf": [{"type": "integer"}, {"type": "null"}]},
                "value": {"enum": [{"oneOf": [123, 456]}]}
            }
        });
        assert_eq!(Branches::compile(&schema).0.len(), 2);
        let result = Fixer::new(&schema).unwrap().fix(r#"{"examples":"42"}"#);
        assert!(matches!(result, Outcome::Fixed { value, .. } if value == json!({"examples":42})));
    }

    #[test]
    fn nested_branches_remain_reachable_through_local_references() {
        let schema = json!({
            "components": {"row": {"oneOf": [
                {"type": "boolean"}, {"type": "integer"}
            ]}},
            "properties": {
                "rows": {"allOf": [{"items": {"$ref": "#/components/row"}}]},
                "first": {"$ref": "#/components/row"},
                "child": {"$ref": "#"}
            }
        });
        assert_eq!(Branches::compile(&schema).0.len(), 2);
        let result = Fixer::new(&schema)
            .unwrap()
            .fix(r#"{"rows":["1"],"first":"TRUE","child":{"first":"2"}}"#);
        assert!(matches!(result, Outcome::Fixed { value, .. }
            if value == json!({"rows":[1],"first":true,"child":{"first":2}})));
    }
}
