use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! { static COUNT: Cell<Option<usize>> = const { Cell::new(None) }; }
#[global_allocator]
static ALLOC: Measure = Measure;
fn count() {
    let _ = COUNT.try_with(|c| {
        if let Some(n) = c.get() {
            c.set(Some(n + 1));
        }
    });
}
unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(p, layout, size) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}

fn measured(fixer: &Fixer, raw: &str) -> (Outcome, usize) {
    COUNT.with(|c| c.set(Some(0)));
    let result = fixer.fix(raw);
    let allocations = COUNT.with(|c| c.replace(None).unwrap());
    (result, allocations)
}

#[test]
fn unwrap_leaf_children_eliminates_redundant_pointer_allocation() {
    let raw = json!({"x/~": vec![[true]; 1024]}).to_string();
    let leaf = Fixer::new(&json!({"properties":{"x/~":{"items":{"type":"boolean"}}}})).unwrap();
    let traversal =
        Fixer::new(&json!({"properties":{"x/~":{"items":{"type":"boolean","allOf":[{}]}}}}))
            .unwrap();
    let (out, a) = measured(&leaf, &raw);
    let (control, b) = measured(&traversal, &raw);
    assert_eq!(format!("{out:?}"), format!("{control:?}"));
    assert_eq!(out.value(), Some(&json!({"x/~":vec![true;1024]})));
    assert_eq!(out.fixes().len(), 1024);
    for (i, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/x~1~0/{i}"));
        assert_eq!(fix.kind, FixKind::UnwrapSingleton);
        assert_eq!(fix.before, Some(json!([true])));
        assert_eq!(fix.after, Some(json!(true)));
    }
    eprintln!("singleton leaf: {a}, traversal {b}");
    assert!(a + 1000 <= b, "{a} vs {b}");
}

#[test]
fn singleton_leaf_preserves_normal_traversal() {
    let values = [
        Value::Null,
        json!(false),
        json!(1),
        json!(0.125),
        json!("true"),
        json!("{\"x\":1}"),
        json!("甲"),
        json!({"x":1}),
        json!([]),
        json!([1]),
        json!([[true]]),
        json!([null]),
        json!([false, true]),
    ];
    for typ in [
        "boolean", "integer", "number", "null", "string", "object", "array",
    ] {
        for value in &values {
            for raw in [json!([value]), json!({"a/~":[value]}), json!([[value], []])] {
                let schema = if raw.is_object() {
                    json!({"properties":{"a/~":{"type":typ}}})
                } else {
                    json!({"items":{"type":typ}})
                };
                let mut expanded = schema.clone();
                if raw.is_object() {
                    expanded["properties"]["a/~"]["allOf"] = json!([{}]);
                } else {
                    expanded["items"]["allOf"] = json!([{}]);
                }
                let a = Fixer::new(&schema).unwrap().fix(&raw.to_string());
                let b = Fixer::new(&expanded).unwrap().fix(&raw.to_string());
                assert_eq!(format!("{a:?}"), format!("{b:?}"), "{typ} {raw}");
            }
        }
    }
}

#[test]
fn unwrap_leaf_properties_eliminate_redundant_pointer_allocation() {
    let raw = json!(vec![json!({"a/~":[true]}); 1024]).to_string();
    let leaf = Fixer::new(&json!({"items":{"properties":{"a/~":{"type":"boolean"}}}})).unwrap();
    let traversal =
        Fixer::new(&json!({"items":{"properties":{"a/~":{"type":"boolean","allOf":[{}]}}}}))
            .unwrap();
    let (out, a) = measured(&leaf, &raw);
    let (control, b) = measured(&traversal, &raw);
    assert_eq!(format!("{out:?}"), format!("{control:?}"));
    assert_eq!(out.fixes().len(), 1024);
    assert_eq!(out.value(), Some(&json!(vec![json!({"a/~":true}); 1024])));
    eprintln!("property unwrap: {a}, traversal {b}");
    assert!(a + 1000 <= b, "{a} vs {b}");
}

#[test]
fn union_leaf_singletons_avoid_redundant_pointer_allocation() {
    let raw = json!(vec![json!({"a/~":[true],"number":[5]}); 1024]).to_string();
    let schema = |all| {
        let mut leaf = json!({"type":["boolean","integer"]});
        if all {
            leaf["allOf"] = json!([{}]);
        }
        json!({"items":{"properties":{"a/~":leaf,"number":leaf}}})
    };
    let (out, a) = measured(&Fixer::new(&schema(false)).unwrap(), &raw);
    let (control, b) = measured(&Fixer::new(&schema(true)).unwrap(), &raw);
    assert_eq!(out, control);
    assert_eq!(out.fixes().len(), 2048);
    assert_eq!(
        out.value(),
        Some(&json!(vec![json!({"a/~":true,"number":5}); 1024]))
    );
    eprintln!("union unwrap {a}, traversal {b}");
    assert!(a + 2000 <= b, "{a} vs {b}");
}

#[test]
fn union_leaf_unwrap_preserves_followup_conversions_and_array_acceptance() {
    for types in [
        json!(["boolean", "integer"]),
        json!(["string", "object"]),
        json!(["number", "null"]),
        json!(["array", "boolean"]),
        json!(["integer", "string"]),
    ] {
        let input = json!([[true],[5],["true"],["5"],[null],[{"a":1}],["literal"],[],[false,true]]);
        let schema = json!({"items":{"type":types}});
        let mut control = schema.clone();
        control["items"]["allOf"] = json!([{}]);
        assert_eq!(
            Fixer::new(&schema).unwrap().fix(&input.to_string()),
            Fixer::new(&control).unwrap().fix(&input.to_string())
        );
    }
}
