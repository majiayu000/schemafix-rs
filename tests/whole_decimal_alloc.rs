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
fn decimal_to_whole_integer_does_not_allocate_normalized_digits() {
    let input = json!(vec!["3.000"; 1024]).to_string();
    let fixer = Fixer::new(&json!({"items":{"type":"integer"}})).unwrap();
    let (result, allocations) = measured(&fixer, &input);
    assert_eq!(result.value(), Some(&json!(vec![3; 1024])));
    assert_eq!(result.fixes().len(), 1024);
    for (index, fix) in result.fixes().iter().enumerate() {
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(fix.path.as_str(), format!("/{index}"));
        assert_eq!(fix.before, Some(json!("3.000")));
        assert_eq!(fix.after, Some(json!(3)));
    }
    let mixed = fixer.fix(r#"["0.0","-3.00","1.2e1","0.01e2","1.00000000000000000001","9.007199254740992e15","-9.007199254740992e15","9007199254740993.0","1e-100","-0.0"]"#);
    assert_eq!(
        mixed.value(),
        Some(&json!([
            0,
            -3,
            12,
            1,
            "1.00000000000000000001",
            9007199254740992i64,
            -9007199254740992i64,
            "9007199254740993.0",
            "1e-100",
            0
        ]))
    );
    assert_eq!(mixed.fixes().len(), 7);
    eprintln!("whole decimals: {allocations} allocation requests");
    assert!(allocations < 3600, "allocation requests: {allocations}");
}
