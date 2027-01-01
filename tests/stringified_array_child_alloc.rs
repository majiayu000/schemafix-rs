use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! { static COUNT: Cell<Option<usize>> = const { Cell::new(None) }; }
#[global_allocator]
static ALLOC: Measure = Measure;
fn count() {
    let _ = COUNT.try_with(|c| {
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
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(p, layout, size) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}

#[test]
fn stringified_array_leaf_moves_audit_pointer() {
    let raw = "[\"甲\",false]";
    let input = json!({"x/~":vec![raw;1024]}).to_string();
    let fixer =
        Fixer::new(&json!({"properties":{"x/~":{"items":{"type":"array","minItems":1}}}})).unwrap();
    COUNT.with(|c| c.set(Some(0)));
    let out = fixer.fix(&input);
    let allocations = COUNT.with(|c| c.replace(None).unwrap());
    let value = json!(["甲", false]);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!({"x/~":vec![value.clone();1024]})));
    assert_eq!(out.fixes().len(), 1024);
    for (i, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/x~1~0/{i}"));
        assert_eq!(fix.kind, FixKind::ParseStringifiedJson);
        assert_eq!(fix.before, Some(json!(raw)));
        assert_eq!(fix.after, Some(value.clone()));
    }
    eprintln!("stringified array leaf allocations: {allocations}");
    assert!(allocations < 6600, "{allocations}");
}

#[test]
fn leaf_array_matches_traversal_for_string_inputs() {
    let inputs = [
        "[]",
        "[1,false]",
        "\u{feff} [\"甲\"]",
        "[1,]",
        "[1] true",
        "{}",
        "null",
        "plain",
        "",
        " [ ",
    ];
    for input in inputs {
        let leaf =
            Fixer::new(&json!({"properties":{"a/~":{"type":"array","minItems":1}}})).unwrap();
        let traversal =
            Fixer::new(&json!({"properties":{"a/~":{"type":"array","minItems":1,"items":true}}}))
                .unwrap();
        let payload = json!({"a/~":input}).to_string();
        let a = leaf.fix(&payload);
        let b = traversal.fix(&payload);
        assert_eq!(a.value(), b.value(), "{input:?}");
        let audit = |out: &Outcome| {
            out.fixes()
                .iter()
                .map(|f| {
                    (
                        f.path.as_str().to_owned(),
                        f.kind,
                        f.before.clone(),
                        f.after.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(audit(&a), audit(&b), "{input:?}");
        assert_eq!(
            std::mem::discriminant(&a),
            std::mem::discriminant(&b),
            "{input:?}"
        );
    }
}

#[test]
fn nullable_containers_use_no_more_paths_than_plain_containers() {
    for (kind, raw) in [("array", "[1,2]"), ("object", r#"{"a":1}"#)] {
        let input = json!({"a/~":vec![raw;512]}).to_string();
        let measure = |types| {
            let fixer =
                Fixer::new(&json!({"properties":{"a/~":{"items":{"type":types}}}})).unwrap();
            COUNT.with(|c| c.set(Some(0)));
            let out = fixer.fix(&input);
            (out, COUNT.with(|c| c.replace(None).unwrap()))
        };
        let (plain, baseline) = measure(json!(kind));
        let (nullable, observed) = measure(json!([kind, "null"]));
        assert!(matches!(nullable, Outcome::Fixed { .. }));
        assert_eq!(nullable.value(), plain.value());
        assert_eq!(nullable.fixes().len(), 512);
        assert_eq!(nullable.fixes(), plain.fixes());
        eprintln!("{kind}: plain {baseline}, nullable {observed}");
        // Allow small fixed differences in validator overhead, not a clone per item.
        assert!(
            observed <= baseline + 32,
            "{kind}: {observed} vs {baseline}"
        );
    }
}

#[test]
fn nullable_container_leaves_match_full_traversal() {
    for kind in ["array", "object"] {
        for types in [json!(["null", kind]), json!([kind, "null"])] {
            let run = |leaf| {
                let fixer = Fixer::new(&json!({"properties":{"a/~":leaf}})).unwrap();
                let input =
                    json!({"a/~": [null,"null","NULL",true,4,"{}","[1]",["{}"],["null"],"bad"]});
                fixer.fix(&input.to_string())
            };
            let leaf = run(json!({"items":{"type":types}}));
            // Boolean items has no effect on validity but forces general correction.
            let full = run(json!({"items":{"type":types,"items":true}}));
            assert_eq!(leaf, full);
            assert_eq!(leaf.fixes()[0].kind, FixKind::StringToNull);
            assert_eq!(leaf.fixes()[0].path.as_str(), "/a~1~0/1");
        }
    }
}
