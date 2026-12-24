use schemafix::{FixKind, Fixer, Outcome};
use serde_json::{Map, Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Count;
static CALLS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        BYTES.fetch_add(size, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

fn fixture() -> (Value, String, Value) {
    let mut properties = Map::new();
    let mut raw = Map::new();
    let mut expected = Map::new();
    for index in 0..24 {
        let name = format!("row_{index}");
        properties.insert(
            name.clone(),
            json!({
                "$id":format!("https://example.test/row/{index}"),
                "$defs":{"Code":{"type":"boolean"}},
                "properties":{
                    "first":{"anyOf":[{"$ref":"#/$defs/Code"},{"type":"null"}]},
                    "second":{"oneOf":[{"$ref":"#/$defs/Code"},{"type":"null"}]}
                }
            }),
        );
        raw.insert(name.clone(), json!({"first":"true","second":"false"}));
        expected.insert(name, json!({"first":true,"second":false}));
    }
    properties.insert(
        "root".into(),
        json!({"anyOf":[{"$ref":"#/$defs/Code"},{"type":"null"}]}),
    );
    raw.insert("root".into(), json!("5"));
    expected.insert("root".into(), json!(5));
    // Keep support for existing references into nonstandard extension keys:
    // they are outside the resource traversal, but root fallback covers them.
    properties.insert("extension".into(), json!({"$ref":"#/components/value"}));
    raw.insert("extension".into(), json!("7"));
    expected.insert("extension".into(), json!(7));
    (
        json!({
            "$defs":{"Code":{"type":"integer"}},
            "components":{"value":{"anyOf":[{"type":"integer"},{"type":"null"}]}},
            "properties":properties
        }),
        Value::Object(raw).to_string(),
        Value::Object(expected),
    )
}

#[test]
fn embedded_alternatives_are_compiled_only_in_their_final_scope() {
    let (schema, raw, expected) = fixture();
    // Warm any one-time validator/compiler initialization outside measurement.
    drop(Fixer::new(&schema).unwrap());
    CALLS.store(0, Relaxed);
    BYTES.store(0, Relaxed);
    let fixer = Fixer::new(&schema).unwrap();
    let calls = CALLS.load(Relaxed);
    let bytes = BYTES.load(Relaxed);
    eprintln!("whole Fixer::new: {calls} allocation calls, {bytes} bytes requested");
    let result = fixer.fix(&raw);
    assert!(matches!(result, Outcome::Fixed { .. }), "{result:?}");
    assert_eq!(result.value(), Some(&expected));
    assert_eq!(result.fixes().len(), 50);
    assert_eq!(
        result
            .fixes()
            .iter()
            .filter(|f| f.kind == FixKind::StringToBoolean)
            .count(),
        48
    );
    assert_eq!(
        result
            .fixes()
            .iter()
            .filter(|f| f.kind == FixKind::StringToNumber)
            .count(),
        2
    );
    assert!(matches!(
        fixer.fix(&expected.to_string()),
        Outcome::Valid { .. }
    ));
}
