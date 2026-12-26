use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Number, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static REQUESTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

fn account(size: usize) {
    REQUESTS.with(|state| {
        if let Some((count, bytes)) = state.get() {
            state.set(Some((count + 1, bytes + size)));
        }
    });
}

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        account(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        account(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        account(size);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

#[test]
fn warmed_numeric_corrections_need_no_temporary_spelling_or_capability_probe() {
    // Downstream feature unification, even though schemafix itself does not
    // declare an arbitrary_precision feature:
    // cargo test --features serde_json/arbitrary_precision --test precision_capability_alloc
    if Number::from_u128(u128::MAX).is_none() {
        return;
    }
    const N: usize = 1024;
    let text = "1.234567890123456789E+123";
    let input = json!(vec![text; N]).to_string();
    let number: Number = text.parse().unwrap();
    let expected = json!(vec![number.clone(); N]);
    let fixer = Fixer::new(&json!({"items":{"type":"number"}})).unwrap();
    // Warm both validator and feature detection outside the measurement.
    assert!(matches!(fixer.fix(r#"["0.125"]"#), Outcome::Fixed { .. }));

    for _ in 0..3 {
        REQUESTS.with(|state| state.set(Some((0, 0))));
        let actual = fixer.fix(&input);
        let (count, bytes) = REQUESTS.with(|state| state.replace(None)).unwrap();
        assert_eq!(actual.value(), Some(&expected));
        assert!(matches!(actual, Outcome::Fixed { .. }));
        assert_eq!(actual.fixes().len(), N);
        for (index, fix) in actual.fixes().iter().enumerate() {
            assert_eq!(fix.path.as_str(), format!("/{index}"));
            assert_eq!(fix.kind, FixKind::StringToNumber);
            assert_eq!(fix.before, Some(json!(text)));
            assert_eq!(fix.after, Some(json!(number)));
        }
        eprintln!("numeric corrections={N} allocation requests={count} total bytes={bytes}");
        assert!(
            count < N * 6 + 256,
            "temporary spelling or capability probe allocated per conversion: {count}"
        );
    }
}
