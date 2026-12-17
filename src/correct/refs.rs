//! Local `$ref` resolution (`#`, `#/$defs/...`, `#/definitions/...`).
//! Remote references are not resolved.

use std::collections::HashMap;

use jsonschema::Draft;
use serde_json::Value;

use super::{MAX_REF_DEPTH, combinators::Branches};

/// A local fragment starts at the nearest resource, not necessarily the
/// document root. As with Branches, addresses refer to the boxed schema.
pub(crate) struct Resources {
    roots: HashMap<usize, Draft>,
    pub(super) branches: Branches,
}

impl Resources {
    pub(crate) fn compile(root: &Value) -> Self {
        let mut roots = HashMap::new();
        let mut branches = Branches::compile(root);
        let mut pending = vec![(Draft::default(), root, root)];
        while let Some((draft, parent, node)) = pending.pop() {
            let draft = draft.detect(node);
            let base = if std::ptr::eq(root, node) || starts_resource(draft, node) {
                roots.insert(address(node), draft);
                node
            } else {
                parent
            };
            if !std::ptr::eq(base, root) {
                branches.bind_resource(base, draft, node);
            }
            // Only visit actual schemas, not literal defaults or examples.
            pending.extend(
                draft
                    .subresources_of(node)
                    .map(|child| (draft, base, child)),
            );
        }
        Self { roots, branches }
    }

    pub(super) fn draft(&self, schema: &Value) -> Option<Draft> {
        self.roots.get(&address(schema)).copied()
    }

    pub(super) fn reference_base<'a>(&self, root: &'a Value, schema: &Value) -> &'a Value {
        if self.roots.len() > 1 {
            return containing_resource(root, schema, |node| self.draft(node).is_some());
        }
        root
    }
}

fn address(node: &Value) -> usize {
    std::ptr::from_ref(node) as usize
}

fn starts_resource(draft: Draft, node: &Value) -> bool {
    // Draft 4 uses id; legacy fragment-only names and $ref siblings
    // are not resource boundaries. Delegate those rules to the validator.
    draft
        .create_resource_ref(node)
        .id()
        .is_some_and(|id| !id.is_empty())
}

/// The schema a local `$ref` points to, if `schema` has one.
pub(super) fn target<'a>(root: &'a Value, schema: &Value) -> Option<&'a Value> {
    let reference = schema.get("$ref")?.as_str()?;
    let pointer = reference.strip_prefix('#')?;
    if pointer.is_empty() {
        return Some(root);
    }
    root.pointer(pointer)
}

// A pointer such as #/$defs/Row/properties/code can enter Row's resource
// without visiting Row as a correction node. Use the innermost such base.
fn containing_resource<'a>(
    root: &'a Value,
    schema: &Value,
    is_resource: impl Fn(&Value) -> bool,
) -> &'a Value {
    let Some(pointer) = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|s| s.strip_prefix('#'))
    else {
        return root;
    };
    pointer
        .rmatch_indices('/')
        .filter_map(|(i, _)| root.pointer(&pointer[..i]))
        .find(|node| is_resource(node))
        .unwrap_or(root)
}

/// Follow a chain of local `$ref`s to the final schema.
pub(super) fn resolved<'a>(
    root: &'a Value,
    schema: &'a Value,
    mut draft: Draft,
) -> (&'a Value, &'a Value, Draft) {
    let mut resource = root;
    let mut current = schema;
    for _ in 0..MAX_REF_DEPTH {
        draft = draft.detect(current);
        if starts_resource(draft, current) {
            resource = current;
        }
        match target(resource, current) {
            Some(next) => {
                resource = containing_resource(resource, current, |node| {
                    starts_resource(draft.detect(node), node)
                });
                draft = draft.detect(resource);
                current = next;
            }
            None => break,
        }
    }
    (resource, current, draft)
}
