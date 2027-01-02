use schemafix::{Fixer, Outcome, SalvageOutcome};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Counter;
thread_local! { static COST: Cell<Option<(usize, usize)>> = const { Cell::new(None) }; }
#[global_allocator]
static ALLOCATOR: Counter = Counter;

fn record(bytes: usize) {
    let _ = COST.try_with(|c| {
        if let Some((calls, total)) = c.get() {
            c.set(Some((calls + 1, total + bytes)));
        }
    });
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        record(bytes);
        unsafe { System.realloc(ptr, layout, bytes) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
fn measure<T>(f: impl FnOnce() -> T) -> (T, (usize, usize)) {
    COST.set(Some((0, 0)));
    let result = f();
    (result, COST.replace(None).unwrap())
}

#[test]
fn ineligible_salvage_does_not_parse_a_second_large_document() {
    let payload = "x".repeat(256 * 1024);
    let items = json!({"type":"array","items":{"type":"object","required":["id"]}});
    let cases = [
        (
            "absent array",
            json!({"type":"object","required":["id"],"properties":{"optional":items}}),
            json!({"payload":payload}),
        ),
        (
            "singleton root",
            items.clone(),
            json!([{"payload":payload}]),
        ),
        (
            "only empty and singleton arrays",
            json!({"type":"object","required":["id"],"properties":{"empty":items,"single":items}}),
            json!({"empty":[],"single":[{"payload":payload}]}),
        ),
        (
            "no array schema",
            json!({"type":"object","required":["id"]}),
            json!({"payload":payload}),
        ),
    ];
    let mut costs = Vec::new();
    for (label, schema, input) in cases {
        let raw = input.to_string();
        let fixer = Fixer::new(&schema).unwrap();
        let (ordinary, normal_cost) = measure(|| fixer.fix(&raw));
        assert!(matches!(ordinary, Outcome::Invalid { .. }));
        let (salvage, salvage_cost) = measure(|| fixer.fix_dropping_invalid_items(&raw));
        assert_eq!(salvage, SalvageOutcome::Unchanged(ordinary));
        println!("{label}: ordinary={normal_cost:?}, salvage={salvage_cost:?}");
        costs.push((label, normal_cost, salvage_cost));
    }
    for (label, normal, salvage) in costs {
        assert!(
            salvage.1 <= normal.1 + 1024,
            "{label}: extra requested bytes {}",
            salvage.1.saturating_sub(normal.1)
        );
    }
}

#[test]
fn possible_groups_and_failed_group_rollback_still_use_original_semantics() {
    let array = json!({"type":"array","items":{"type":"integer"}});
    let schema = json!({"type":"object","properties":{"short":array,"long":array}});
    let fixer = Fixer::new(&schema).unwrap();
    let good = r#"{"short":[1],"long":[1,"N/A",2]}"#;
    let SalvageOutcome::Salvaged { value, removed, .. } = fixer.fix_dropping_invalid_items(good)
    else {
        panic!("expected salvage")
    };
    assert_eq!(value, json!({"short":[1],"long":[1,2]}));
    assert_eq!(removed[0].path.as_str(), "/long/1");
    let bad = r#"{"short":["N/A"],"long":[1,"N/A",2]}"#;
    assert_eq!(
        fixer.fix_dropping_invalid_items(bad),
        SalvageOutcome::Unchanged(fixer.fix(bad))
    );
    let root = Fixer::new(&array).unwrap();
    let valid = root.fix_dropping_invalid_items("[1,2]");
    assert!(matches!(
        valid,
        SalvageOutcome::Unchanged(Outcome::Valid { .. })
    ));
}
