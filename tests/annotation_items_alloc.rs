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
fn array_item_annotations_do_not_allocate_element_paths() {
    let input = json!({"items":vec!["07"; 1024],"count":"7"}).to_string();
    let schema = |items| json!({"properties":{"items":{"type":"array","items":items},"count":{"type":"integer"}}});
    let empty = Fixer::new(&schema(json!({}))).unwrap();
    let annotations = Fixer::new(&schema(json!({
        "title":"Example", "description":"Kept as written", "default":0,
        "examples":[1], "readOnly":true, "deprecated":false
    })))
    .unwrap();
    let (before, baseline) = measured(&empty, &input);
    let (after, actual) = measured(&annotations, &input);
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    eprintln!("annotation-only allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
    let mixed = Fixer::new(&json!({"items":{"description":"A number","type":"integer"}})).unwrap();
    assert_eq!(mixed.fix(r#"["7"]"#).value(), Some(&json!([7])));
}

#[test]
fn object_property_annotations_do_not_allocate_property_paths() {
    let input = json!({"setting":"7","extra":"9","count":"7"}).to_string();
    let schema = |child| {
        json!({
            "properties":{"setting":child,"count":{"type":"integer"}},
            "additionalProperties":child
        })
    };
    let empty = Fixer::new(&schema(json!({}))).unwrap();
    let annotations = Fixer::new(&schema(json!({
        "title":"Example", "default":0, "description":"Keep the input"
    })))
    .unwrap();
    let (before, baseline) = measured(&empty, &input);
    let (after, actual) = measured(&annotations, &input);
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(
        after.value(),
        Some(&json!({"setting":"7","extra":"9","count":7}))
    );
    eprintln!("object annotation allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
    let mixed = Fixer::new(&schema(json!({"description":"A number","type":"integer"}))).unwrap();
    assert_eq!(
        mixed.fix(&input).value(),
        Some(&json!({"setting":7,"extra":9,"count":7}))
    );
}
