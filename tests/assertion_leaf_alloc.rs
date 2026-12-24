use schemafix::{Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(n) = count.get() {
            count.set(Some(n + 1));
        }
    });
}

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_allocation();
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

fn measured(fixer: &Fixer, input: &str) -> (Outcome, usize) {
    ALLOCATIONS.with(|count| count.set(Some(0)));
    let out = fixer.fix(input);
    (out, ALLOCATIONS.with(|count| count.replace(None)).unwrap())
}

#[test]
fn matching_typed_items_with_assertions_need_no_correction_paths() {
    let input = json!({"items":vec!["07"; 1024],"count":"7"}).to_string();
    let schema = |items| json!({"properties":{"items":{"type":"array","items":items},"count":{"type":"integer"}}});
    let plain = Fixer::new(&schema(json!({"type":"string"}))).unwrap();
    let constrained = Fixer::new(&schema(json!({
        "type":"string", "minLength":2, "maxLength":4, "pattern":"^[0-9]+$"
    })))
    .unwrap();
    let (before, baseline) = measured(&plain, &input);
    let (after, actual) = measured(&constrained, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 1);
    eprintln!("typed item allocation requests: {actual}; plain control: {baseline}");
    assert_eq!(actual, baseline);
    let bad = constrained.fix(r#"{"items":["abc"],"count":"7"}"#);
    assert!(matches!(bad, Outcome::Invalid { .. }));
    assert_eq!(bad.fixes().len(), 1);
    assert_eq!(
        constrained.fix(r#"{"items":[70],"count":"7"}"#).value(),
        Some(&json!({"items":["70"],"count":7}))
    );
}

#[test]
fn matching_typed_properties_with_assertions_need_no_correction_paths() {
    let input = json!({"rows":vec![json!({"é/~":"07","extra":"09","count":"7"});512]}).to_string();
    let schema = |child| {
        json!({"properties":{"rows":{"items":{
            "properties":{"é/~":child,"count":{"type":"integer"}},
            "additionalProperties":child
        }}}})
    };
    let plain = Fixer::new(&schema(json!({"type":["string","null"]}))).unwrap();
    let constrained = Fixer::new(&schema(json!({
        "type":["string","null"], "minLength":2,"maxLength":4,"pattern":"^[0-9]+$"
    })))
    .unwrap();
    let (before, baseline) = measured(&plain, &input);
    let (after, actual) = measured(&constrained, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 512);
    eprintln!("typed property allocation requests: {actual}; plain control: {baseline}");
    assert_eq!(actual, baseline);
    let invalid = constrained.fix(r#"{"rows":[{"é/~":"bad","extra":"09","count":"7"}]}"#);
    assert!(matches!(invalid, Outcome::Invalid { .. }));
    assert_eq!(invalid.fixes().len(), 1);
    let mixed = Fixer::new(&schema(json!({"type":"string","enum":["YES"]}))).unwrap();
    assert_eq!(
        mixed
            .fix(r#"{"rows":[{"é/~":"yes","extra":"yes","count":"7"}]}"#)
            .value(),
        Some(&json!({"rows":[{"é/~":"YES","extra":"YES","count":7}]}))
    );
}
