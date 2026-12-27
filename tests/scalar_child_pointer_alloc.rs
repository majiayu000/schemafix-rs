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
fn scalar_child_correction_owns_its_audit_pointer() {
    let input =
        json!({"a/~":vec!["7";1024], "b": {"x/~":"FALSE","z":"null","bad":"unknown"}}).to_string();
    let fixer = Fixer::new(&json!({
      "properties": {"a/~":{"type":"array","items":{"type":"integer"}},
        "b":{"properties":{"x/~":{"type":"boolean"},"z":{"type":"null"},"bad":{"type":"null"}}}}
    }))
    .unwrap();
    let (out, allocations) = measured(&fixer, &input);
    assert_eq!(
        out.value(),
        Some(&json!({"a/~":vec![7;1024], "b":{"x/~":false,"z":null,"bad":"unknown"}}))
    );
    assert_eq!(out.fixes().len(), 1026);
    for (i, f) in out.fixes()[..1024].iter().enumerate() {
        assert_eq!(f.kind, FixKind::StringToNumber);
        assert_eq!(f.path.as_str(), format!("/a~1~0/{i}"));
        assert_eq!(f.before, Some(json!("7")));
        assert_eq!(f.after, Some(json!(7)));
    }
    assert_eq!(out.fixes()[1024].path.as_str(), "/b/x~1~0");
    assert_eq!(out.fixes()[1024].kind, FixKind::StringToBoolean);
    assert_eq!(out.fixes()[1025].path.as_str(), "/b/z");
    assert_eq!(out.fixes()[1025].kind, FixKind::StringToNull);
    assert_eq!(out.fixes()[1024].before, Some(json!("FALSE")));
    assert_eq!(out.fixes()[1024].after, Some(json!(false)));
    assert_eq!(out.fixes()[1025].before, Some(json!("null")));
    assert_eq!(out.fixes()[1025].after, Some(json!(null)));
    assert!(
        matches!(out, Outcome::Invalid { errors, .. } if errors.len()==1 && errors[0].path.as_str()=="/b/bad")
    );
    eprintln!("scalar correction: {allocations} allocation requests");
    assert!(allocations < 2600, "scalar correction: {allocations}");
}
