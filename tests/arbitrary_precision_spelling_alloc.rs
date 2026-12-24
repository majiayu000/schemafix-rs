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
fn arbitrary_precision_exponent_spelling_does_not_allocate_normalized_copies() {
    // Exercise feature unification from downstream serde_json users:
    // cargo test --features serde_json/arbitrary_precision --test arbitrary_precision_spelling_alloc
    if Number::from_u128(u128::MAX).is_none() {
        return;
    }
    let text = "1.234567890123456789E+123";
    let input = json!(vec![text; 1024]).to_string();
    let number: Number = text.parse().unwrap();
    let fixer = Fixer::new(&json!({"items":{"type":"number"}})).unwrap();
    let (actual, allocations) = measured(&fixer, &input);
    assert_eq!(actual.value(), Some(&json!(vec![number.clone(); 1024])));
    assert!(matches!(actual, Outcome::Fixed { .. }));
    assert_eq!(actual.fixes().len(), 1024);
    for (i, fix) in actual.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/{i}"));
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(fix.before, Some(json!(text)));
        assert_eq!(fix.after, Some(json!(number)));
    }
    // Retain the previous spelling predicate as a control for feature-
    // unified downstream builds (including signed exponent and zero cases).
    let normalize = |text: &str| text.replace('E', "e").replace("e+", "e");
    for mantissa in [
        "0",
        "-0",
        "0.00",
        "-0.00",
        "1",
        "-1.2300",
        "18446744073709551616",
    ] {
        for exponent in [
            "", "e0", "E0", "e+0", "E+0", "e-0", "E-00", "e+001", "E-123", "e9999",
        ] {
            let text = format!("{mantissa}{exponent}");
            let number: Number = text.parse().unwrap();
            let input = json!([text]).to_string();
            let out = fixer.fix(&input);
            if number.is_i64()
                || number.is_u64()
                || normalize(&text) == normalize(&number.to_string())
            {
                assert_eq!(out.value(), Some(&json!([number])), "{text}");
                assert_eq!(out.fixes().len(), 1, "{text}");
            } else if out.fixes().is_empty() {
                assert_eq!(out.value(), Some(&json!([text])), "{text}");
            } else {
                // The existing exact-whole fallback can still produce
                // an integer after the spelling check rejects.
                assert!(out.value().unwrap()[0].is_i64(), "{text}");
            }
        }
    }
    eprintln!("arbitrary-precision exponent spelling allocations: {allocations}");
    assert!(allocations < 10_000, "{allocations}");
}
