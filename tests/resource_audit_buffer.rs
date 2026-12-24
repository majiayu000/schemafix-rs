use schemafix::{Fix, FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == 4 * std::mem::size_of::<Fix>() {
            CALLS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size == 4 * std::mem::size_of::<Fix>() {
            CALLS.fetch_add(1, Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

#[test]
fn repeated_resource_corrections_share_audit_storage() {
    const COUNT: usize = 1024;
    for draft in [
        "http://json-schema.org/draft-07/schema#",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        let schema = json!({
            "$schema": draft,
            "$id": "https://example.test/root",
            "type": "array",
            "items": {
                "$id": "row",
                "type": "object",
                "properties": {
                    "flag": {"type":"boolean"},
                    "nested": {"$id":"nested","type":"integer"}
                }
            }
        });
        let fixer = Fixer::new(&schema).unwrap();
        let input = json!(vec![json!({"flag":"TRUE","nested":"7"}); COUNT]).to_string();
        let before = CALLS.load(Relaxed);
        let out = fixer.fix(&input);
        let calls = CALLS.load(Relaxed) - before;
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(
            out.value(),
            Some(&json!(vec![json!({"flag":true,"nested":7}); COUNT]))
        );
        assert_eq!(out.fixes().len(), 2 * COUNT);
        for (i, pair) in out.fixes().as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(pair[0].path.as_str(), format!("/{i}/flag"));
            assert_eq!(pair[0].kind, FixKind::StringToBoolean);
            assert_eq!(pair[0].before, Some(json!("TRUE")));
            assert_eq!(pair[0].after, Some(json!(true)));
            assert_eq!(pair[1].path.as_str(), format!("/{i}/nested"));
            assert_eq!(pair[1].kind, FixKind::StringToNumber);
            assert_eq!(pair[1].before, Some(json!("7")));
            assert_eq!(pair[1].after, Some(json!(7)));
        }
        let unchanged = fixer.fix(r#"[{"flag":true,"nested":7}]"#);
        assert!(matches!(unchanged, Outcome::Valid { .. }));
        let invalid =
            fixer.fix(r#"[{"flag":"TRUE","nested":"bad"},{"flag":"FALSE","nested":"9"}]"#);
        assert!(matches!(invalid, Outcome::Invalid { .. }));
        assert_eq!(
            invalid.value(),
            Some(&json!([{"flag":true,"nested":"bad"},{"flag":false,"nested":9}]))
        );
        assert_eq!(invalid.fixes().len(), 3);
        eprintln!("{draft} audit-buffer-sized requests: {calls}");
        assert!(
            calls < COUNT / 2,
            "nested resources should not allocate a fresh audit Vec for every correction"
        );
    }
}
