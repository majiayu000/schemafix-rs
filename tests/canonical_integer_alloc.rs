use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Number, json};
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
fn canonical_integer_corrections_avoid_scan_scratch() {
    // In downstream arbitrary-precision mode both the resulting Number
    // and its audit copy own strings. The original string moves into the
    // audit, and each audit path owns text. These four allocations per
    // item (two in ordinary mode) are distinct from parser scratch.
    let precise = Number::from_u128(u128::MAX).is_some();
    const N: usize = 1024;
    let tokens = [
        "0",
        "7",
        "-42",
        "18446744073709551615",
        "-9223372036854775808",
    ];
    let raw: Vec<_> = tokens.iter().copied().cycle().take(N).collect();
    let input = json!({"a/~":raw}).to_string();
    let expected: Vec<Number> = raw.iter().map(|text| text.parse().unwrap()).collect();
    let fixer = Fixer::new(&json!({
        "properties":{"a/~":{"type":"array","items":{"type":"integer"}}}
    }))
    .unwrap();
    let (outcome, allocations) = measured(&fixer, &input);
    assert_eq!(outcome.value(), Some(&json!({"a/~":expected})));
    assert_eq!(outcome.fixes().len(), N);
    for (index, fix) in outcome.fixes().iter().enumerate() {
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(fix.path.as_str(), format!("/a~1~0/{index}"));
        assert_eq!(fix.before.as_ref(), Some(&json!(raw[index])));
        assert_eq!(fix.after.as_ref(), Some(&json!(expected[index])));
        assert_eq!(fix.after.as_ref().unwrap().to_string(), raw[index]);
    }
    eprintln!(
        "canonical integer corrections: {allocations} allocation requests (precision={precise})"
    );
    let owned = if precise { 4 } else { 2 };
    assert!(
        allocations < owned * N + 256,
        "canonical integer corrections: {allocations}"
    );
}
