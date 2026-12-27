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
fn stringified_object_child_moves_audit_pointer() {
    let raw = "{\"name\":\"甲\"}";
    let input = json!({"a/~":vec![raw;1024]}).to_string();
    let schema = json!({"properties":{"a/~":{"items":{"type":"object","minProperties":1}}}});
    let fixer = Fixer::new(&schema).unwrap();
    let (out, allocations) = measured(&fixer, &input);
    let value = json!({"name":"甲"});
    assert_eq!(out.value(), Some(&json!({"a/~":vec![value.clone();1024]})));
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.fixes().len(), 1024);
    for (i, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/a~1~0/{i}"));
        assert_eq!(fix.kind, FixKind::ParseStringifiedJson);
        assert_eq!(fix.before, Some(json!(raw)));
        assert_eq!(fix.after, Some(value.clone()));
    }
    eprintln!("stringified object child allocations: {allocations}");

    // The object-property path also uses the helper. Rejected strings and
    // non-string singleton arrays retain the full existing semantics.
    let fixer = Fixer::new(&json!({"properties":{"direct":{"type":"object"},"bad":{"type":"object"},"array":{"type":"array"},"wrapped":{"type":"object"}}})).unwrap();
    let data =
        json!({"direct":"\u{feff} {\"x\":1}","bad":"[1]","array":"[2]","wrapped":["{\"y\":2}"]});
    let out = fixer.fix(&data.to_string());
    assert_eq!(
        out.value(),
        Some(&json!({"direct":{"x":1},"bad":"[1]","array":[2],"wrapped":{"y":2}}))
    );
    assert!(matches!(out, Outcome::Invalid { ref errors, .. } if errors.len() == 1));
    assert_eq!(
        out.fixes()
            .iter()
            .map(|f| (f.path.as_str(), f.kind))
            .collect::<Vec<_>>(),
        [
            ("/array", FixKind::ParseStringifiedJson),
            ("/direct", FixKind::ParseStringifiedJson),
            ("/wrapped", FixKind::UnwrapSingleton),
            ("/wrapped", FixKind::ParseStringifiedJson)
        ]
    );
    assert!(allocations < 8700, "{allocations}");
}
