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
fn integer_string_children_move_the_audit_path() {
    let row = json!({"a/~": 123, "b": 42, "neg": -19, "large": u64::MAX, "text": "same"});
    let input = json!({"rows": vec![row; 256]}).to_string();
    let schema = json!({"properties":{"rows":{"items":{"properties":{
        "a/~":{"type":"string"}, "b":{"type":"string"}, "neg":{"type":"string"}, "large":{"type":"string"},
        "text":{"type":"string"}
    }}}}});
    let fixer = Fixer::new(&schema).unwrap();
    let (out, allocations) = measured(&fixer, &input);
    let expected = json!({"rows":vec![json!({"a/~":"123","b":"42","neg":"-19","large":u64::MAX.to_string(),"text":"same"});256]});
    assert_eq!(out.value(), Some(&expected));
    assert_eq!(out.fixes().len(), 1024);
    let (rows, remainder) = out.fixes().as_chunks::<4>();
    assert!(remainder.is_empty());
    for (i, fixes) in rows.iter().enumerate() {
        for (f, key, old, new) in [
            (&fixes[0], "a~1~0", json!(123), json!("123")),
            (&fixes[1], "b", json!(42), json!("42")),
            (
                &fixes[2],
                "large",
                json!(u64::MAX),
                json!(u64::MAX.to_string()),
            ),
            (&fixes[3], "neg", json!(-19), json!("-19")),
        ] {
            assert_eq!(f.kind, FixKind::NumberToString);
            assert_eq!(f.path.as_str(), format!("/rows/{i}/{key}"));
            assert_eq!(f.before, Some(old));
            assert_eq!(f.after, Some(new));
        }
    }
    assert!(matches!(out, Outcome::Fixed { .. }));
    eprintln!("integer string child allocations: {allocations}");
    assert!(allocations < 5500, "{allocations}");

    let array = Fixer::new(&json!({"items":{"type":"string","minLength":2}})).unwrap();
    let out = array.fix(r#"[10,-19,"keep",1.25,null,[7]]"#);
    assert_eq!(
        out.value(),
        Some(&json!(["10", "-19", "keep", 1.25, null, "7"]))
    );
    assert!(matches!(out, Outcome::Invalid { ref errors, .. } if errors.len() == 3));
    assert_eq!(
        out.fixes()
            .iter()
            .map(|fix| (fix.path.as_str(), fix.kind))
            .collect::<Vec<_>>(),
        [
            ("/0", FixKind::NumberToString),
            ("/1", FixKind::NumberToString),
            ("/5", FixKind::UnwrapSingleton),
            ("/5", FixKind::NumberToString)
        ]
    );
    let union = Fixer::new(&json!({"items":{"type":["string","integer"]}})).unwrap();
    assert!(matches!(union.fix(r#"[10,"keep"]"#), Outcome::Valid { .. }));
    let typed = Fixer::new(&json!({"items":{"type":"string","enum":["10"]}})).unwrap();
    assert!(matches!(typed.fix("[10]"), Outcome::Fixed { .. }));
}
