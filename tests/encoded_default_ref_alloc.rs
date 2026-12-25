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
fn repeated_required_defaults_decode_each_reference_hop_once() {
    let make_fixer = |reference: &str| {
        Fixer::new(&json!({
            "$defs": {"boolean": {"type": "boolean", "default": true}},
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"flag": {"$ref": reference}},
                "required": ["flag"]
            }
        }))
        .unwrap()
    };
    let plain = make_fixer("#/$defs/boolean");
    let encoded = make_fixer("#/$defs/%62oolean");
    let raw = json!(vec![json!({}); 1024]).to_string();
    let (expected, plain_allocations) = measured(&plain, &raw);
    let (actual, encoded_allocations) = measured(&encoded, &raw);
    assert_eq!(
        actual.value(),
        Some(&json!(vec![json!({"flag":true}); 1024]))
    );
    assert_eq!(actual.value(), expected.value());
    assert_eq!(actual.fixes(), expected.fixes());
    assert_eq!(actual.fixes().len(), 1024);
    assert!(
        actual
            .fixes()
            .iter()
            .all(|fix| fix.kind == FixKind::FillDefault)
    );
    println!("plain={plain_allocations}, encoded={encoded_allocations}");
    assert!(
        encoded_allocations <= plain_allocations + 1024 + 4,
        "each required reference hop should decode once: {encoded_allocations} vs {plain_allocations}"
    );
}
