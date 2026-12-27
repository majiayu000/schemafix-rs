use schemafix::{Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

fn measured(fixer: &Fixer, input: &str) -> (Outcome, usize) {
    let before = ALLOCATIONS.load(Relaxed);
    let out = fixer.fix(input);
    (out, ALLOCATIONS.load(Relaxed) - before)
}

#[test]
fn type_unions_do_not_allocate_a_type_list_for_each_item() {
    let raw = json!(vec!["7"; 1024]).to_string();
    // Compare recursive scalar traversal to isolate the union type-list storage
    // rather than the separate direct string-child correction shortcut.
    let integer = Fixer::new(
        &json!({"type":"array","items":{"type":"integer","$comment":"recursive control"}}),
    )
    .unwrap();
    let nullable =
        Fixer::new(&json!({"type":"array","items":{"type":["integer","null"]}})).unwrap();
    let (expected, single) = measured(&integer, &raw);
    let (actual, union) = measured(&nullable, &raw);
    assert_eq!(actual, expected);
    assert_eq!(actual.value().unwrap(), &json!(vec![7; 1024]));
    assert_eq!(actual.fixes().len(), 1024);
    eprintln!("single-type allocations: {single}; union allocations: {union}");
    assert!(union <= single + 16, "union: {union}; control: {single}");

    let with_null = nullable.fix(r#"[null,"7"]"#);
    assert_eq!(with_null.value().unwrap(), &json!([null, 7]));
    assert_eq!(with_null.fixes().len(), 1);
}
