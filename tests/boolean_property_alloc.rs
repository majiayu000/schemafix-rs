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
fn boolean_property_schema_skips_pointer_construction() {
    let input = json!(vec![json!({"k/~": ["untouched"], "number": "12"}); 1024]).to_string();
    let schema = |child| json!({"items":{"properties":{"k/~":child,"number":{"type":"integer"}}}});
    let control = Fixer::new(&schema(json!({}))).unwrap();
    let candidate = Fixer::new(&schema(json!(true))).unwrap();
    let (before, baseline) = measured(&control, &input);
    let (after, actual) = measured(&candidate, &input);
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 1024);
    assert_eq!(
        after.value().unwrap()[0],
        json!({"k/~":["untouched"],"number":12})
    );
    let forbidden = Fixer::new(&schema(json!(false))).unwrap();
    assert!(matches!(forbidden.fix(&input), Outcome::Invalid { .. }));
    println!("allocation requests: boolean={actual} empty={baseline}");
    assert!(actual.abs_diff(baseline) <= 10);
}
