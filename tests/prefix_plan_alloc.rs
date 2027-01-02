use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Value, json};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Tracker;
thread_local! { static ALLOCS: Cell<Option<usize>> = const { Cell::new(None) }; }
#[global_allocator]
static ALLOC: Tracker = Tracker;
fn record() {
    let _ = ALLOCS.try_with(|cell| {
        if let Some(n) = cell.get() {
            cell.set(Some(n + 1));
        }
    });
}
unsafe impl GlobalAlloc for Tracker {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record();
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
fn measured(fixer: &Fixer, raw: &str) -> (Outcome, usize) {
    ALLOCS.set(Some(0));
    let result = fixer.fix(raw);
    let calls = ALLOCS.replace(None).unwrap();
    (result, calls)
}

#[test]
fn repeated_irrelevant_records_are_not_visited_by_the_opt_in_pass() {
    let row = json!({"name":"unchanged","nested":[{"id":1},{"id":2}]});
    let rows = vec![row; 1024];
    let row_schema = json!({"type":"object","properties":{
        "name":{"type":"string"},
        "nested":{"type":"array","items":{"type":"object","properties":{"id":{"type":"integer"}}}}
    }});
    let schema = json!({"type":"object","required":["missing"],"properties":{
        "rows":{"type":"array","items":row_schema},
        "a~/":{"prefixItems":[{"type":"integer"}]}
    }});
    let plain = Fixer::new(&schema).unwrap();
    let enabled = Fixer::new(&schema).unwrap().with_prefix_integers();
    // An unrelated required property means the attempted tuple edit must be
    // rolled back, so the final outcome including diagnostics equals plain.
    let raw = json!({"rows":rows,"a~/":["7"]}).to_string();
    let (expected, baseline) = measured(&plain, &raw);
    let (actual, opted) = measured(&enabled, &raw);
    assert_eq!(actual, expected);
    assert!(matches!(actual, Outcome::Invalid { .. }));
    // A single tuple attempt and validation may have small fixed overhead;
    // they must not allocate an extra path for every unrelated record.
    eprintln!("large sibling (plain, opted): {baseline}, {opted}");
    assert!(opted < baseline + 64, "{baseline}, {opted}");

    // With no reachable tuple whatsoever, the opt-in pass has no added
    // allocations even when the input is invalid.
    let mut no_tuple = schema;
    no_tuple["properties"]
        .as_object_mut()
        .unwrap()
        .remove("a~/");
    let plain = Fixer::new(&no_tuple).unwrap();
    let enabled = Fixer::new(&no_tuple).unwrap().with_prefix_integers();
    let (expected, baseline) = measured(&plain, &raw);
    let (actual, opted) = measured(&enabled, &raw);
    assert_eq!(actual, expected);
    eprintln!("no reachable tuple (plain, opted): {baseline}, {opted}");
    assert_eq!(opted, baseline);
}

#[test]
fn reachable_schema_edges_and_escaped_audit_paths_survive() {
    let schema = json!({"properties":{
        "a~/":{"items":{"additionalProperties":{"prefixItems":[{"type":"integer"}]}}},
        "b":{"prefixItems":[{"prefixItems":[{"type":"integer"}]},{"type":"integer"}]},
        "c":{"prefixItems":[{"type":"string"}],"items":{"prefixItems":[{"type":"integer"}]}}
    }});
    let raw = r#"{"a~/":[{"x/y~":["7"]}],"b":[["8"],"9"],"c":["keep",["10"]]}"#;
    let fixer = Fixer::new(&schema).unwrap().with_prefix_integers();
    let result = fixer.fix(raw);
    assert_eq!(
        result.value(),
        Some(&json!({"a~/":[{"x/y~":[7]}],"b":[[8],9],"c":["keep",[10]]}))
    );
    let fixes: Vec<_> = result
        .fixes()
        .iter()
        .map(|f| (f.path.as_str(), f.kind))
        .collect();
    assert_eq!(
        fixes,
        vec![
            ("/a~0~1/0/x~1y~0/0", FixKind::StringToNumber),
            ("/b/0/0", FixKind::StringToNumber),
            ("/b/1", FixKind::StringToNumber),
            ("/c/1/0", FixKind::StringToNumber)
        ]
    );
    assert!(matches!(
        fixer.fix(&result.value().unwrap_or(&Value::Null).to_string()),
        Outcome::Valid { .. }
    ));
}
