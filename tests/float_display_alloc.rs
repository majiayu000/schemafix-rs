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
fn default_decimal_rendering_avoids_heap_scratch() {
    if Number::from_u128(u128::MAX).is_some() {
        return;
    }
    let samples = [
        ("-0.0012500", -0.00125),
        ("2.5000e-1", 0.25),
        ("125.000", 125.0),
        ("-32.00", -32.0),
    ];
    let texts: Vec<_> = samples
        .iter()
        .cycle()
        .take(1024)
        .map(|&(text, _)| text)
        .collect();
    let expected: Vec<_> = samples
        .iter()
        .cycle()
        .take(1024)
        .map(|&(_, value)| value)
        .collect();
    let input = json!(texts).to_string();
    let fixer = Fixer::new(&json!({"items":{"type":"number"}})).unwrap();
    let (actual, measured) = measured(&fixer, &input);
    assert_eq!(actual.value(), Some(&json!(expected)));
    assert!(matches!(actual, Outcome::Fixed { .. }));
    assert_eq!(actual.fixes().len(), 1024);
    for (i, fix) in actual.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/{i}"));
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(fix.before, Some(json!(texts[i])));
        assert_eq!(fix.after, Some(json!(expected[i])));
    }

    let mixed = fixer.fix(r#"["-0.00","1.2500e-2","-1.2500e-2","0.1250000000000000000001"]"#);
    assert_eq!(
        mixed.value(),
        Some(&json!([-0.0, 0.0125, -0.0125, "0.1250000000000000000001"]))
    );
    assert_eq!(mixed.fixes().len(), 3);

    println!("allocation/reallocation requests: {measured}");
    assert!(measured < 3_400, "unexpected allocation count: {measured}");
}
