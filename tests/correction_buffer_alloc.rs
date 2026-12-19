use schemafix::{Fix, FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == target_bytes() {
            ALLOCATIONS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size == target_bytes() {
            ALLOCATIONS.fetch_add(1, Relaxed);
        }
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

const COUNT: usize = 1024;

fn target_bytes() -> usize {
    COUNT * std::mem::size_of::<Fix>()
}

#[test]
fn schema_only_fixes_reuse_the_correction_buffer() {
    let fixer = Fixer::new(&json!({"type":"array","items":{"type":"boolean"}})).unwrap();
    let input = json!(vec!["TRUE"; COUNT]).to_string();
    let (out, allocations) = measured(&fixer, &input);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!(vec![true; COUNT])));
    assert_eq!(out.fixes().len(), COUNT);
    for (index, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/{index}"));
        assert_eq!(fix.kind, FixKind::StringToBoolean);
        assert_eq!(fix.before, Some(json!("TRUE")));
        assert_eq!(fix.after, Some(json!(true)));
    }

    let prose = fixer.fix(&format!("Result: {input}"));
    assert_eq!(prose.value(), out.value());
    assert_eq!(prose.fixes()[0].kind, FixKind::ExtractJson);
    assert_eq!(&prose.fixes()[1..], out.fixes());

    let raw = fixer.fix(r#"["TRUE", "unknown"]"#);
    assert!(matches!(raw, Outcome::Invalid { .. }));
    assert_eq!(raw.value(), Some(&json!([true, "unknown"])));
    assert_eq!(raw.fixes().len(), 1);
    assert_eq!(raw.fixes()[0], out.fixes()[0]);
    eprintln!("correction-buffer-sized allocation requests: {allocations}");
    assert_eq!(allocations, 1);
}
