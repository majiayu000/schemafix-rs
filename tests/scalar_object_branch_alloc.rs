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

#[test]
fn repeated_branch_trials_reuse_scoped_reference_targets() {
    let raw = json!(vec!["7"; 512]).to_string();
    let mut counts = Vec::new();
    for keyword in ["anyOf", "oneOf"] {
        let make = |reference: &str| {
            Fixer::new(&json!({
                "$defs":{"count":{"type":"integer"}},
                "items":{(keyword):[{"$ref":reference},{"type":"null"}]}
            }))
            .unwrap()
        };
        let (control, baseline) = measured(&make("#/$defs/count"), &raw);
        let (out, actual) = measured(&make("#/$defs/%63ount"), &raw);
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.value(), Some(&json!(vec![7; 512])));
        assert_eq!(out.fixes(), control.fixes());
        assert_eq!(out.fixes().len(), 512);
        eprintln!("{keyword}: encoded {actual}; plain {baseline}");
        counts.push((actual, baseline));
    }
    for (actual, baseline) in counts {
        assert!(actual <= baseline + 8, "{actual} vs {baseline}");
    }
}

#[test]
fn rejected_nested_trials_keep_prior_audit_and_discard_speculative_fixes() {
    for keyword in ["anyOf", "oneOf"] {
        let schema = json!({
            "$defs":{"count":{"type":"integer"}},
            "items":{(keyword):[
                {"type":"object","properties":{"discard":{"$ref":"#/$defs/%63ount"}},"required":["missing"]},
                {"type":"object","properties":{"keep":{"anyOf":[{"$ref":"#/$defs/%63ount"},{"type":"null"}]}}}
            ]}
        });
        let fixer = Fixer::new(&schema).unwrap();
        let out = fixer.fix(r#"[{"discard":"3","keep":"4"},{"discard":"5","keep":"6"}]"#);
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(
            out.value(),
            Some(&json!([{"discard":"3","keep":4},{"discard":"5","keep":6}]))
        );
        let paths: Vec<_> = out.fixes().iter().map(|fix| fix.path.as_str()).collect();
        assert_eq!(paths, ["/0/keep", "/1/keep"]);
        let rejected = fixer.fix(r#"[{"discard":"7","keep":"wrong"}]"#);
        assert!(matches!(rejected, Outcome::Invalid { .. }));
        assert!(rejected.fixes().is_empty());
    }
}

#[test]
fn scalar_text_trials_defer_the_audit_until_acceptance() {
    let raw = json!(vec!["42"; 512]).to_string();
    for keyword in ["anyOf", "oneOf"] {
        // The unknown annotation forces generic trials for comparison.
        let make = |generic: bool| {
            let mut branches = json!([
                {"type":"integer","maximum":10},
                {"type":["boolean","null"]},
                {"type":["integer","null"],"minimum":11}
            ]);
            if generic {
                for branch in branches.as_array_mut().unwrap() {
                    branch["x-control"] = json!(true);
                }
            }
            Fixer::new(&json!({"items":{(keyword):branches}})).unwrap()
        };
        let (control, baseline) = measured(&make(true), &raw);
        let (out, actual) = measured(&make(false), &raw);
        assert_eq!(out, control);
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.value(), Some(&json!(vec![42; 512])));
        assert_eq!(out.fixes().len(), 512);
        eprintln!("{keyword}: {actual} allocations vs {baseline} for generic trials");
        assert!(actual + 512 * 3 <= baseline);
    }
}

#[test]
fn scalar_text_trials_preserve_rejections_overlap_and_fallbacks() {
    for keyword in ["anyOf", "oneOf"] {
        for branches in [
            json!([{"type":"number"},{"type":"integer"}]),
            json!([{"type":"boolean","const":false},{"type":["null","integer"]}]),
            json!([{"type":["number","boolean","null"]},{"type":"array"}]),
            json!([{"type":["integer","string"],"pattern":"^z"},{"type":"boolean"}]),
            json!([{"type":["object","number"]},{"type":"null"}]),
        ] {
            let fast = Fixer::new(&json!({(keyword):branches})).unwrap();
            let mut generic = branches.clone();
            for branch in generic.as_array_mut().unwrap() {
                branch["x-control"] = json!(true);
            }
            let reference = Fixer::new(&json!({(keyword):generic})).unwrap();
            for input in [
                json!("42"),
                json!("0.5"),
                json!("1e2"),
                json!("null"),
                json!("TRUE"),
                json!("false"),
                json!("{}"),
                json!("bad"),
                json!(["42"]),
                json!(null),
                json!(7),
            ] {
                let raw = input.to_string();
                assert_eq!(
                    fast.fix(&raw),
                    reference.fix(&raw),
                    "{keyword} {branches} {raw}"
                );
            }
        }
    }
}

#[test]
fn singleton_trials_borrow_matching_children_until_acceptance() {
    let row = json!({"label":"ordinary","meta":{"status":"ready"}});
    let raw = json!(vec![json!([row]); 256]).to_string();
    let mut counts = Vec::new();
    for keyword in ["anyOf", "oneOf"] {
        let make = |generic: bool| {
            let mut branches = json!([
                {"type":"object","minProperties":3},
                {"type":["object","null"],"maxProperties":2}
            ]);
            if generic {
                for branch in branches.as_array_mut().unwrap() {
                    branch["x-control"] = json!(true);
                }
            }
            Fixer::new(&json!({"items":{(keyword):branches}})).unwrap()
        };
        let (control, baseline) = measured(&make(true), &raw);
        let (out, actual) = measured(&make(false), &raw);
        assert_eq!(out, control);
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.value(), Some(&json!(vec![row.clone(); 256])));
        assert_eq!(out.fixes().len(), 256);
        eprintln!("{keyword}: {actual} allocations vs {baseline} for generic singleton trials");
        counts.push((actual, baseline));
    }
    for (actual, baseline) in counts {
        assert!(actual + 256 * 3 <= baseline);
    }
}

#[test]
fn singleton_trials_keep_overlap_rejection_and_multi_step_fallbacks() {
    for keyword in ["anyOf", "oneOf"] {
        for branches in [
            json!([{"type":"integer"},{"type":"number"}]),
            json!([{"type":"string","pattern":"^z"},{"type":"boolean"}]),
            json!([{"type":["object","null"]},{"type":"integer"}]),
            json!([{"type":["array","object"],"maxItems":0},{"type":"integer"}]),
            json!([{"type":"object","properties":{"n":{"type":"integer"}}},{"type":"null"}]),
        ] {
            let fast = Fixer::new(&json!({(keyword):branches})).unwrap();
            let mut generic = branches.clone();
            for branch in generic.as_array_mut().unwrap() {
                branch["x-control"] = json!(true);
            }
            let slow = Fixer::new(&json!({(keyword):generic})).unwrap();
            for input in [
                json!([7]),
                json!([null]),
                json!(["7"]),
                json!(["TRUE"]),
                json!([{"n":"7"}]),
                json!(["{}"]),
                json!([false]),
                json!(["zebra"]),
                json!([[7]]),
                json!([]),
                json!([7, 8]),
            ] {
                let raw = input.to_string();
                assert_eq!(fast.fix(&raw), slow.fix(&raw), "{keyword} {branches} {raw}");
            }
        }
    }
}

#[test]
fn rejected_scalar_unions_do_not_clone_object_rows() {
    let row = json!({"count":"7","meta":{"status":"ready","labels":["alpha","beta"]}});
    let raw = json!(vec![row; 256]).to_string();
    let mut counts = Vec::new();
    for keyword in ["anyOf", "oneOf"] {
        let make = |first| {
            Fixer::new(&json!({"items":{(keyword):[
                first,
                {"type":"object","properties":{"count":{"type":"integer"}}}
            ]}}))
            .unwrap()
        };
        let (control, baseline) = measured(&make(json!(false)), &raw);
        let (out, actual) = measured(&make(json!({"type":["string","null"]})), &raw);
        assert_eq!(out, control);
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.fixes().len(), 256);
        assert_eq!(out.value().unwrap()[255]["count"], 7);
        eprintln!("{keyword}: nullable string {actual}; false control {baseline}");
        counts.push((actual, baseline));
    }
    for (actual, baseline) in counts {
        assert!(actual <= baseline + 10, "{actual} vs {baseline}");
    }
}

#[test]
fn object_union_trials_preserve_array_wrapping_and_property_edits() {
    for keyword in ["anyOf", "oneOf"] {
        let raw = r#"{"count":"7"}"#;
        for branch in [
            json!({"type":["null","array"]}),
            json!({"type":["object","null"],"properties":{"count":{"type":"integer"}}}),
        ] {
            let make = |first| Fixer::new(&json!({(keyword):[first,branch]})).unwrap();
            let expected = make(json!(false)).fix(raw);
            assert!(matches!(expected, Outcome::Fixed { .. }));
            assert_eq!(expected.fixes().len(), 1);
            for kinds in [
                json!(["integer", "boolean"]),
                json!(["string", "number", "integer", "null", "boolean"]),
            ] {
                assert_eq!(make(json!({"type":kinds})).fix(raw), expected);
            }
        }
        let rejected = Fixer::new(&json!({(keyword):[
            {"type":["string","null"]},{"type":["integer","boolean"]}
        ]}))
        .unwrap()
        .fix(raw);
        assert!(matches!(rejected, Outcome::Invalid { .. }));
        assert!(rejected.fixes().is_empty());
        assert_eq!(rejected.value(), Some(&json!({"count":"7"})));
    }
}
