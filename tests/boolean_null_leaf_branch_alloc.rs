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
fn rejected_boolean_null_leaf_branches_do_not_clone_unconvertible_strings() {
    let payload = "x".repeat(target_bytes());
    let corrected = payload.to_ascii_uppercase();
    let input = json!(payload).to_string();
    let branch = json!({"enum":[corrected.clone()]});
    for keyword in ["anyOf", "oneOf"] {
        let fixed = Fixer::new(&json!({(keyword):[
            {"type":"boolean"},
            {"type":"null"},
            {"type":["null","boolean"],"description":"optional flag"},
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
        eprintln!("{keyword}: {observed} vs {expected} payload-size allocations");
        assert_eq!(observed, expected);
    }

    for keyword in ["anyOf", "oneOf"] {
        let fixer = Fixer::new(&json!({(keyword):[
            {"type":["null","boolean"]},
            {"type":"integer"}
        ]}))
        .unwrap();
        for (raw, expected) in [
            (r#""TrUe""#, json!(true)),
            (r#""FALSE""#, json!(false)),
            (r#""null""#, json!(null)),
            (r#""7""#, json!(7)),
            (r#"["true"]"#, json!(true)),
        ] {
            let out = fixer.fix(raw);
            assert!(matches!(out, Outcome::Fixed { .. }));
            assert_eq!(out.value(), Some(&expected));
        }
        for raw in [r#""Null""#, r#"" true ""#, r#""nothing""#] {
            let out = fixer.fix(raw);
            assert!(matches!(out, Outcome::Invalid { .. }));
            assert!(out.fixes().is_empty());
        }
        let constrained = Fixer::new(&json!({(keyword):[
            {"type":"boolean","const":false},
            {"type":"integer"}
        ]}))
        .unwrap();
        assert!(matches!(
            constrained.fix(r#""true""#),
            Outcome::Invalid { .. }
        ));
        assert_eq!(constrained.fix(r#""false""#).value(), Some(&json!(false)));
    }
}
