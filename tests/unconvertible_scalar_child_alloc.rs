use schemafix::{FixKind, Fixer, Outcome};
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
fn nonconvertible_scalar_leaves_need_no_correction_pointer() {
    let fixer = Fixer::new(&json!({"items":{"type":"string"}})).unwrap();
    let row = json!([1.25, null, false, {}, [], [7]]);
    let mut values = Vec::new();
    for _ in 0..256 {
        values.extend(row.as_array().unwrap()[..4].iter().cloned());
    }
    values.extend(row.as_array().unwrap()[4..].iter().cloned());
    let raw = json!(values).to_string();
    let (out, allocations) = measured(&fixer, &raw);
    values[1025] = json!("7");
    assert_eq!(out.value(), Some(&json!(values)));
    assert_eq!(
        out.fixes()
            .iter()
            .map(|f| (f.path.as_str(), f.kind))
            .collect::<Vec<_>>(),
        [
            ("/1025", FixKind::UnwrapSingleton),
            ("/1025", FixKind::NumberToString)
        ]
    );
    let Outcome::Invalid { errors, .. } = &out else {
        panic!("expected invalid unchanged leaves");
    };
    assert_eq!(errors.len(), 1025);
    for (index, error) in errors.iter().enumerate() {
        assert_eq!(error.path.as_str(), format!("/{index}"));
    }
    eprintln!("invalid scalar leaves total allocations: {allocations}");
    assert!(allocations < 6700, "{allocations}");
}

#[test]
fn fast_leaf_and_full_traversal_agree_on_values_audit_and_errors() {
    let cases = json!([1, -1, 1.25, null, false, {}, [], [7], ["7"], "7", "true", "null", [1, 2], [[7]], {"a": 1}]);
    for leaf in ["string", "number", "integer", "null", "boolean"] {
        let fast = json!({"items":{"type":leaf}});
        let reference = json!({"items":{"type":leaf, "x-reference-control":true}});
        let raw = cases.to_string();
        let before = Fixer::new(&reference).unwrap().fix(&raw);
        let after = Fixer::new(&fast).unwrap().fix(&raw);
        assert_eq!(format!("{before:?}"), format!("{after:?}"));
        let fast = json!({"additionalProperties":{"type":leaf}});
        let reference = json!({"additionalProperties":{"type":leaf, "x-reference-control":true}});
        let map = cases
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, value)| (format!("é/~{i:02}"), value.clone()))
            .collect::<serde_json::Map<_, _>>();
        let raw = json!(map).to_string();
        let before = Fixer::new(&reference).unwrap().fix(&raw);
        let after = Fixer::new(&fast).unwrap().fix(&raw);
        assert_eq!(format!("{before:?}"), format!("{after:?}"));
    }
}
