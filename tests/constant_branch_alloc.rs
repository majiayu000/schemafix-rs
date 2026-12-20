use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! { static ALLOCATIONS: Cell<usize> = const { Cell::new(0) }; }

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == target_bytes() {
            let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size == target_bytes() {
            let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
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
    let before = ALLOCATIONS.with(Cell::get);
    let out = fixer.fix(input);
    (out, ALLOCATIONS.with(Cell::get) - before)
}

const fn target_bytes() -> usize {
    257
}

#[test]
fn nonmatching_constant_branches_do_not_clone_the_document() {
    let payload = "x".repeat(target_bytes());
    let input = json!({"payload": payload, "flag": "TRUE"}).to_string();
    let branch = json!({"type":"object","properties":{"flag":{"type":"boolean"}}});
    for keyword in ["anyOf", "oneOf"] {
        let fixed = Fixer::new(&json!({(keyword):[{"const": "first"}, {"const": "second", "title": "Second"}, {"const": 3}, branch]})).unwrap();
        let control = Fixer::new(&json!({(keyword):[branch]})).unwrap();
        let (baseline, expected) = measured(&control, &input);
        let (actual, observed) = measured(&fixed, &input);
        assert!(matches!(actual, Outcome::Fixed { .. }));
        assert_eq!(actual.value(), baseline.value());
        assert_eq!(actual.value().unwrap()["flag"], true);
        assert_eq!(actual.value().unwrap()["payload"], payload);
        assert_eq!(actual.fixes(), baseline.fixes());
        assert_eq!(actual.fixes().len(), 1);
        assert_eq!(actual.fixes()[0].kind, FixKind::StringToBoolean);
        assert_eq!(actual.fixes()[0].path.as_str(), "/flag");
        eprintln!("{keyword}: {observed} vs {expected} large allocations");
        assert_eq!(observed, expected);
    }
}

#[test]
fn a_constant_with_a_type_still_gets_a_correction_trial() {
    let fixer = Fixer::new(&json!({"anyOf":[{"const":3,"type":"integer"}]})).unwrap();
    let outcome = fixer.fix(r#""3""#);
    assert_eq!(outcome.value(), Some(&json!(3)));
    assert_eq!(outcome.fixes()[0].kind, FixKind::StringToNumber);
}
