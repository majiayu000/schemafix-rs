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
fn repeated_plain_item_refs_reuse_the_pointer_target() {
    let make_fixer = |reference: &str| {
        Fixer::new(&json!({
            "$defs": {"boolean": {"type": "boolean"}},
            "type": "array",
            "items": {"$ref": reference}
        }))
        .unwrap()
    };
    let plain = make_fixer("#/$defs/boolean");
    // Keep the comparison on the shared recursive correction path; the
    // direct scalar-child fast path avoids a pointer clone unrelated to ref caching.
    let direct = Fixer::new(
        &json!({"type":"array","items":{"type":"boolean","$comment":"recursive control"}}),
    )
    .unwrap();
    let raw = json!(vec!["true"; 1024]).to_string();
    let (expected, direct_allocations) = measured(&direct, &raw);
    let (actual, plain_allocations) = measured(&plain, &raw);
    assert_eq!(actual.value(), Some(&json!(vec![true; 1024])));
    assert_eq!(actual.value(), expected.value());
    assert_eq!(actual.fixes(), expected.fixes());
    assert!(
        actual
            .fixes()
            .iter()
            .all(|fix| fix.kind == FixKind::StringToBoolean)
    );
    println!("plain={plain_allocations}, direct={direct_allocations}");
    assert!(
        plain_allocations <= direct_allocations + 8,
        "plain item references repeatedly allocate: {plain_allocations} vs {direct_allocations}"
    );
}
