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
fn small_alternatives_do_not_allocate_the_validator_list() {
    let input = json!(vec!["3"; 1024]).to_string();
    let fixer =
        Fixer::new(&json!({"items":{"anyOf":[{"type":"null"},{"type":"integer"}]}})).unwrap();
    let (result, allocations) = measured(&fixer, &input);
    assert_eq!(result.value(), Some(&json!(vec![3; 1024])));
    assert_eq!(result.fixes().len(), 1024);
    for (index, fix) in result.fixes().iter().enumerate() {
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(fix.path.as_str(), format!("/{index}"));
        assert_eq!(fix.before, Some(json!("3")));
        assert_eq!(fix.after, Some(json!(3)));
    }
    let already_valid = fixer.fix(r#"[null,3]"#);
    assert!(matches!(already_valid, Outcome::Valid { .. }));
    let ambiguous = Fixer::new(&json!({"oneOf":[{"type":"integer"},{"type":"number"}]})).unwrap();
    assert!(matches!(ambiguous.fix(r#""3""#), Outcome::Invalid { .. }));
    let long = Fixer::new(&json!({"anyOf":[{"type":"object"},{"const":"other"},{"type":"null"},{"type":"boolean"},{"type":"integer"}]})).unwrap();
    assert_eq!(long.fix(r#""3""#).value(), Some(&json!(3)));
    eprintln!("small alternatives: {allocations} allocation requests");
    assert!(allocations < 6600, "allocation requests: {allocations}");
}
