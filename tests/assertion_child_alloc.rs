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

#[test]
fn validation_only_subschemas_skip_child_paths_but_still_validate() {
    let schema = |child| json!({"properties":{"rows":{"items":child},"count":{"type":"integer"}}});
    let plain = Fixer::new(&schema(json!({}))).unwrap();
    let mut counts = Vec::new();
    for (child, valid, invalid) in [
        (
            json!({"if":{"type":"string"},"then":{"minLength":2},"else":{"minimum":1}}),
            json!("ok"),
            json!("x"),
        ),
        (
            json!({"prefixItems":[{"type":"integer"}]}),
            json!([7]),
            json!(["7"]),
        ),
        (
            json!({"dependentSchemas":{"a":{"required":["b"]}}}),
            json!({"a":1,"b":2}),
            json!({"a":1}),
        ),
        (
            json!({"patternProperties":{"^n":{"type":"integer"}}}),
            json!({"n":1}),
            json!({"n":"1"}),
        ),
    ] {
        let constrained = Fixer::new(&schema(child.clone())).unwrap();
        let input = json!({"rows":vec![valid;1024], "count":"7"}).to_string();
        let (before, baseline) = measured(&plain, &input);
        let (after, actual) = measured(&constrained, &input);
        assert!(matches!(after, Outcome::Fixed { .. }));
        assert_eq!(after.value(), before.value());
        assert_eq!(after.fixes(), before.fixes());
        assert_eq!(after.fixes().len(), 1);
        let bad = json!({"rows":[invalid],"count":"7"});
        let out = constrained.fix(&bad.to_string());
        assert!(matches!(out, Outcome::Invalid { .. }));
        assert_eq!(out.value().unwrap()["rows"], bad["rows"]);
        assert_eq!(out.fixes().len(), 1);
        eprintln!("{child}: {actual} vs {baseline}");
        counts.push((actual, baseline));
    }
    assert!(
        counts.iter().all(|(actual, baseline)| actual == baseline),
        "{counts:?}"
    );
}

#[test]
fn validation_only_siblings_do_not_suppress_corrections() {
    let fixer = Fixer::new(&json!({"items":{
        "prefixItems":[{"type":"string"}],"items":{"type":"integer"}
    }}))
    .unwrap();
    let out = fixer.fix(r#"[["07","7"]]"#);
    assert_eq!(out.value(), Some(&json!([["07", 7]])));
    assert_eq!(out.fixes()[0].path.as_str(), "/0/1");

    let fixer = Fixer::new(&json!({"properties":{"row":{
        "patternProperties":{"^raw":{"type":"string"}},
        "properties":{"n":{"type":"integer"}}
    }}}))
    .unwrap();
    let out = fixer.fix(r#"{"row":{"raw":"07","n":"7"}}"#);
    assert_eq!(out.value(), Some(&json!({"row":{"raw":"07","n":7}})));
    assert_eq!(out.fixes()[0].path.as_str(), "/row/n");
}

#[test]
fn conditional_branches_still_constrain_selection() {
    for keyword in ["anyOf", "oneOf"] {
        let fixer = Fixer::new(&json!({(keyword):[
            {"if":{"type":"string"}, "then":{"const":"KEEP"}, "else":false},
            {"type":"integer","if":{"type":"integer"},"then":{"minimum":3}}
        ]}))
        .unwrap();
        assert!(matches!(fixer.fix(r#""KEEP""#), Outcome::Valid { .. }));
        let good = fixer.fix(r#""7""#);
        assert!(matches!(good, Outcome::Fixed { .. }));
        assert_eq!(good.value(), Some(&json!(7)));
        let bad = fixer.fix(r#""1""#);
        assert!(matches!(bad, Outcome::Invalid { .. }));
        assert!(bad.fixes().is_empty());
    }
}
