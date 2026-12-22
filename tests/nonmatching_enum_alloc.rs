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
fn nonmatching_string_enum_branches_do_not_clone_the_string() {
    let payload = "x".repeat(target_bytes());
    let corrected = payload.to_ascii_uppercase();
    let ambiguous = format!("X{}", &payload[1..]);
    let input = json!(payload).to_string();
    let branch = json!({"enum":[corrected.clone()]});
    for keyword in ["anyOf", "oneOf"] {
        // A nonmatching branch is rejected by initial validation; a case
        // ambiguous branch cannot perform a conservative correction.
        let fixed = Fixer::new(&json!({(keyword):[
            {"enum":["unrelated"]},
            {"enum":[ambiguous.clone(), format!("xX{}", &payload[2..])]},
            branch.clone()
        ]}))
        .unwrap();
        let control = Fixer::new(&json!({(keyword):[branch.clone()]})).unwrap();
        let (baseline, expected) = measured(&control, &input);
        let (actual, observed) = measured(&fixed, &input);
        assert!(matches!(actual, Outcome::Fixed { .. }));
        assert_eq!(actual.value(), baseline.value());
        assert_eq!(actual.value(), Some(&json!(corrected)));
        assert_eq!(actual.fixes(), baseline.fixes());
        assert_eq!(actual.fixes().len(), 1);
        assert_eq!(actual.fixes()[0].kind, FixKind::EnumCase);
        eprintln!("{keyword}: {observed} vs {expected} large allocations");
        assert_eq!(observed, expected);
    }
}
