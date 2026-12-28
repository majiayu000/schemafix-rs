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
fn wrapping_nonstring_array_leaves_moves_owned_pointers() {
    let raw = json!({"x/~": vec![false; 1024]}).to_string();
    let leaf =
        Fixer::new(&json!({"properties":{"x/~":{"items":{"type":"array","minItems":1}}}})).unwrap();
    // Boolean items do not make further corrections; force the normal
    // traversal on the same schema semantics to compare allocation counts.
    let traversal = Fixer::new(
        &json!({"properties":{"x/~":{"items":{"type":"array","minItems":1,"items":true}}}}),
    )
    .unwrap();
    let (out, allocations) = measured(&leaf, &raw);
    let (control, control_alloc) = measured(&traversal, &raw);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!({"x/~":vec![[false];1024]})));
    assert_eq!(out.value(), control.value());
    assert_eq!(out.fixes().len(), 1024);
    for (i, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/x~1~0/{i}"));
        assert_eq!(fix.kind, FixKind::WrapInArray);
        assert_eq!(fix.before, Some(json!(false)));
        assert_eq!(fix.after, Some(json!([false])));
    }
    eprintln!("1024 non-string wraps: {allocations} allocations; traversal: {control_alloc}");
    assert!(
        allocations + 1000 <= control_alloc,
        "{allocations} vs {control_alloc}"
    );
}

#[test]
fn array_leaf_nonstrings_keep_values_and_audit_equal_to_traversal() {
    let values = [
        Value::Null,
        json!(false),
        json!(true),
        json!(-7),
        json!(0.125),
        json!({"nested":[1,"甲"]}),
        json!([]),
        json!([null]),
        json!([[false]]),
        json!("plain"),
        json!("[1,false]"),
        json!("\u{feff} [1]"),
        json!("[1,]"),
    ];
    // Cover object property, array item, and additionalProperties dispatch.
    for template in [
        json!({"properties":{"a/~": {"type":"array","minItems":1}}}),
        json!({"items":{"type":"array","minItems":1}}),
        json!({"additionalProperties":{"type":"array","minItems":1}}),
    ] {
        let mut expanded = template.clone();
        let leaf = if expanded.get("items").is_some() {
            &mut expanded["items"]
        } else if expanded.get("properties").is_some() {
            &mut expanded["properties"]["a/~"]
        } else {
            &mut expanded["additionalProperties"]
        };
        leaf["items"] = json!(true);
        let leaf = Fixer::new(&template).unwrap();
        let traversal = Fixer::new(&expanded).unwrap();
        for value in &values {
            let raw = if template.get("items").is_some() {
                json!([value, []]).to_string()
            } else {
                json!({"a/~":value}).to_string()
            };
            let a = leaf.fix(&raw);
            let b = traversal.fix(&raw);
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "{raw}: {template}");
        }
    }
}
