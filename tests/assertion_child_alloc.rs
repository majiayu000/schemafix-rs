use schemafix::{Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(n) = count.get() {
            count.set(Some(n + 1));
        }
    });
}

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_allocation();
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

fn measured(fixer: &Fixer, input: &str) -> (Outcome, usize) {
    ALLOCATIONS.with(|count| count.set(Some(0)));
    let out = fixer.fix(input);
    (out, ALLOCATIONS.with(|count| count.replace(None)).unwrap())
}

#[test]
fn assertion_only_items_skip_unused_correction_paths() {
    let input = json!({"items": vec!["07";1024],"count":"7"}).to_string();
    let schema = |child| json!({"properties":{"items":{"items":child},"count":{"type":"integer"}}});
    let plain = Fixer::new(&schema(json!({}))).unwrap();
    let constrained = Fixer::new(&schema(
        json!({"minLength":2,"pattern":"^[0-9]+$","not":{"const":"00"}}),
    ))
    .unwrap();
    let (before, baseline) = measured(&plain, &input);
    let (after, actual) = measured(&constrained, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 1);
    assert!(matches!(
        constrained.fix(r#"{"items":["00"],"count":"7"}"#),
        Outcome::Invalid { .. }
    ));
    eprintln!("assertion-only items allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
}

#[test]
fn assertion_only_properties_skip_unused_correction_paths() {
    let input = json!({"rows":vec![json!({"é/~":7,"extra":9,"count":"7"});512]}).to_string();
    let schema = |child| json!({"properties":{"rows":{"items":{"properties":{"é/~":child,"count":{"type":"integer"}},"additionalProperties":child}}}});
    let plain = Fixer::new(&schema(json!({}))).unwrap();
    let constrained = Fixer::new(&schema(json!({"minimum":5,"maximum":10}))).unwrap();
    let (before, baseline) = measured(&plain, &input);
    let (after, actual) = measured(&constrained, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 512);
    assert!(matches!(
        constrained.fix(r#"{"rows":[{"é/~":2,"extra":9,"count":"7"}]}"#),
        Outcome::Invalid { .. }
    ));
    let mixed = Fixer::new(&schema(json!({"enum":["YES"],"minLength":2}))).unwrap();
    assert_eq!(
        mixed
            .fix(r#"{"rows":[{"é/~":"yes","extra":"yes","count":"7"}]}"#)
            .value(),
        Some(&json!({"rows":[{"é/~":"YES","extra":"YES","count":7}]}))
    );
    eprintln!("assertion-only property allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
}
