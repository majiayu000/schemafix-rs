use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == PAYLOAD {
            ALLOCATIONS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size == PAYLOAD {
            ALLOCATIONS.fetch_add(1, Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

const PAYLOAD: usize = 4_093;

fn compile(schema: &serde_json::Value) -> (Fixer, usize) {
    drop(Fixer::new(schema).unwrap());
    let before = ALLOCATIONS.load(Relaxed);
    let fixer = Fixer::new(schema).unwrap();
    (fixer, ALLOCATIONS.load(Relaxed) - before)
}

#[test]
fn standalone_branches_borrow_nested_descriptions_without_inherited_fields() {
    let description = "x".repeat(PAYLOAD);
    let mut properties = serde_json::Map::new();
    let mut raw = serde_json::Map::new();
    let mut expected = serde_json::Map::new();
    for index in 0..32 {
        let name = format!("row{index:02}");
        let keyword = if index % 2 == 0 { "anyOf" } else { "oneOf" };
        properties.insert(name.clone(), json!({(keyword):[
            {"type":"object","properties":{"code":{"type":"integer","description":description}}},
            {"type":"null"}
        ]}));
        raw.insert(name.clone(), json!({"code":"42"}));
        expected.insert(name, json!({"code":42}));
    }
    let schema = json!({"properties":properties});
    // An empty definitions map changes no constraints, but still requires
    // augmenting the standalone branch. Count description-sized allocations
    // rather than relying on validator internals or a total allocation budget.
    let mut inherited = schema.clone();
    inherited["$defs"] = json!({});
    let (direct, observed) = compile(&schema);
    let (augmented, control) = compile(&inherited);

    let input = json!(raw).to_string();
    let out = direct.fix(&input);
    let reference = augmented.fix(&input);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!(expected)));
    assert_eq!(out.value(), reference.value());
    assert_eq!(out.fixes(), reference.fixes());
    assert_eq!(out.fixes().len(), 32);
    for (index, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/row{index:02}/code"));
        assert_eq!(fix.kind, FixKind::StringToNumber);
    }
    assert!(matches!(
        direct.fix(&json!(expected).to_string()),
        Outcome::Valid { .. }
    ));
    eprintln!("Fixer::new description-sized allocations: {observed} vs {control} inherited");
    assert!(observed + 32 <= control);
}
