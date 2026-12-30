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
fn scalar_union_child_moves_audit_path() {
    let raw = json!(vec!["7"; 1024]).to_string();
    let fast = Fixer::new(&json!({"items":{"type":["integer","null"]}})).unwrap();
    let reference =
        Fixer::new(&json!({"items":{"type":["integer","null"],"x-reference-control":true}}))
            .unwrap();
    let (expected, slow) = measured(&reference, &raw);
    let (actual, fast) = measured(&fast, &raw);
    assert_eq!(actual, expected);
    assert_eq!(actual.value(), Some(&json!(vec![7; 1024])));
    assert_eq!(actual.fixes().len(), 1024);
    eprintln!("reference allocations {slow}, union {fast}");
    assert!(fast + 1024 <= slow);
    let cases = json!([1, -1, 1.25, null, false, {}, [], [7], ["7"], "7", "true", "null", [1, 2], [[7]], {"a":1}]);
    for types in [
        json!(["null", "integer"]),
        json!(["boolean", "number"]),
        json!(["string", "boolean"]),
        json!(["string", "integer"]),
        json!(["array", "integer"]),
        json!(["object", "null"]),
    ] {
        let fast = Fixer::new(&json!({"items":{"type":types}})).unwrap();
        let reference =
            Fixer::new(&json!({"items":{"type":types,"x-reference-control":true}})).unwrap();
        assert_eq!(
            format!("{:?}", fast.fix(&cases.to_string())),
            format!("{:?}", reference.fix(&cases.to_string()))
        );
    }
}
