use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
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
    // Keep measurement confined to the calling test thread.
    ALLOCS.set(Some(0));
    let result = fixer.fix(raw);
    let calls = ALLOCS.replace(None).unwrap();
    (result, calls)
}

#[test]
fn single_key_objects_in_examples_and_answers_do_not_need_a_hash_table_each() {
    let schema = json!({"type":"object","required":["n"]});
    let plain = Fixer::new(&schema).unwrap();
    let selected = Fixer::new(&schema).unwrap().with_unique_object();
    let records = json!(vec![json!({"tag":"example"}); 1024]);

    // Selection must scan the full first example for duplicate keys even
    // when the two later valid answers make the final result ambiguous.
    let raw = format!("Example: {records}\n{{\"n\":1}}\n{{\"n\":2}}");
    let (expected, baseline) = measured(&plain, &raw);
    let (actual, opted) = measured(&selected, &raw);
    assert!(matches!(expected, Outcome::Invalid { .. }));
    assert_eq!(actual, expected);
    eprintln!("singleton example: plain={baseline}, selected={opted}");

    // Conversely, check thousands of singleton objects in the selected
    // record while preserving the exact extraction audit and result.
    let answer = json!({"n":1,"records":records}).to_string();
    let raw = format!("{{}}\n{answer}");
    let (expected, direct) = measured(&plain, &answer);
    let (actual, selected_allocs) = measured(&selected, &raw);
    assert_eq!(actual.value(), expected.value());
    assert_eq!(actual.fixes().len(), 1);
    let audit = &actual.fixes()[0];
    assert_eq!(audit.kind, FixKind::ExtractJson);
    assert_eq!(audit.path.as_str(), "");
    assert_eq!(audit.before, Some(json!(raw)));
    assert_eq!(audit.after, Some(json!(answer)));
    eprintln!("singleton answer: direct={direct}, selected={selected_allocs}");

    // Permit fixed overhead for short records, duplicate checking, and
    // extraction bookkeeping, but not a table per singleton object.
    assert!(opted <= baseline + 128, "{baseline} -> {opted}");
    assert!(
        selected_allocs <= direct + 128,
        "{direct} -> {selected_allocs}"
    );
}

#[test]
fn duplicate_detection_retains_scope_decoding_and_ambiguity() {
    let schema = json!({"type":"object","required":["n"]});
    let plain = Fixer::new(&schema).unwrap();
    let selected = Fixer::new(&schema).unwrap().with_unique_object();

    for raw in [
        r#"{"a":1,"a":2}"#,
        r#"{"a":1,"\u0061":2}"#,
        r#"{"🦀":1,"\uD83E\uDD80":2}"#,
        r#"{"a":1,"b":2,"c":3,"a":4}"#,
        r#"{"a":{"inner":[{"x":1,"x":2}]}}"#,
        r#"{"a\n":1,"a\u000a":2}"#,
    ] {
        let first = format!("{raw}\n{{\"n\":1}}");
        let later = format!("{{}}\n{{\"n\":1,\"bad\":{raw}}}");
        for doc in [first, later] {
            assert_eq!(selected.fix(&doc), plain.fix(&doc), "{doc}");
        }
    }
    for child in [
        r#"[{},{"k":1},{"k":2},{"k":3}]"#,
        r#"{"a":1,"b":2,"child":{"a":3,"b":4}}"#,
        r#"{"🦀":1,"b":2,"c":3,"z":4}"#,
        r#"{"a\n":1,"a":2,"a\\":3}"#,
        r#"{"k":"value: \"key\"", "child":[{"k":"same key"}]}"#,
    ] {
        let raw = format!("{{}}\n{{\"n\":1,\"child\":{child}}}");
        let got = selected.fix(&raw);
        assert!(matches!(got, Outcome::Fixed { .. }), "{raw}");
        assert_eq!(got.fixes().len(), 1);
    }
}
