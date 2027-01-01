//! Schema-guided corrections. Every correction is conservative: when the
//! schema allows more than one interpretation the value is left unchanged and
//! final validation reports it.

mod array;
mod combinators;
mod enum_;
mod object;
pub(crate) mod prefix;
mod refs;
mod scalar;
mod stringified;

pub(crate) use refs::Resources;

use std::collections::HashMap;

use serde_json::Value;

use crate::fix::{Fix, JsonPointer};
use crate::fixer::FixOptions;

/// Maximum number of `$ref` / `allOf` hops followed without descending into the value.
const MAX_REF_DEPTH: usize = 32;

// Include the resource root: one schema pointer can be visited from more than
// one resource during reference descent.
type ScopedKey = (usize, usize);
type ReferenceCache<'a> = HashMap<ScopedKey, Option<(&'a Value, &'a Value)>>;

pub(crate) struct Corrector<'a> {
    root: &'a Value,
    opts: &'a FixOptions,
    resources: &'a Resources,
    draft: jsonschema::Draft,
    reference_cache: ReferenceCache<'a>,
    default_cache: HashMap<ScopedKey, Option<&'a Value>>,
    conjunctive_cache: HashMap<usize, Vec<(&'a str, &'a Value)>>,
    fixes: Vec<Fix>,
}

impl<'a> Corrector<'a> {
    pub(crate) fn new(root: &'a Value, opts: &'a FixOptions, resources: &'a Resources) -> Self {
        Self {
            root,
            opts,
            resources,
            draft: resources.draft(root).expect("compiled schema resource"),
            reference_cache: HashMap::new(),
            default_cache: HashMap::new(),
            conjunctive_cache: HashMap::new(),
            fixes: Vec::new(),
        }
    }

    /// Continue recording into the parsing audit buffer on committed descent.
    pub(crate) fn with_fixes(mut self, fixes: Vec<Fix>) -> Self {
        self.fixes = fixes;
        self
    }

    pub(crate) fn into_fixes(self) -> Vec<Fix> {
        self.fixes
    }

    pub(crate) fn correct(&mut self, value: &mut Value, schema: &'a Value, path: &JsonPointer) {
        self.correct_at_depth(value, schema, path, 0, self.root);
    }

    fn correct_at_depth(
        &mut self,
        value: &mut Value,
        schema: &'a Value,
        path: &JsonPointer,
        ref_depth: usize,
        base: &'a Value,
    ) {
        let resource = if self.resources.draft(schema).is_some() {
            schema
        } else {
            base
        };
        if !std::ptr::eq(self.root, resource) {
            // Limit the new base to this subtree, including trials and
            // required defaults. Keep the same reference depth budget.
            let mut nested = Corrector::new(resource, self.opts, self.resources);
            // This descent is committed, unlike a combinator trial. Move the
            // existing audit buffer into its scoped corrector and back.
            // Cache entries are keyed by resource as well as schema, so
            // reuse these too across repeated committed resource visits.
            nested.fixes = std::mem::take(&mut self.fixes);
            nested.reference_cache = std::mem::take(&mut self.reference_cache);
            nested.default_cache = std::mem::take(&mut self.default_cache);
            nested.conjunctive_cache = std::mem::take(&mut self.conjunctive_cache);
            nested.correct_at_depth(value, schema, path, ref_depth, resource);
            self.reference_cache = nested.reference_cache;
            self.default_cache = nested.default_cache;
            self.conjunctive_cache = nested.conjunctive_cache;
            self.fixes = nested.fixes;
            return;
        }
        if ref_depth < MAX_REF_DEPTH
            && let Some((target, base)) = self.reference_target(schema)
        {
            self.correct_at_depth(value, target, path, ref_depth + 1, base);
        }
        // Match validation semantics in drafts where a reference replaces
        // its schema object instead of applying alongside other keywords.
        if matches!(
            self.draft,
            jsonschema::Draft::Draft4 | jsonschema::Draft::Draft6 | jsonschema::Draft::Draft7
        ) && schema.get("$ref").is_some()
        {
            return;
        }
        // Avoid allocating a type list on each visit for ordinary unions.
        // JSON Schema defines seven distinct named types.
        let mut short = [""; 7];
        let multiple;
        let types: &[&str] = match schema.get("type") {
            Some(Value::String(name)) => &[name.as_str()],
            Some(Value::Array(names)) if names.len() <= short.len() => {
                let mut count = 0;
                for name in names.iter().filter_map(Value::as_str) {
                    short[count] = name;
                    count += 1;
                }
                &short[..count]
            }
            Some(Value::Array(names)) => {
                multiple = names.iter().filter_map(Value::as_str).collect::<Vec<_>>();
                &multiple
            }
            _ => &[],
        };
        array::unwrap_singleton(self, value, types, path);
        stringified::correct(self, value, types, path);
        scalar::correct(self, value, types, path);
        array::correct(self, value, schema, types, path);
        object::correct(self, value, schema, path);
        enum_::correct(self, value, schema, path);
        combinators::correct(self, value, schema, path);
        // allOf: every subschema applies, so apply each one's corrections in turn.
        if let Some(subschemas) = schema.get("allOf").and_then(Value::as_array)
            && ref_depth < MAX_REF_DEPTH
        {
            for subschema in subschemas {
                self.correct_at_depth(value, subschema, path, ref_depth + 1, self.root);
            }
        }
    }

    fn reference_target(&mut self, schema: &Value) -> Option<(&'a Value, &'a Value)> {
        let raw = schema.get("$ref")?.as_str()?.strip_prefix('#')?;
        if raw.is_empty() {
            return Some((self.root, self.root));
        }
        // Pointer lookup can allocate while unescaping tokens, encoded
        // fragments allocate on decoding, and named lookup walks the resource.
        // Reuse the result when this schema visits repeated items.
        *self
            .reference_cache
            .entry((
                std::ptr::from_ref(self.root) as usize,
                std::ptr::from_ref(schema) as usize,
            ))
            .or_insert_with(|| {
                let target = if !raw.as_bytes().contains(&b'%') && raw.starts_with('/') {
                    self.root.pointer(raw)
                } else {
                    let fragment = refs::local_fragment(schema)?;
                    if fragment.is_empty() || fragment.starts_with('/') {
                        self.root.pointer(&fragment)
                    } else {
                        refs::static_anchor(self.root, &fragment, self.draft)
                    }
                }?;
                // The resource containing a resolved target is also stable
                // for this scoped corrector. Cache it with the target instead
                // of decoding and walking the pointer again on each visit.
                let base = self.resources.reference_base(self.root, schema);
                Some((target, base))
            })
    }

    fn required_default(&mut self, schema: &'a Value) -> Option<&'a Value> {
        if schema.get("$ref").is_none() {
            return schema.get("default");
        }
        // The schema is immutable and defaults depend on this resource's
        // dialect and base, not on the current instance. Cache both successful
        // and unsuccessful reference chains for repeated missing properties.
        *self
            .default_cache
            .entry((
                std::ptr::from_ref(self.root) as usize,
                std::ptr::from_ref(schema) as usize,
            ))
            .or_insert_with(|| refs::required_default(self.root, schema, self.draft))
    }

    fn record(&mut self, fix: Fix) {
        self.fixes.push(fix);
    }

    /// Trials share only immutable schema lookups, not changes to the instance
    /// or its audit. Restore the caller's audit even for a rejected candidate.
    fn trial(&mut self, candidate: &mut Value, branch: &'a Value, path: &JsonPointer) -> Vec<Fix> {
        let committed = std::mem::take(&mut self.fixes);
        self.correct(candidate, branch, path);
        std::mem::replace(&mut self.fixes, committed)
    }
}

/// Whether `value` already has one of the declared JSON types.
fn has_declared_type(value: &Value, types: &[&str]) -> bool {
    types.iter().any(|name| match *name {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "number" => value.is_number(),
        // Use the validator's number semantics, including retained exact decimals.
        "integer" => value
            .as_number()
            .is_some_and(jsonschema::json::JsonNumber::is_integer),
        _ => false,
    })
}

/// Assertion-only schemas cannot make corrections. Keep schema resources
/// and unknown keywords on the regular correction path.
fn assertion_only(keywords: &serde_json::Map<String, Value>) -> bool {
    keywords
        .keys()
        .all(|keyword| is_validation_only_keyword(keyword))
}

/// Enum schemas with only validation or annotation siblings can only
/// correct strings through case matching.
fn enum_only(keywords: &serde_json::Map<String, Value>) -> bool {
    keywords.contains_key("enum")
        && keywords
            .keys()
            .all(|key| key == "enum" || is_validation_only_keyword(key))
}

/// A type union containing string also leaves input strings intact: it
/// cannot parse, coerce or wrap them. Only enum case matching remains
/// when all other siblings are validation-only or annotations.
fn typed_string_enum(keywords: &serde_json::Map<String, Value>) -> bool {
    keywords.contains_key("enum")
        && match keywords.get("type") {
            Some(Value::String(name)) => name == "string",
            Some(Value::Array(names)) => names.iter().any(|name| name == "string"),
            _ => false,
        }
        && keywords
            .keys()
            .all(|key| key == "type" || key == "enum" || is_validation_only_keyword(key))
}

/// A declared type or union with no other correction-driving keywords.
fn leaf_type(keywords: &serde_json::Map<String, Value>) -> Option<&Value> {
    let declared = keywords.get("type")?;
    keywords
        .keys()
        .all(|key| key == "type" || is_validation_only_keyword(key))
        .then_some(declared)
}

/// For shared items and additionalProperties schemas, check the enum
/// once per collection, not once per child. Without string choices it
/// cannot drive case correction; final validation still checks membership.
fn shared_leaf_type(keywords: &serde_json::Map<String, Value>) -> Option<&Value> {
    let Some(choices) = keywords.get("enum") else {
        return leaf_type(keywords);
    };
    let declared = keywords.get("type")?;
    (keywords
        .keys()
        .all(|key| key == "type" || key == "enum" || is_validation_only_keyword(key))
        && !choices.as_array()?.iter().any(Value::is_string))
    .then_some(declared)
}

fn matches_leaf_type(declared: &Value, value: &Value) -> bool {
    match declared {
        Value::String(name) => has_declared_type(value, &[name]),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .any(|name| has_declared_type(value, &[name])),
        _ => false,
    }
}

// These keywords cannot drive corrections on their own. Keep items,
// properties and additionalProperties on the normal path: they can still
// drive corrections alongside prefixItems or patternProperties.
fn is_validation_only_keyword(keyword: &str) -> bool {
    matches!(
        keyword,
        "const"
            | "not"
            | "if"
            | "then"
            | "else"
            | "prefixItems"
            | "patternProperties"
            | "dependentSchemas"
            | "format"
            | "pattern"
            | "minLength"
            | "maxLength"
            | "minimum"
            | "maximum"
            | "exclusiveMinimum"
            | "exclusiveMaximum"
            | "multipleOf"
            | "minItems"
            | "maxItems"
            | "uniqueItems"
            | "minProperties"
            | "maxProperties"
    ) || is_annotation(keyword)
}

fn is_annotation(keyword: &str) -> bool {
    matches!(
        keyword,
        "title" | "description" | "default" | "examples" | "deprecated" | "readOnly" | "writeOnly"
    )
}
