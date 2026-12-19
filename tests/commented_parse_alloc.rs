use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const PAYLOAD_BYTES: usize = 131_071;

struct Measure;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == PAYLOAD_BYTES {
            ALLOCATIONS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size == PAYLOAD_BYTES {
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

#[test]
fn strict_json_after_leading_comments_is_parsed_once() {
    let value = json!({"payload": "x".repeat(PAYLOAD_BYTES)});
    let document = value.to_string();
    let fixer = Fixer::new(&json!({"type": "object"})).unwrap();
    let plain = format!("Result: {document}");
    let commented = format!("/* example [1] */\n// another sample\n{document}");

    let (control, expected) = measured(&fixer, &plain);
    let (actual, observed) = measured(&fixer, &commented);
    for (outcome, raw) in [(control, plain), (actual, commented)] {
        assert_eq!(outcome.value(), Some(&value));
        assert_eq!(outcome.fixes().len(), 1);
        let extraction = &outcome.fixes()[0];
        assert_eq!(extraction.kind, FixKind::ExtractJson);
        assert_eq!(extraction.before.as_ref(), Some(&json!(raw)));
        assert_eq!(extraction.after.as_ref(), Some(&json!(document)));
    }
    eprintln!("leading comments: {observed} vs {expected} payload allocations");
    assert_eq!(observed, expected);
}
