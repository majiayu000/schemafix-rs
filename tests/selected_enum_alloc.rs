use schemafix::{FixKind, Fixer, Outcome};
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

const fn target_bytes() -> usize {
    131_071
}

#[test]
fn selected_enum_branch_moves_original_into_audit() {
    let payload = "x".repeat(target_bytes());
    let corrected = payload.to_ascii_uppercase();
    let input = json!(payload).to_string();
    for keyword in ["anyOf", "oneOf"] {
        let fixer =
            Fixer::new(&json!({(keyword):[{"enum":[corrected.clone()]}, {"enum":["other"]}]}))
                .unwrap();
        let (actual, observed) = measured(&fixer, &input);
        assert!(matches!(actual, Outcome::Fixed { .. }));
        assert_eq!(actual.value(), Some(&json!(corrected)));
        assert_eq!(actual.fixes().len(), 1);
        let fix = &actual.fixes()[0];
        assert_eq!(fix.kind, FixKind::EnumCase);
        assert_eq!(fix.path.as_str(), "");
        assert_eq!(fix.before, Some(json!(payload)));
        assert_eq!(fix.after, Some(json!(corrected)));
        eprintln!("{keyword}: {observed} large allocations for selected enum");
        assert!(observed <= 3);
    }
    // A prospective enum correction matching two oneOf branches is rejected.
    let fixer =
        Fixer::new(&json!({"oneOf":[{"enum":[corrected.clone()]},{"enum":[corrected.clone()]}]}))
            .unwrap();
    let out = fixer.fix(&input);
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(out.value(), Some(&json!(payload)));
    assert!(out.fixes().is_empty());
}
