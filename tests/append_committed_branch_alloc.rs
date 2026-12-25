use schemafix::{Fix, FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static REQUESTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

fn record(size: usize) {
    let _ = REQUESTS.try_with(|count| {
        if let Some((calls, bytes)) = count.get() {
            count.set(Some((calls + 1, bytes + size)));
        }
    });
}

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Measure = Measure;

fn measured(fixer: &Fixer, raw: &str) -> (Outcome, (usize, usize)) {
    REQUESTS.with(|count| count.set(Some((0, 0))));
    let out = fixer.fix(raw);
    (out, REQUESTS.with(|count| count.replace(None)).unwrap())
}

#[test]
fn accepted_trial_appends_to_a_nonempty_audit_in_bulk() {
    for keyword in ["anyOf", "oneOf"] {
        let fixer = Fixer::new(&json!({(keyword): [
            {"type":"array","items":{"type":"boolean"}},
            {"type":"object"}
        ]}))
        .unwrap();
        let raw = json!(vec!["TRUE"; 1023]).to_string();
        let wrapped = format!("Result: {raw}");
        let (plain, pc) = measured(&fixer, &raw);
        let (extracted, ec) = measured(&fixer, &wrapped);
        assert!(matches!(extracted, Outcome::Fixed { .. }));
        assert_eq!(extracted.value(), Some(&json!(vec![true; 1023])));
        assert_eq!(extracted.value(), plain.value());
        assert_eq!(extracted.fixes().len(), 1024);
        assert_eq!(extracted.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(extracted.fixes()[0].before, Some(json!(wrapped)));
        assert_eq!(extracted.fixes()[0].after, Some(json!(raw)));
        assert_eq!(&extracted.fixes()[1..], plain.fixes());

        eprintln!("{keyword}: plain={pc:?}, extracted={ec:?}");
        // The prefix adds an audit buffer and a single reserve, plus its
        // before/after text. It must not grow an existing buffer one fix
        // at a time while the accepted trial still owns the whole list.
        assert!(
            ec.0 <= pc.0 + 6,
            "excess appended audit allocations: {ec:?}"
        );
        assert!(
            ec.1 <= pc.1 + 1024 * std::mem::size_of::<Fix>() + 4 * raw.len(),
            "excess appended audit bytes: {ec:?}"
        );
    }
}

#[test]
fn preceding_corrections_and_rejected_trials_keep_their_audit_order() {
    let fixer = Fixer::new(&json!({
        "type":"object",
        "properties":{
            "a":{"type":"boolean"},
            "b":{"anyOf":[{"type":"array","items":{"type":"boolean"}},{"type":"object"}]}
        }
    }))
    .unwrap();
    for (raw, valid) in [
        (r#"{"a":"TRUE","b":["FALSE","TRUE"]}"#, true),
        (r#"{"a":"TRUE","b":["FALSE","bad"]}"#, false),
    ] {
        let out = fixer.fix(raw);
        assert_eq!(matches!(out, Outcome::Fixed { .. }), valid);
        let paths = out
            .fixes()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>();
        if valid {
            assert_eq!(paths, ["/a", "/b/0", "/b/1"]);
            assert_eq!(out.value(), Some(&json!({"a":true,"b":[false,true]})));
        } else {
            assert_eq!(paths, ["/a"]);
            assert_eq!(out.value(), Some(&json!({"a":true,"b":["FALSE","bad"]})));
        }
    }
}

#[test]
fn accepted_branch_preserves_capacity_for_later_sibling_correction() {
    let array = json!({"type":"array","items":{"type":"boolean"}});
    let direct = Fixer::new(&json!({
        "type":"object",
        "properties":{"a":array,"b":array,"c":{"type":"boolean"}}
    }))
    .unwrap();
    for keyword in ["anyOf", "oneOf"] {
        let branched = Fixer::new(&json!({
            "type":"object",
            "properties":{"a":array,"b":{(keyword):[array,{"type":"object"}]},"c":{"type":"boolean"}}
        })).unwrap();
        for previous in [1, 3, 4, 5, 7, 9] {
            for trial in [2, 3, 4, 8, 17, 63] {
                let raw = json!({"a":vec!["TRUE";previous],"b":vec!["FALSE";trial],"c":"TRUE"})
                    .to_string();
                let (
                    Outcome::Fixed { value, fixes },
                    Outcome::Fixed {
                        value: expected_value,
                        fixes: expected_fixes,
                    },
                ) = (branched.fix(&raw), direct.fix(&raw))
                else {
                    panic!("expected fixed values");
                };
                assert_eq!(value, expected_value);
                assert_eq!(fixes, expected_fixes);
                assert_eq!(
                    fixes.capacity(),
                    expected_fixes.capacity(),
                    "{keyword} previous={previous} trial={trial}"
                );
            }
        }
    }
}
