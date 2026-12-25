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
fn extracted_and_corrected_input_shares_the_audit_buffer() {
    let fixer = Fixer::new(&json!({"type":"array","items":{"type":"boolean"}})).unwrap();
    let raw = json!(vec!["TRUE"; 1023]).to_string();
    let wrapped = format!("Result: {raw}");
    let (plain, pc) = measured(&fixer, &raw);
    let (extracted, ec) = measured(&fixer, &wrapped);
    assert_eq!(extracted.value(), Some(&json!(vec![true; 1023])));
    assert_eq!(extracted.value(), plain.value());
    assert_eq!(extracted.fixes().len(), 1024);
    assert_eq!(extracted.fixes()[0].kind, FixKind::ExtractJson);
    assert_eq!(extracted.fixes()[0].before, Some(json!(wrapped)));
    assert_eq!(extracted.fixes()[0].after, Some(json!(raw)));
    assert_eq!(&extracted.fixes()[1..], plain.fixes());
    eprintln!("plain={pc:?}, extracted={ec:?}");
    assert!(ec.3 < 190_000, "duplicate audit storage: {ec:?}");
    assert_eq!(
        ec.0, pc.0,
        "extraction must not create a second audit buffer"
    );
}

#[test]
fn preserve_audit_order_and_invalid_status() {
    let fixer = Fixer::new(&json!({"type":"array","items":{"type":"boolean"}})).unwrap();
    let fixed = fixer.fix("Result: ['TRUE', 'FALSE',]");
    assert_eq!(fixed.value(), Some(&json!([true, false])));
    assert_eq!(
        fixed.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        [
            FixKind::ExtractJson,
            FixKind::SyntaxRepair,
            FixKind::StringToBoolean,
            FixKind::StringToBoolean
        ]
    );
    // A parse prefix crossing the geometric growth boundary should not leave
    // a nearly empty extra doubling in the result.
    let edge = fixer.fix(&format!("Result: {}", json!(vec!["TRUE"; 1024])));
    match edge {
        Outcome::Fixed { fixes, .. } => {
            assert_eq!(fixes.len(), 1025);
            assert!(fixes.capacity() <= 1032);
        }
        _ => panic!("expected fixed result"),
    }
    for (input, kinds) in [
        ("Result: [\"unknown\"]", vec![FixKind::ExtractJson]),
        (
            "Result: ['unknown',]",
            vec![FixKind::ExtractJson, FixKind::SyntaxRepair],
        ),
        (
            "Result: ['TRUE','unknown',]",
            vec![
                FixKind::ExtractJson,
                FixKind::SyntaxRepair,
                FixKind::StringToBoolean,
            ],
        ),
    ] {
        let out = fixer.fix(input);
        assert!(matches!(out, Outcome::Invalid { .. }));
        assert_eq!(
            out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
            kinds
        );
    }
}
