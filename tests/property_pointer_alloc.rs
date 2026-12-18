use schemafix::{FixKind, Fixer, Outcome};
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
fn property_corrections_avoid_an_intermediate_pointer_token() {
    let input = json!(vec![json!({"é/~":"7"}); 1024]).to_string();
    let fixer = Fixer::new(&json!({
        "items":{"properties":{"é/~":{"type":"integer"}}}
    }))
    .unwrap();
    let (outcome, allocations) = measured(&fixer, &input);
    assert_eq!(
        outcome.value().unwrap(),
        &json!(vec![json!({"é/~":7}); 1024])
    );
    assert_eq!(outcome.fixes().len(), 1024);
    for (index, fix) in outcome.fixes().iter().enumerate() {
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(fix.path.as_str(), format!("/{index}/é~1~0"));
        assert_eq!(fix.before.as_ref(), Some(&json!("7")));
        assert_eq!(fix.after.as_ref(), Some(&json!(7)));
    }
    eprintln!("property corrections: {allocations} allocation requests");
    assert!(allocations < 6500, "property corrections: {allocations}");
}
