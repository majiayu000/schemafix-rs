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
fn matching_leaf_types_do_not_allocate_correction_paths() {
    let input = json!({
        "rows": vec![json!({"é/~": "keep", "extra": "keep", "count": "7"}); 1024],
        "numbers": (0..1024).collect::<Vec<_>>()
    })
    .to_string();
    let schema = |string, number| {
        json!({"properties":{
            "rows":{"items":{"properties":{"é/~":string,"count":{"type":"integer"}},
                              "additionalProperties":string}},
            "numbers":{"items":number}
        }})
    };
    let empty = Fixer::new(&schema(json!({}), json!({}))).unwrap();
    let typed = Fixer::new(&schema(
        json!({"type":"string","description":"Keep"}),
        json!({"type":"integer","const":0}),
    ))
    .unwrap();
    // Use a matching integer schema as the measured comparison; a const is
    // separately checked below as part of the untouched validation contract.
    let matching = Fixer::new(&schema(
        json!({"type":"string","description":"Keep"}),
        json!({"type":"integer"}),
    ))
    .unwrap();
    let (before, baseline) = measured(&empty, &input);
    let (after, actual) = measured(&matching, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 1024);
    assert!(matches!(typed.fix(&input), Outcome::Invalid { .. }));
    eprintln!("matching leaf type allocations: {actual}; empty control: {baseline}");
    assert_eq!(actual, baseline);
}

#[test]
fn nonmatching_types_and_other_keywords_still_correct() {
    for (schema, raw, expected) in [
        (
            json!({"items":{"type":"integer"}}),
            r#"[1,"2",3]"#,
            json!([1, 2, 3]),
        ),
        (
            json!({"properties":{"x":{"type":"object","properties":{"n":{"type":"integer"}}}}}),
            r#"{"x":{"n":"7"}}"#,
            json!({"x":{"n":7}}),
        ),
        (
            json!({"items":{"type":"string","enum":["TEXT"]}}),
            r#"["text"]"#,
            json!(["TEXT"]),
        ),
        (
            json!({"items":{"type":"integer","const":7}}),
            r#"["7"]"#,
            json!([7]),
        ),
        (
            json!({"additionalProperties":{"type":"array","items":{"type":"integer"}}}),
            r#"{"x":["7"]}"#,
            json!({"x":[7]}),
        ),
    ] {
        let fixed = Fixer::new(&schema).unwrap().fix(raw);
        assert!(matches!(fixed, Outcome::Fixed { .. }));
        assert_eq!(fixed.value(), Some(&expected));
        assert_eq!(fixed.fixes().len(), 1);
    }
}
