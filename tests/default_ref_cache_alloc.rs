use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
struct Measure;
thread_local! {static COUNT:Cell<Option<usize>>=const{Cell::new(None)};}
fn count() {
    COUNT.with(|c| {
        if let Some(n) = c.get() {
            c.set(Some(n + 1));
        }
    });
}
unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(ptr, layout, n) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Measure = Measure;
fn measured(f: &Fixer, raw: &str) -> (Outcome, usize) {
    COUNT.with(|c| c.set(Some(0)));
    let out = f.fix(raw);
    (out, COUNT.with(|c| c.replace(None)).unwrap())
}
#[test]
fn repeated_required_defaults_cache_resolution() {
    let fixture = |reference: bool| {
        let property = |key: &str, default: bool| {
            if reference {
                json!({"$ref":format!("#/$defs/%{key}")})
            } else {
                json!({"type":"boolean","default":default})
            }
        };
        Fixer::new(&json!({"$defs":{"A":{"type":"boolean","default":true},"B":{"type":"boolean","default":false}},"type":"array","items":{"type":"object","required":["first","second"],"properties":{"first":property("41",true),"second":property("42",false)}}})).unwrap()
    };
    let direct = fixture(false);
    let encoded = fixture(true);
    let raw = json!(vec![json!({}); 1024]).to_string();
    let (before, control) = measured(&direct, &raw);
    let (after, actual) = measured(&encoded, &raw);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 2048);
    assert!(
        after
            .fixes()
            .iter()
            .all(|fix| fix.kind == FixKind::FillDefault)
    );
    eprintln!("direct={control}, encoded={actual}");
    assert!(
        actual <= control + 32,
        "repeated scoped references should not be repeatedly decoded"
    );
}

#[test]
fn scoped_defaults_keep_conflicts_and_missing_defaults_unfilled() {
    // Each property has a different reference chain. Repeated missing
    // fields must reuse only their own result, including a cached None.
    for (draft, legacy) in [
        ("https://json-schema.org/draft/2020-12/schema", false),
        ("http://json-schema.org/draft-07/schema#", true),
    ] {
        let schema = json!({
            "$schema":draft,
            "definitions":{
                "Count":{"type":"integer","default":7},
                "Alias":{"$ref":"#/definitions/%43ount","default":distinct(legacy)},
                "Missing":{"type":"integer"},
            },
            "type":"array",
            "items":{
                "type":"object",
                "required":["yes","choice","missing"],
                "properties":{
                    "yes":{"$ref":"#/definitions/%43ount"},
                    "choice":{"$ref":"#/definitions/%41lias"},
                    "missing":{"$ref":"#/definitions/%4dissing"},
                }
            }
        });
        let fixer = Fixer::new(&schema).unwrap();
        let raw = json!([{}, {"yes":5}, {"choice":9}, {"missing":12}]).to_string();
        for _ in 0..3 {
            let out = fixer.fix(&raw);
            assert!(matches!(out, Outcome::Invalid { .. }));
            let expected = if legacy {
                json!([{"yes":7,"choice":7},{"yes":5,"choice":7},{"yes":7,"choice":9},{"yes":7,"choice":7,"missing":12}])
            } else {
                json!([{"yes":7},{"yes":5},{"yes":7,"choice":9},{"yes":7,"missing":12}])
            };
            assert_eq!(out.value(), Some(&expected));
            assert_eq!(out.fixes().len(), if legacy { 6 } else { 3 });
            assert!(out.fixes().iter().all(|f| f.kind == FixKind::FillDefault
                && f.before.is_none()
                && f.after == Some(json!(7))));
        }
    }
}

fn distinct(legacy: bool) -> i32 {
    if legacy { 99 } else { 8 }
}

#[test]
fn same_fragment_in_distinct_resources_keeps_its_own_default() {
    let resource = |id: &str, default: i32| {
        json!({
            "$id":id,
            "$defs":{"Count":{"type":"integer","default":default}},
            "type":"array",
            "items":{
                "type":"object",
                "properties":{"number":{"$ref":"#/$defs/%43ount"}},
                "required":["number"],
            }
        })
    };
    let schema = json!({
        "$defs":{"Count":{"type":"integer","default":99}},
        "type":"object",
        "properties":{
            "left": resource("https://example.test/left", 1),
            "right": resource("https://example.test/right", 2)
        }
    });
    let fixer = Fixer::new(&schema).unwrap();
    let raw = r#"{"left":[{},{"number":10},{}],"right":[{},{"number":20},{}]}"#;
    let out = fixer.fix(raw);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(
        out.value(),
        Some(
            &json!({"left":[{"number":1},{"number":10},{"number":1}],"right":[{"number":2},{"number":20},{"number":2}]})
        )
    );
    assert_eq!(
        out.fixes()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        [
            "/left/0/number",
            "/left/2/number",
            "/right/0/number",
            "/right/2/number"
        ]
    );
}
