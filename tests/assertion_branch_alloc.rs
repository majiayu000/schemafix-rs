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
fn rejected_assertion_branches_do_not_clone_the_value() {
    let payload = "x".repeat(target_bytes());
    let corrected = payload.to_ascii_uppercase();
    let input = json!(payload).to_string();
    let branch = json!({"enum":[corrected.clone()]});
    for keyword in ["anyOf", "oneOf"] {
        let fixed = Fixer::new(&json!({(keyword):[
            {"maxLength": 1},
            {"pattern": "^unrelated$"},
            {"not": {}},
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
    // Rejected assertion-only branches are skipped, but a branch carrying
    // an actual correction keyword must still be tried.
    let fixer = Fixer::new(&json!({"anyOf":[
        {"maxProperties": 0},
        {"type":"object","properties":{"flag":{"type":"boolean"}}}
    ]}))
    .unwrap();
    let out = fixer.fix(r#"{"flag":"TRUE"}"#);
    assert_eq!(out.value(), Some(&json!({"flag":true})));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::StringToBoolean);
    // An assertion-only branch accepting the original still prevents
    // corrections from other alternatives.
    let fixer = Fixer::new(&json!({"anyOf":[
        {"maxLength": 10}, {"type":"boolean"}
    ]}))
    .unwrap();
    let out = fixer.fix(r#""TRUE""#);
    assert!(matches!(out, Outcome::Valid { .. }));
    assert!(out.fixes().is_empty());
}
