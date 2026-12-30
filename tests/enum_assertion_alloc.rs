use schemafix::FixKind;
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
fn enum_with_assertions_avoids_unused_child_paths() {
    let raw = json!({
        "rows":vec![json!({"mode":"ON","extra":"OFF","count":"7"});1024],
        "modes":vec!["ON";1024],
    })
    .to_string();
    let schema = |enumeration| {
        json!({"properties":{
            "rows":{"items":{"properties":{"mode":enumeration,"count":{"type":"integer"}},
                            "additionalProperties":enumeration}},
            "modes":{"items":enumeration}
        }})
    };
    let plain = Fixer::new(&schema(json!({"enum":["ON","OFF"]}))).unwrap();
    let asserted = Fixer::new(&schema(json!({"enum":["ON","OFF"],"minLength":2}))).unwrap();
    let (before, baseline) = measured(&plain, &raw);
    let (after, actual) = measured(&asserted, &raw);
    assert_eq!(after, before);
    assert_eq!(after.fixes().len(), 1024);
    eprintln!("plain enum allocations: {baseline}; asserted enum allocations: {actual}");
    assert_eq!(actual, baseline);
}

#[test]
fn enum_assertions_preserve_correction_and_validation() {
    let fixer = Fixer::new(&json!({"items":{"enum":["ON","OFF"],"maxLength":2}})).unwrap();
    let out = fixer.fix(r#"["on","off","unknown"]"#);
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(out.value(), Some(&json!(["ON", "OFF", "unknown"])));
    assert_eq!(out.fixes().len(), 2);
    assert!(out.fixes().iter().all(|f| f.kind == FixKind::EnumCase));
    let branch = Fixer::new(
        &json!({"items":{"anyOf":[{"enum":["ON","OFF"],"maxLength":2},{"type":"integer"}]}}),
    )
    .unwrap();
    let out = branch.fix(r#"["on","off","7"]"#);
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(out.value(), Some(&json!(["ON", "off", 7])));
    assert_eq!(out.fixes().len(), 2);
}
