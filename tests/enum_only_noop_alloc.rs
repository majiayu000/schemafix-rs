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
fn enum_only_non_strings_do_not_allocate_correction_paths() {
    let input = json!({
        "rows": vec![json!({"é/~": 7, "extra": true, "count": "7"}); 1024],
        "numbers": vec![7; 1024]
    })
    .to_string();
    let schema = |enumeration| {
        json!({"properties":{
            "rows":{"items":{"properties":{"é/~":enumeration,"count":{"type":"integer"}},
                             "additionalProperties":enumeration}},
            "numbers":{"items":enumeration}
        }})
    };
    let control = Fixer::new(&schema(json!({}))).unwrap();
    let enumeration = Fixer::new(&schema(
        json!({"enum":[7,true,"TEXT"],"description":"Keep"}),
    ))
    .unwrap();
    let (before, baseline) = measured(&control, &input);
    let (after, actual) = measured(&enumeration, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 1024);
    eprintln!("non-string enum allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
}

#[test]
fn enum_only_skip_keeps_string_correction_and_validation() {
    let fixer = Fixer::new(&json!({"items":{"enum":[7,true,"TEXT"]}})).unwrap();
    let out = fixer.fix(r#"[7,true,"text"]"#);
    assert_eq!(out.value(), Some(&json!([7, true, "TEXT"])));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::EnumCase);
    let invalid = fixer.fix(r#"[8,"text"]"#);
    assert!(matches!(invalid, Outcome::Invalid { .. }));
    assert_eq!(invalid.value(), Some(&json!([8, "TEXT"])));
    assert_eq!(invalid.fixes().len(), 1);
    let typed = Fixer::new(&json!({"items":{"enum":["TEXT"],"type":"string"}})).unwrap();
    let out = typed.fix(r#"[["text"]]"#);
    assert_eq!(out.value(), Some(&json!(["TEXT"])));
    assert_eq!(out.fixes().len(), 2);
}

#[test]
fn enum_only_matching_strings_do_not_allocate_correction_paths() {
    let input = json!({
        "rows": vec![json!({"é/~": "TEXT", "extra": "UP", "count": "7"}); 1024],
        "strings": vec!["TEXT"; 1024]
    })
    .to_string();
    let schema = |enumeration| {
        json!({"properties":{
            "rows":{"items":{"properties":{"é/~":enumeration,"count":{"type":"integer"}},
                             "additionalProperties":enumeration}},
            "strings":{"items":enumeration}
        }})
    };
    let control = Fixer::new(&schema(json!({}))).unwrap();
    let enumeration =
        Fixer::new(&schema(json!({"enum":["TEXT","UP"],"description":"Keep"}))).unwrap();
    let (before, baseline) = measured(&control, &input);
    let (after, actual) = measured(&enumeration, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    eprintln!("matching string enum allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
}

#[test]
fn enum_only_lazy_paths_keep_exact_case_ambiguity_and_audit() {
    let fixer = Fixer::new(&json!({
        "properties":{"é/~":{"enum":["ON","on","UP","UP"]}},
        "additionalProperties":{"enum":["ON","on","UP","UP"]}
    }))
    .unwrap();
    let out = fixer.fix(r#"{"é/~":"up","exact":"ON","ambiguous":"On","missing":"no"}"#);
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(
        out.value(),
        Some(&json!({"é/~":"UP","exact":"ON","ambiguous":"On","missing":"no"}))
    );
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].path.as_str(), "/é~1~0");
    assert_eq!(out.fixes()[0].kind, FixKind::EnumCase);
}
