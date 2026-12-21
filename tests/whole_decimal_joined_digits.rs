use schemafix::{FixKind, Fixer};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Count;
static BUFFERS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == 3 {
            BUFFERS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

#[test]
fn whole_exponents_do_not_allocate_joined_digits() {
    let fixer = Fixer::new(&json!({"type":"array","items":{"type":"integer"}})).unwrap();
    let check = |text| {
        let raw = json!(vec![text; 127]).to_string();
        BUFFERS.store(0, Relaxed);
        let out = fixer.fix(&raw);
        let buffers = BUFFERS.load(Relaxed);
        assert_eq!(out.value(), Some(&json!(vec![125; 127])));
        assert_eq!(out.fixes().len(), 127);
        for fix in out.fixes() {
            assert_eq!(fix.kind, FixKind::StringToNumber);
            assert_eq!(fix.before, Some(json!(text)));
            assert_eq!(fix.after, Some(json!(125)));
        }
        buffers
    };
    let control = check("125.00");
    let exponent = check("1.25e2");
    eprintln!("three-byte buffers: exponent={exponent} control={control}");
    assert!(
        exponent <= control,
        "allocating joined digits: {exponent} vs {control}"
    );
}
