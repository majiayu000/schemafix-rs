use schemafix::{FixKind, Fixer};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
struct Measure;
thread_local! { static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) }; }
unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| {
            if let Some(n) = count.get() {
                count.set(Some(n + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.with(|count| {
            if let Some(n) = count.get() {
                count.set(Some(n + 1));
            }
        });
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Measure = Measure;
#[test]
fn standalone_block_comments_do_not_parse_empty_scalar_text() {
    let fixer = Fixer::new(&json!({})).unwrap();
    let body = format!("[{}0]", "/* ] */1,".repeat(256));
    let raw = format!("Result: {body} Done.");
    ALLOCATIONS.with(|count| count.set(Some(0)));
    let out = fixer.fix(&raw);
    let count = ALLOCATIONS.with(|count| count.replace(None).unwrap());
    let mut expected = vec![1; 256];
    expected.push(0);
    assert_eq!(out.value(), Some(&json!(expected)));
    assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
    assert_eq!(out.fixes()[0].after, Some(json!(body)));
    eprintln!("{count} allocations");
    assert!(count <= 50, "{count} allocations");
}
