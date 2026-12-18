mod common;

use common::{expect_fixed, expect_invalid_untouched, run};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static LARGE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() >= 200_000 {
            LARGE.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size >= 200_000 {
            LARGE.fetch_add(1, Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

#[test]
fn skips_parsing_a_stringified_container_of_the_wrong_kind() {
    let text = format!(" \t\n[{}0]", "0,".repeat(16_000));
    let input = serde_json::to_string(&text).unwrap();
    let schema = json!({"type": "object"});
    LARGE.store(0, Relaxed);
    let result = run(&schema, &input);
    let large = LARGE.load(Relaxed);
    assert_eq!(expect_invalid_untouched(result), json!(text));
    assert_eq!(large, 0, "unexpected large allocation for a rejected shape");

    let (value, _) = expect_fixed(run(&schema, r#"" \t\n{\"id\": 1}""#));
    assert_eq!(value, json!({"id": 1}));
}
