use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const WIDTH: usize = 31;
static BUFFERS: AtomicUsize = AtomicUsize::new(0);
struct Count;
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == WIDTH * std::mem::size_of::<usize>() {
            BUFFERS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
    }
}
#[global_allocator]
static ALLOC: Count = Count;

#[test]
fn wide_item_unions_need_no_per_item_validator_buffer() {
    let mut branches: Vec<Value> = (0..WIDTH - 1).map(|n| json!({"const": n})).collect();
    branches.push(json!({"type": "boolean"}));
    let fixer = Fixer::new(&json!({"type": "array", "items": {"oneOf": branches}})).unwrap();
    let raw = json!(vec!["true"; 128]).to_string();
    BUFFERS.store(0, Relaxed);
    let out = fixer.fix(&raw);
    let count = BUFFERS.load(Relaxed);
    assert_eq!(out.value(), Some(&json!(vec![true; 128])));
    assert_eq!(out.fixes().len(), 128);
    assert!(
        out.fixes()
            .iter()
            .all(|f| f.kind == FixKind::StringToBoolean)
    );
    eprintln!("validator-buffer sized allocations: {count}");
    assert!(count < 4, "wide item unions allocate per item: {count}");
}
