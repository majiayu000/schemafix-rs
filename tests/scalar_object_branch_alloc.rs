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
fn object_rejected_by_scalar_branch_needs_no_trial_clone() {
    let raw = json!({"items":vec![json!({"label":"ordinary","count":"7"});512]}).to_string();
    let schema = |first| json!({"properties":{"items":{"items":{"anyOf":[first,{"properties":{"count":{"type":"integer"}}}]}}}});
    let (control, baseline) = measured(&Fixer::new(&schema(json!(false))).unwrap(), &raw);
    let (out, actual) = measured(
        &Fixer::new(&schema(json!({"type":"boolean"}))).unwrap(),
        &raw,
    );
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), control.value());
    assert_eq!(out.fixes(), control.fixes());
    assert_eq!(out.fixes().len(), 512);
    eprintln!("scalar branch {actual}; false control {baseline}");
    assert!(actual <= baseline + 10, "{actual} vs {baseline}");
}

#[test]
fn object_scalar_alternatives_keep_valid_corrections() {
    for kind in ["null", "boolean", "integer", "number", "string"] {
        let schema = json!({"anyOf":[{"type":kind},{"properties":{"count":{"type":"integer"}}}]});
        let out = Fixer::new(&schema).unwrap().fix(r#"{"count":"7"}"#);
        assert_eq!(out.value(), Some(&json!({"count":7})));
        assert_eq!(out.fixes().len(), 1);
    }
    let schema = json!({"anyOf":[{"type":"array"},{"type":"boolean"}]});
    assert_eq!(
        Fixer::new(&schema).unwrap().fix(r#"{"count":7}"#).value(),
        Some(&json!([{"count":7}]))
    );
}

#[test]
fn multi_record_array_skips_rejected_leaf_trials() {
    let mut rows = vec![json!({"label":"ordinary","count":7}); 256];
    rows[255]["count"] = json!("8");
    let raw = serde_json::to_string(&rows).unwrap();
    rows[255]["count"] = json!(8);
    let expected = serde_json::Value::Array(rows);
    let mut counts = Vec::new();
    for keyword in ["anyOf", "oneOf"] {
        let schema = |first| {
            json!({(keyword):[
                first,
                {"type":"array","items":{"type":"object","properties":{"count":{"type":"integer"}}}}
            ]})
        };
        let (control, baseline) = measured(&Fixer::new(&schema(json!(false))).unwrap(), &raw);
        let (out, actual) = measured(
            &Fixer::new(&schema(json!({"type":["object","null"]}))).unwrap(),
            &raw,
        );
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.value(), Some(&expected));
        assert_eq!(out.fixes(), control.fixes());
        assert_eq!(out.fixes().len(), 1);
        eprintln!("{keyword}: rejected leaf {actual}; false control {baseline}");
        counts.push((actual, baseline));
    }
    for (actual, baseline) in counts {
        assert!(actual <= baseline + 10, "{actual} vs {baseline}");
    }
}

#[test]
fn singleton_leaf_trials_can_still_unwrap_and_convert() {
    for keyword in ["anyOf", "oneOf"] {
        let schema = json!({(keyword):[{"type":["integer","null"]},{"type":"boolean"}]});
        let fixer = Fixer::new(&schema).unwrap();
        let out = fixer.fix(r#"["7"]"#);
        assert_eq!(out.value(), Some(&json!(7)));
        assert_eq!(out.fixes().len(), 2);
        for raw in ["[]", "[7,8]"] {
            assert!(matches!(fixer.fix(raw), Outcome::Invalid { .. }));
        }
    }
}
