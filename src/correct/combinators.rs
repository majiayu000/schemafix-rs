//! `oneOf` / `anyOf`: keep a value that already matches a branch, otherwise
//! take the first branch whose corrected value validates.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use super::{Corrector, refs};
use crate::fix::{Fix, FixKind, JsonPointer};

const KEYWORDS: [(&str, bool); 2] = [("anyOf", false), ("oneOf", true)];

/// Validators for every `anyOf`/`oneOf` branch in a schema, compiled once.
/// Keyed by the branch node's address inside the (boxed, never mutated)
/// root schema; `None` marks a branch that cannot be compiled on its own.
#[derive(Default)]
pub(crate) struct Branches(HashMap<usize, Option<jsonschema::Validator>>);

impl Branches {
    /// Fill the root-scope fallback after embedded-resource bindings. A
    /// bound entry (even an unavailable validator) already has its final scope.
    pub(super) fn fill_root(&mut self, root: &Value) {
        collect(root, root, &mut self.0);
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
                    found
                        .entry(address(branch))
                        .or_insert_with(|| standalone(root, branch));
                }
            }
            map.values().for_each(|child| collect(root, child, found));
        }
        Value::Array(items) => items.iter().for_each(|child| collect(root, child, found)),
        _ => {}
    }
}

pub(super) fn correct<'a>(
    c: &mut Corrector<'a>,
    value: &mut Value,
    schema: &'a Value,
    path: &JsonPointer,
) {
    for (keyword, exactly_one) in KEYWORDS {
        if let Some(branches) = schema.get(keyword).and_then(Value::as_array) {
            correct_branches(c, value, branches, exactly_one, path);
        }
    }
}

fn correct_branches<'a>(
    c: &mut Corrector<'a>,
    value: &mut Value,
    branches: &'a [Value],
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
        // This branch already rejected the original. False and assertion-only
        // schemas cannot correct it, nor can leaf schemas whose type already
        // matches. Enum-only schemas can be checked before
        // cloning the value, since a unique case match is their only change.
        // A leaf can only change an array by unwrapping a singleton.
        // Branches with item corrections still need the full trial.
        // Objects cannot be coerced into a scalar-only leaf; only array
        // wrapping or object-driving keywords could alter these values.
        if branch == &Value::Bool(false)
            || branch.as_object().is_some_and(|keywords| {
                validation_only_branch(keywords)
                    || super::leaf_type(keywords).is_some_and(|declared| {
                        super::matches_leaf_type(declared, value)
                            || is_nonconvertible_flag_text(declared, value)
                            || value.as_array().is_some_and(|items| items.len() != 1)
                            || (value.is_object()
                                && matches!(
                                    declared.as_str(),
                                    Some("null" | "boolean" | "integer" | "number" | "string")
                                ))
                    })
            })
        {
            continue;
        }
        // A string already satisfies an explicit string type. In a branch
        // with only enum and assertion/annotation siblings, the same
        // unique case match is the only possible correction. Validate the
        // corrected candidate against all assertions before committing.
        if branch.as_object().is_some_and(|keywords| {
            super::enum_only(keywords) || (value.is_string() && super::typed_string_enum(keywords))
        }) {
            let Some(corrected) = super::enum_::matching_enum_string(value, branch) else {
                continue;
            };
            let candidate = Value::String(corrected.to_owned());
            if !check.is_valid(&candidate)
                || (exactly_one
                    && has_competing_match(branches.len(), index, |other| {
                        validator(other).is_some_and(|v| v.is_valid(&candidate))
                    }))
            {
                continue;
            }
            // Once the branch is accepted, move the original into the audit
            // record instead of cloning it for a speculative correction.
            let before = std::mem::replace(value, candidate);
            c.record(Fix::replaced(
                path,
                FixKind::EnumCase,
                before,
                value.clone(),
            ));
            return;
        }
        let mut candidate = value.clone();
        let mut trial = c.trial();
        trial.correct(&mut candidate, branch, path);
        let mut fixes = trial.into_fixes();
        // The original branch check already rejected this value. A trial
        // with no recorded correction cannot change that result.
        if fixes.is_empty() || !check.is_valid(&candidate) {
            continue;
        }
        if exactly_one
            && has_competing_match(branches.len(), index, |other| {
                validator(other).is_some_and(|v| v.is_valid(&candidate))
            })
        {
            continue;
        }
        *value = candidate;
        // An accepted first trial already owns the complete audit. Move
        // that buffer rather than growing a second vector while it is live.
        if c.fixes.is_empty() {
            c.fixes = fixes;
        } else {
            // Reserve once for the capacity sequential pushes would have
            // reached. Reserving only the final length could force an early
            // reallocation if a later sibling adds another correction.
            let capacity = c.fixes.capacity();
            let desired = c.fixes.len().checked_add(fixes.len()).and_then(|needed| {
                let mut target = capacity;
                while target < needed {
                    target = target.checked_mul(2)?;
                }
                (target <= isize::MAX as usize / std::mem::size_of::<Fix>()).then_some(target)
            });
            if let Some(target) = desired {
                c.fixes.reserve_exact(target - c.fixes.len());
                c.fixes.append(&mut fixes);
            } else {
                // Let ordinary Vec growth handle capacity overflow.
                for fix in fixes {
                    c.record(fix);
                }
            }
        }
        return;
    }
}

/// A long string cannot equal any of the scalar spellings "true",
/// "false" or "null" accepted by the corrector. Avoid copying its entire
/// payload when a leaf accepts only booleans and/or null.
fn is_nonconvertible_flag_text(declared: &Value, value: &Value) -> bool {
    if !value.as_str().is_some_and(|text| text.len() > 5) {
        return false;
    }
    match declared {
        Value::String(name) => matches!(name.as_str(), "boolean" | "null"),
        Value::Array(names) => names
            .iter()
            .all(|name| matches!(name.as_str(), Some("boolean" | "null"))),
        _ => false,
    }
}

/// These keywords assert constraints but do not drive any correction. A
/// rejected branch containing only these and annotations cannot benefit
/// from a speculative value clone. Unknown keywords and resource/ref
/// declarations retain the ordinary correction path.
fn validation_only_branch(keywords: &serde_json::Map<String, Value>) -> bool {
    keywords
        .keys()
        .all(|keyword| super::is_validation_only_keyword(keyword))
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
    // A direct alternative without its own resource identifier can declare
    // definitions that are not at the resource root. Cloning it to a
    // standalone schema would change the meaning of a local pointer. For
    // this case, validate the original branch in its original resource.
    if let Some(validator) = scoped_direct_branch(root, draft, branch) {
        return Some(validator);
    }
    // A modern reference applies alongside its sibling assertions. For
    // definitions-based local references, the standalone branch can keep
    // the reference and its siblings because the definitions are copied
    // below. Resolving to the terminal target would discard constraints.
    // Detect the decoded fragment, just as correction does: percent-encoded
    // definition keyword or separator bytes do not change reference scope.
    let local_definitions_ref = refs::local_fragment(branch).is_some_and(|fragment| {
        fragment.starts_with("/$defs/") || fragment.starts_with("/definitions/")
    });
    let (root, resolved, draft) = if matches!(
        draft.detect(branch),
        jsonschema::Draft::Draft201909 | jsonschema::Draft::Draft202012
    ) && local_definitions_ref
        && branch.get("$id").is_none()
    {
        (root, branch, draft.detect(branch))
    } else {
        refs::resolved(root, branch, draft)
    };
    // The validator borrows its input during compilation. Only copy the
    // branch when a missing dialect or definitions map must be inserted.
    let mut schema = Cow::Borrowed(resolved);
    if resolved.is_object() {
        for key in ["$schema", "$defs", "definitions"] {
            if let Some(shared) = root.get(key)
                && resolved.get(key).is_none()
            {
                schema.to_mut()[key] = shared.clone();
            }
        }
    }
    // A resource without $schema still inherits its enclosing dialect.
    if draft != jsonschema::Draft::default() && schema.get("$schema").is_none() {
        return jsonschema::options().with_draft(draft).build(&schema).ok();
    }
    jsonschema::validator_for(&schema).ok()
}

/// Preserve root definition pointers when a direct branch has its own
/// definitions but does not introduce a new resource. Other branch shapes
/// retain the existing standalone fallback.
fn scoped_direct_branch(
    root: &Value,
    draft: jsonschema::Draft,
    branch: &Value,
) -> Option<jsonschema::Validator> {
    if draft.create_resource_ref(branch).id().is_some()
        || !["$defs", "definitions"]
            .iter()
            .any(|key| root.get(key).is_some() && branch.get(key).is_some())
    {
        return None;
    }
    let (keyword, position) = KEYWORDS.iter().find_map(|(key, _)| {
        let position = root
            .get(key)?
            .as_array()?
            .iter()
            .position(|node| std::ptr::eq(node, branch))?;
        Some((*key, position))
    })?;
    let registry = jsonschema::Registry::new()
        .draft(draft)
        .add("json-schema:///", root)
        .ok()?
        .prepare()
        .ok()?;
    let wrapper = serde_json::json!({"$ref": format!("json-schema:///#/{keyword}/{position}")});
    jsonschema::options()
        .with_draft(draft)
        .with_base_uri("json-schema:///schemafix-alternative")
        .with_registry(&registry)
        .offline()
        .build(&wrapper)
        .ok()
}

// The candidate already passed its own branch. Exclude that branch
// before checking for a second match, and stop as soon as one is found.
fn has_competing_match(count: usize, selected: usize, matches: impl FnMut(usize) -> bool) -> bool {
    (0..count).filter(|&index| index != selected).any(matches)
}

#[cfg(test)]
mod tests {
    use super::has_competing_match;

    #[test]
    fn root_fallback_keeps_even_unavailable_bound_validators() {
        use super::{Branches, address};
        use serde_json::json;

        let schema = json!({"anyOf": [{"type":"integer"}, {"type":"null"}]});
        let bound = &schema["anyOf"][0];
        let missing = &schema["anyOf"][1];
        let mut branches = Branches::default();
        // A scope-specific compile failure must not turn into a root-scope
        // success. This entry has already reached its final state.
        branches.0.insert(address(bound), None);
        branches.fill_root(&schema);
        assert!(matches!(branches.0.get(&address(bound)), Some(None)));
        assert!(branches.get(missing).unwrap().is_valid(&json!(null)));
    }

    #[test]
    fn one_of_does_not_recheck_the_branch_that_accepted_the_candidate() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        use serde_json::json;

        use super::{Corrector, JsonPointer, address};
        use crate::{FixKind, FixOptions, correct::Resources};

        // Cover both inline and wide validator lookup, with the selected
        // branch not always first. Only that branch can accept the candidate.
        for (count, selected) in [(3, 0), (3, 1), (6, 5)] {
            let mut branches = vec![json!(false); count];
            branches[selected] = json!({"type": "string", "format": "counted"});
            let schema = json!({"oneOf": branches});
            let mut resources = Resources::compile(&schema);
            let selected_branch = &schema["oneOf"][selected];
            let calls = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&calls);
            resources.branches.0.insert(
                address(selected_branch),
                Some(
                    jsonschema::options()
                        .with_format("counted", move |text| {
                            counter.fetch_add(1, Ordering::Relaxed);
                            text == "42"
                        })
                        .should_validate_formats(true)
                        .build(selected_branch)
                        .unwrap(),
                ),
            );
            let opts = FixOptions::default();
            let mut corrector = Corrector::new(&schema, &opts, &resources);
            let mut value = json!(42);
            corrector.correct(&mut value, &schema, &JsonPointer::root());
            assert_eq!(value, json!("42"));
            let fixes = corrector.into_fixes();
            assert_eq!(fixes.len(), 1);
            assert_eq!(fixes[0].kind, FixKind::NumberToString);
            assert_eq!(fixes[0].before, Some(json!(42)));
            assert_eq!(fixes[0].after, Some(json!("42")));
            assert_eq!(
                calls.load(Ordering::Relaxed),
                1,
                "selected branch redundantly validated its corrected string"
            );
        }
    }

    #[test]
    fn unchanged_rejected_branches_are_not_validated_twice() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        use serde_json::json;

        use super::{Corrector, JsonPointer, address};
        use crate::{FixKind, FixOptions, correct::Resources};

        // The first object branch rejects the original and cannot correct its
        // label. The second can correct a different property and validates.
        // Cover both inline and wide validator lookup for anyOf and oneOf.
        let mut counts = Vec::new();
        for keyword in ["anyOf", "oneOf"] {
            for count in [2, 6] {
                let mut branches = vec![json!(false); count];
                branches[0] = json!({"type":"object","properties":{"label":{"format":"counted"}}});
                branches[count - 1] =
                    json!({"type":"object","properties":{"flag":{"type":"boolean"}}});
                let schema = json!({(keyword):branches});
                let mut resources = Resources::compile(&schema);
                let unchanged_branch = &schema[keyword][0];
                let calls_original = Arc::new(AtomicUsize::new(0));
                let original = Arc::clone(&calls_original);
                // Track this branch with a deterministic format validator.
                // The string remains the same, even in the corrected object,
                // so the counter must include the oneOf ambiguity check.
                resources.branches.0.insert(
                    address(unchanged_branch),
                    Some(
                        jsonschema::options()
                            .with_format("counted", move |_| {
                                original.fetch_add(1, Ordering::Relaxed);
                                false
                            })
                            .should_validate_formats(true)
                            .build(unchanged_branch)
                            .unwrap(),
                    ),
                );
                let opts = FixOptions::default();
                let mut corrector = Corrector::new(&schema, &opts, &resources);
                let mut value = json!({"label":"invalid","flag":"TRUE"});
                corrector.correct(&mut value, &schema, &JsonPointer::root());
                assert_eq!(value, json!({"label":"invalid","flag":true}));
                let fixes = corrector.into_fixes();
                assert_eq!(fixes.len(), 1);
                assert_eq!(fixes[0].kind, FixKind::StringToBoolean);
                assert_eq!(fixes[0].path.as_str(), "/flag");
                assert_eq!(fixes[0].before, Some(json!("TRUE")));
                assert_eq!(fixes[0].after, Some(json!(true)));
                counts.push(calls_original.load(Ordering::Relaxed));
            }
        }
        assert_eq!(counts, [1, 1, 2, 2], "unchanged branch check counts");
    }

    #[test]
    fn ambiguity_stops_checking_at_the_first_other_match() {
        let mut visits = Vec::new();
        let matches = [true, false, true, false, true];
        assert!(has_competing_match(matches.len(), 0, |index| {
            visits.push(index);
            matches[index]
        }));
        assert_eq!(visits, [1, 2]);
        // A competing earlier branch must also disqualify a later candidate.
        assert!(has_competing_match(matches.len(), 4, |index| matches[index]));
        assert!(!has_competing_match(3, 1, |index| [false, true, false][index]));
    }
}
