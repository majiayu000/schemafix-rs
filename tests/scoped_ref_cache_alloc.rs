use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
struct Measure;
thread_local! {static COUNT:Cell<Option<usize>>=const{Cell::new(None)};}
fn count() {
    COUNT.with(|c| {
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
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(ptr, layout, n) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Measure = Measure;
fn measured(f: &Fixer, raw: &str) -> (Outcome, usize) {
    COUNT.with(|c| c.set(Some(0)));
    let out = f.fix(raw);
    (out, COUNT.with(|c| c.replace(None)).unwrap())
}

#[test]
fn repeated_embedded_resources_reuse_reference_and_default_caches() {
    for draft in [
        "http://json-schema.org/draft-07/schema#",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        let fixture = |reference: bool| {
            let item = if reference {
                json!({"$ref":"#/definitions/%43ount"})
            } else {
                // Compare the recursive correction path, not the direct scalar-child shortcut.
                json!({"type":"integer","$comment":"recursive control"})
            };
            let default = if reference {
                json!({"$ref":"#/definitions/%46lag"})
            } else {
                json!({"type":"boolean","default":true})
            };
            Fixer::new(&json!({"$schema":draft,"$id":"https://example.test/root","type":"array","items":{"$id":"row","definitions":{"Count":{"type":"integer"},"Flag":{"type":"boolean","default":true}},"type":"object","required":["flag"],"properties":{"count":item,"flag":default}}})).unwrap()
        };
        let direct = fixture(false);
        let encoded = fixture(true);
        let raw = json!(vec![json!({"count":"7"}); 1024]).to_string();
        let (before, control) = measured(&direct, &raw);
        let (after, actual) = measured(&encoded, &raw);
        assert!(matches!(after, Outcome::Fixed { .. }));
        assert_eq!(after, before);
        assert_eq!(after.fixes().len(), 2048);
        assert!(
            after
                .fixes()
                .as_chunks::<2>()
                .0
                .iter()
                .all(|pair| pair[0].kind == FixKind::StringToNumber
                    && pair[1].kind == FixKind::FillDefault)
        );
        eprintln!("{draft} direct={control} embedded_refs={actual}");
        assert!(
            actual <= control + 64,
            "repeated embedded references should reuse scoped cache"
        );
    }
}

#[test]
fn repeated_resources_keep_same_fragments_isolated_and_trials_fresh() {
    for draft in [
        "http://json-schema.org/draft-07/schema#",
        "https://json-schema.org/draft/2020-12/schema",
    ] {
        for branch in ["anyOf", "oneOf"] {
            let row = |id: &str, ty: &str, default: serde_json::Value| {
                json!({
                    "$id":id,"type":"object",
                    "definitions":{"Value":{"type":ty},"Default":{"type":ty,"default":default},"Missing":{"type":ty}},
                    "properties":{"value":{"$ref":"#/definitions/%56alue"},"default":{"$ref":"#/definitions/%44efault"},"missing":{"$ref":"#/definitions/%4dissing"}},
                    "required":["default","missing"]
                })
            };
            let schema = json!({"$schema":draft,"$id":"https://example.test/root","type":"array","items":{
                "type":"object","properties":{"a":row("numbers","integer",json!(7)), "b":row("flags","boolean",json!(false)), "choice":{(branch):[row("trial","integer",json!(8)),{"type":"null"}]}}
            }});
            let fixer = Fixer::new(&schema).unwrap();
            let raw=json!([{"a":{"value":"9","missing":1},"b":{"value":"TRUE","missing":true},"choice":{"value":"4","missing":2}},
                {"a":{"value":"10","missing":3},"b":{"value":"false","missing":false},"choice":null}]).to_string();
            let expect = json!([{"a":{"value":9,"missing":1,"default":7},"b":{"value":true,"missing":true,"default":false},"choice":{"value":4,"missing":2,"default":8}},
                {"a":{"value":10,"missing":3,"default":7},"b":{"value":false,"missing":false,"default":false},"choice":null}]);
            let out = fixer.fix(&raw);
            assert!(matches!(out, Outcome::Fixed { .. }), "{out:?}");
            assert_eq!(out.value(), Some(&expect));
            assert_eq!(out.fixes().len(), 10);
            let invalid = fixer.fix(r#"[{"a":{"value":"11"},"b":{"value":"FALSE"}}]"#);
            assert!(matches!(invalid, Outcome::Invalid { .. }));
            assert_eq!(
                invalid.value(),
                Some(&json!([{"a":{"value":11,"default":7},"b":{"value":false,"default":false}}]))
            );
            assert_eq!(invalid.fixes().len(), 4);
            assert_eq!(fixer.fix(&raw), out);
        }
    }
}
