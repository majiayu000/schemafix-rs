//! Local `$ref` resolution (`#`, `#/$defs/...`, `#/definitions/...`).
//! Remote references are not resolved.

use std::{borrow::Cow, collections::HashMap};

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
        let mut branches = Branches::default();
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
        // The root fallback also covers existing correction paths through
        // nonstandard schema containers. Bind embedded resources first so
        // their validators are not compiled in a scope that will be discarded.
        branches.fill_root(root);
        Self { roots, branches }
    }

    pub(super) fn draft(&self, schema: &Value) -> Option<Draft> {
        self.roots.get(&address(schema)).copied()
    }

    pub(super) fn reference_base<'a>(&self, root: &'a Value, schema: &Value) -> &'a Value {
        if self.roots.len() > 1
            && let Some(fragment) = local_fragment(schema)
        {
            return containing_resource(root, &fragment, |node| self.draft(node).is_some());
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

/// Decode the URI fragment before interpreting JSON Pointer escapes.
pub(super) fn local_fragment(schema: &Value) -> Option<Cow<'_, str>> {
    let fragment = schema.get("$ref")?.as_str()?.strip_prefix('#')?;
    if !fragment.as_bytes().contains(&b'%') {
        return Some(Cow::Borrowed(fragment));
    }
    let mut bytes = fragment.bytes();
    let mut decoded = Vec::with_capacity(fragment.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            decoded.push((high * 16 + low) as u8);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok().map(Cow::Owned)
}

/// Embedded resources can inherit a non-default dialect from an ancestor.
fn target_in<'a>(root: &'a Value, fragment: &str, draft: Draft) -> Option<&'a Value> {
    if fragment.is_empty() || fragment.starts_with('/') {
        return root.pointer(fragment);
    }
    static_anchor(root, fragment, draft.detect(root))
}

pub(super) fn static_anchor<'a>(root: &'a Value, name: &str, draft: Draft) -> Option<&'a Value> {
    if !draft.is_known_keyword("$anchor") {
        return None;
    }
    // Only visit subschemas, never defaults/examples. A new resource owns
    // its own anchors. Leave ambiguous or dynamic names to the validator.
    let mut found = None;
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if !std::ptr::eq(node, root) && starts_resource(draft, node) {
            continue;
        }
        if draft.is_known_keyword("$dynamicAnchor")
            && node.get("$dynamicAnchor").and_then(Value::as_str) == Some(name)
        {
            return None;
        }
        if node.get("$anchor").and_then(Value::as_str) == Some(name)
            && found.replace(node).is_some()
        {
            return None;
        }
        pending.extend(draft.subresources_of(node));
    }
    found
}

// A pointer such as #/$defs/Row/properties/code can enter Row's resource
// without visiting Row as a correction node. Use the innermost such base.
fn containing_resource<'a>(
    root: &'a Value,
    pointer: &str,
    is_resource: impl Fn(&Value) -> bool,
) -> &'a Value {
    if !pointer.starts_with('/') {
        return root;
    }
    pointer
        .rmatch_indices('/')
        .filter_map(|(i, _)| root.pointer(&pointer[..i]))
        .find(|node| is_resource(node))
        .unwrap_or(root)
}

// A pointer can cross more than one resource in one hop. Walk outermost
// first: a resource without its own $schema inherits the parent's dialect.
fn containing_scope<'a>(
    mut resource: &'a Value,
    pointer: &str,
    mut draft: Draft,
) -> (&'a Value, Draft) {
    let mut node = resource;
    if pointer.starts_with('/') {
        let mut start = 0;
        for (end, _) in pointer.match_indices('/').skip(1) {
            let Some(child) = node.pointer(&pointer[start..end]) else {
                break;
            };
            start = end;
            node = child;
            let inherited = draft.detect(node);
            if starts_resource(inherited, node) {
                resource = node;
                draft = inherited;
            }
        }
    }
    (resource, draft)
}

/// Follow a chain of local `$ref`s to the final schema.
pub(super) fn resolved<'a>(
    root: &'a Value,
    schema: &'a Value,
    draft: Draft,
) -> (&'a Value, &'a Value, Draft) {
    resolve_visiting(root, schema, draft, |_, _| {})
}

/// A required property may declare its default beside a modern $ref, on
/// an intermediate reference, or at its terminal target. Do not choose
/// between distinct annotations; legacy reference siblings are ignored.
pub(super) fn required_default<'a>(
    root: &'a Value,
    schema: &'a Value,
    draft: Draft,
) -> Option<&'a Value> {
    let mut default = None;
    let mut conflict = false;
    let (_, terminal, _) = resolve_visiting(root, schema, draft, |node, dialect| {
        if node.get("$ref").is_some()
            && matches!(dialect, Draft::Draft4 | Draft::Draft6 | Draft::Draft7)
        {
            return;
        }
        if let Some(candidate) = node.get("default") {
            if default.is_some_and(|previous| previous != candidate) {
                conflict = true;
            }
            default = Some(candidate);
        }
    });
    // An unresolved or depth-limited chain may hide another default.
    if conflict || terminal.get("$ref").is_some() {
        return None;
    }
    default
}

fn resolve_visiting<'a>(
    root: &'a Value,
    schema: &'a Value,
    mut draft: Draft,
    mut visit: impl FnMut(&'a Value, Draft),
) -> (&'a Value, &'a Value, Draft) {
    let mut resource = root;
    let mut current = schema;
    for _ in 0..MAX_REF_DEPTH {
        draft = draft.detect(current);
        if starts_resource(draft, current) {
            resource = current;
        }
        visit(current, draft);
        // Decode each hop once for both target and containing-resource lookup.
        let Some(fragment) = local_fragment(current) else {
            return (resource, current, draft);
        };
        match target_in(resource, &fragment, draft) {
            Some(next) => {
                (resource, draft) = containing_scope(resource, &fragment, draft);
                current = next;
            }
            None => return (resource, current, draft),
        }
    }
    // The terminal reached on the last hop has not been visited yet.
    if current.get("$ref").is_none() {
        visit(current, draft.detect(current));
    }
    (resource, current, draft)
}
