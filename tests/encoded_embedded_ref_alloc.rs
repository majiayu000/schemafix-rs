use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

fn measured(fixer: &Fixer, input: &str) -> (Outcome, usize) {
    let before = ALLOCATIONS.load(Relaxed);
    let out = fixer.fix(input);
    (out, ALLOCATIONS.load(Relaxed) - before)
}

#[test]
fn repeated_encoded_embedded_item_refs_reuse_target_scope() {
    let make_fixer = |reference: &str| {
        Fixer::new(&json!({
            "$defs": {"Row": {"$id": "row", "properties": {"boolean": {"type": "boolean"}}}},
            "type": "array",
            "items": {"$ref": reference}
        }))
        .unwrap()
    };
    let plain = make_fixer("#/$defs/Row/properties/boolean");
    let encoded = make_fixer("#/$defs/%52ow/properties/%62oolean");
    let raw = json!(vec!["true"; 1024]).to_string();
    let (expected, plain_allocations) = measured(&plain, &raw);
    let (actual, encoded_allocations) = measured(&encoded, &raw);
    assert_eq!(actual.value(), Some(&json!(vec![true; 1024])));
    assert_eq!(actual.value(), expected.value());
    assert_eq!(actual.fixes(), expected.fixes());
    assert!(
        actual
            .fixes()
            .iter()
            .all(|fix| fix.kind == FixKind::StringToBoolean)
    );
    println!("plain={plain_allocations}, encoded={encoded_allocations}");

    // A reference entering a nested resource must retain that scope for
    // chained references, not accidentally resolve against the outer root.
    let make_scoped = |reference: &str| {
        Fixer::new(&json!({
            "$defs": {
                "Flag": {"type": "integer"},
                "Row": {
                    "$id": "row",
                    "$defs": {"Flag": {"type": "boolean"}},
                    "properties": {"code": {"$ref": "#/$defs/Flag"}}
                }
            },
            "type": "array",
            "items": {"$ref": reference}
        }))
        .unwrap()
    };
    let scoped_plain = make_scoped("#/$defs/Row/properties/code");
    let scoped_encoded = make_scoped("#/$defs/%52ow/properties/%63ode");
    let raw = r#"["true","false","TRUE","FALSE"]"#;
    let expected = scoped_plain.fix(raw);
    let actual = scoped_encoded.fix(raw);
    assert_eq!(actual, expected);
    assert_eq!(actual.value(), Some(&json!([true, false, true, false])));

    assert!(
        encoded_allocations <= plain_allocations + 4,
        "encoded item references repeatedly allocate: {encoded_allocations} vs {plain_allocations}"
    );
}
