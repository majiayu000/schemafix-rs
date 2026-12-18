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
fn bare_repairs_do_not_repeat_the_failed_strict_parse() {
    let items = vec!["a moderately long string"; 1024];
    let valid = json!(items).to_string();
    let raw = format!("{},]", &valid[..valid.len() - 1]);
    let fixer = Fixer::new(&json!({"type": "array"})).unwrap();

    let (outcome, allocs) = measured(&fixer, &raw);
    assert_eq!(outcome.value(), Some(&json!(items)));
    assert_eq!(outcome.fixes().len(), 1);
    let repair = &outcome.fixes()[0];
    assert_eq!(repair.kind, FixKind::SyntaxRepair);
    assert_eq!(repair.before.as_ref(), Some(&json!(raw)));
    assert_eq!(repair.after.as_ref(), Some(&json!(valid)));

    for source in [format!("Result: {valid}"), format!("\u{feff}{valid}")] {
        let extracted = fixer.fix(&source);
        assert_eq!(extracted.value(), outcome.value());
        assert_eq!(extracted.fixes().len(), 1);
        assert_eq!(extracted.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(extracted.fixes()[0].after.as_ref(), Some(&json!(valid)));
    }

    eprintln!("bare repair: {allocs} allocation requests");
    assert!(allocs < 2900, "bare repair: {allocs}");
}
