use schemafix::{FixKind, FixOptions, Fixer, Outcome};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};

struct Counter;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static BYTES: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: Counter = Counter;

unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ACTIVE.load(Relaxed) {
            BYTES.fetch_add(layout.size(), Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn main() {
    let fixer = Fixer::with_options(
        &json!({"type":"object","properties":{"kept":{}},"additionalProperties":false}),
        FixOptions {
            drop_additional_properties: true,
            ..FixOptions::default()
        },
    )
    .unwrap();
    let mut input = json!({"kept":42});
    let keys: Vec<_> = (0..256)
        .map(|i| format!("extra-{i:03}-{}", "a".repeat(256)))
        .collect();
    for key in &keys {
        input[key] = json!(true);
    }
    let raw = input.to_string();
    ACTIVE.store(true, Relaxed);
    let outcome = fixer.fix(&raw);
    ACTIVE.store(false, Relaxed);
    let Outcome::Fixed { value, fixes } = outcome else {
        panic!("expected a fixed object");
    };
    assert_eq!(value, json!({"kept":42}));
    assert_eq!(fixes.len(), keys.len());
    for (fix, key) in fixes.iter().zip(keys) {
        assert_eq!(fix.kind, FixKind::DropAdditionalProperty);
        assert_eq!(fix.path.as_str(), format!("/{key}"));
        assert_eq!(fix.before, Some(json!(true)));
        assert_eq!(fix.after, None);
    }
    println!("requested bytes: {}", BYTES.load(Relaxed));
}
