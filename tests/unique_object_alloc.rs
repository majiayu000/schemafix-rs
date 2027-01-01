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
fn selection_does_not_allocate_another_string_for_every_plain_key() {
    let schema = json!({"type":"object","required":["k0000"]});
    let plain = Fixer::new(&schema).unwrap();
    let select = Fixer::new(&schema).unwrap().with_unique_object();
    let mut object = json!({});
    for i in 0..1024 {
        object[format!("k{i:04}")] = json!(i);
    }
    let answer = object.to_string();
    let raw = format!("{{}}\n{answer}");
    let (direct, baseline) = measured(&plain, &answer);
    let (selected, allocations) = measured(&select, &raw);
    assert_eq!(direct.value(), Some(&object));
    assert_eq!(selected.value(), direct.value());
    assert_eq!(selected.fixes().len(), 1);
    let fix = &selected.fixes()[0];
    assert_eq!(fix.kind, FixKind::ExtractJson);
    assert_eq!(fix.before, Some(json!(raw)));
    assert_eq!(fix.after, Some(json!(answer)));
    println!("direct={baseline}, selected={allocations}");
    // Allow for example parsing, audit and hash table growth, not another
    // owned key per field.
    assert!(allocations <= baseline + 128);
}
