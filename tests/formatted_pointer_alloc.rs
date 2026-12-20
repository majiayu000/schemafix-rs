use schemafix::JsonPointer;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fmt;

struct Allocator;
thread_local! { static COUNT: Cell<Option<usize>> = const { Cell::new(None) }; }
#[global_allocator]
static ALLOC: Allocator = Allocator;
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|count| {
            if let Some(n) = count.get() {
                count.set(Some(n + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

struct Token;
impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("~")?;
        f.write_str("/名")
    }
}

#[test]
fn formatted_child_needs_only_the_result_allocation() {
    let parent = JsonPointer::from("/~0~1");
    COUNT.set(Some(0));
    let child = parent.child(Token);
    let allocations = COUNT.replace(None).unwrap();
    assert_eq!(child.as_str(), "/~0~1/~0~1名");
    assert_eq!(parent.as_str(), "/~0~1");
    println!("formatted child allocation requests: {allocations}");
    assert_eq!(allocations, 1);
}
