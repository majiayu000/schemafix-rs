use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Value, json};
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
fn empty_schemas_do_not_allocate_child_paths_for_unconstrained_values() {
    let document = json!({
        "array": vec![7; 1024],
        "dict": (0..1024).map(|i| (format!("row/{i}~"), Value::from(i)))
            .collect::<serde_json::Map<_, _>>(),
        "count": "3"
    });
    let input = document.to_string();
    let schema = |unconstrained| {
        json!({
            "properties":{
                "array": {"items":unconstrained},
                "dict": {"properties":{"kept":{}}, "additionalProperties":unconstrained},
                "count":{"type":"integer"}
            }
        })
    };
    let boolean = Fixer::new(&schema(json!(true))).unwrap();
    let empty = Fixer::new(&schema(json!({}))).unwrap();
    let (control, control_allocs) = measured(&boolean, &input);
    let (actual, empty_allocs) = measured(&empty, &input);
    assert_eq!(actual, control);
    assert!(matches!(actual, Outcome::Fixed { .. }));
    assert_eq!(actual.fixes().len(), 1);
    assert_eq!(actual.fixes()[0].kind, FixKind::StringToNumber);
    assert_eq!(actual.fixes()[0].path.as_str(), "/count");
    assert_eq!(actual.value().unwrap()["count"], 3);
    assert!(
        empty_allocs <= control_allocs + 16,
        "empty schemas allocated {empty_allocs}, boolean controls {control_allocs}"
    );
}
