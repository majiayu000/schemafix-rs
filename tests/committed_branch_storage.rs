use schemafix::{Fix, FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static REQUESTS: Cell<Option<(usize, usize, usize, usize)>> = const { Cell::new(None) };
}

fn record(old: usize, size: usize, allocation: bool) {
    let _ = REQUESTS.try_with(|count| {
        if let Some((small, total, live, peak)) = count.get() {
            let target = 4 * std::mem::size_of::<Fix>();
            let live = live.saturating_sub(old).saturating_add(size);
            count.set(Some((
                small + usize::from(allocation && size == target),
                total + usize::from(allocation),
                live,
                peak.max(live),
            )));
        }
    });
}
unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(0, layout.size(), true);
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(layout.size(), size, true);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(layout.size(), 0, false);
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static GLOBAL: Measure = Measure;

fn measured(fixer: &Fixer, raw: &str) -> (Outcome, (usize, usize, usize, usize)) {
    REQUESTS.with(|count| count.set(Some((0, 0, 0, 0))));
    let out = fixer.fix(raw);
    (out, REQUESTS.with(|count| count.replace(None)).unwrap())
}

#[test]
fn successful_initial_branch_reuses_its_audit_storage() {
    let fixer = Fixer::new(&json!({"anyOf":[
        {"type":"array","items":{"type":"boolean"}},
        {"type":"object"}
    ]}))
    .unwrap();
    let raw = json!(vec!["TRUE"; 1023]).to_string();
    let (out, measured) = measured(&fixer, &raw);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!(vec![true; 1023])));
    assert_eq!(out.fixes().len(), 1023);
    for (index, fix) in out.fixes().iter().enumerate() {
        assert_eq!(fix.path.as_str(), format!("/{index}"));
        assert_eq!(fix.kind, FixKind::StringToBoolean);
        assert_eq!(fix.before, Some(json!("TRUE")));
        assert_eq!(fix.after, Some(json!(true)));
    }
    eprintln!("initial committed branch audit measurement: {measured:?}");
    assert!(
        measured.3 < 200_000,
        "duplicate committed branch audit storage: {measured:?}"
    );
}

#[test]
fn accepted_and_rejected_branch_audit_controls() {
    let schema = json!({"anyOf":[{"type":"array","items":{"type":"boolean"}},{"type":"object"}]});
    let fixer = Fixer::new(&schema).unwrap();
    let raw = "Result: ['TRUE','FALSE',]";
    let out = fixer.fix(raw);
    assert_eq!(out.value(), Some(&json!([true, false])));
    assert_eq!(
        out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        [
            FixKind::ExtractJson,
            FixKind::SyntaxRepair,
            FixKind::StringToBoolean,
            FixKind::StringToBoolean
        ]
    );
    let rejected = fixer.fix(r#"["TRUE","bad"]"#);
    assert!(matches!(rejected, Outcome::Invalid { .. }));
    assert_eq!(rejected.value(), Some(&json!(["TRUE", "bad"])));
    assert!(rejected.fixes().is_empty());
    let ambiguous = Fixer::new(&json!({"oneOf":[
        {"type":"array","items":{"type":"boolean"}}, {"type":"array","items":{"enum":[true,false]}}
    ]}))
    .unwrap()
    .fix(r#"["TRUE","FALSE"]"#);
    assert!(matches!(ambiguous, Outcome::Invalid { .. }));
    assert!(ambiguous.fixes().is_empty());
    assert_eq!(ambiguous.value(), Some(&json!(["TRUE", "FALSE"])));
}
