use schemafix::{Fixer, SalvageOutcome};
use serde_json::{Value, json};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Tracker;
const BIG: usize = 128 * 1024;
thread_local! {static ALLOC:Cell<Option<(usize,usize,usize,usize)>>=const{Cell::new(None)};}
#[global_allocator]
static TRACKER: Tracker = Tracker;
fn record(size: usize) {
    let _ = ALLOC.try_with(|c| {
        if let Some((n, b, l, lb)) = c.get() {
            c.set(Some((
                n + 1,
                b + size,
                l + usize::from(size >= BIG),
                lb + if size >= BIG { size } else { 0 },
            )));
        }
    });
}
unsafe impl GlobalAlloc for Tracker {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(p, layout, size) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}
fn measured<T>(f: impl FnOnce() -> T) -> (T, (usize, usize, usize, usize)) {
    ALLOC.set(Some((0, 0, 0, 0)));
    let result = f();
    (result, ALLOC.replace(None).unwrap())
}
fn array() -> Value {
    json!({"type":"array","items":{"type":"object","required":["id","payload"],"properties":{"id":{"type":"integer"},"payload":{"type":"string"}}}})
}
fn rows(n: usize, size: usize) -> Vec<Value> {
    let mut rows: Vec<_> = (0..n).map(|i| json!({"id":i,"payload":"ok"})).collect();
    rows[1] = json!({"id":"N/A","payload":"x".repeat(size)});
    rows[n - 1] = json!({"id":"N/A","payload":"y".repeat(size)});
    rows
}
#[test]
fn rejected_payload_is_not_copied_into_candidate_and_audit() {
    let fixer = Fixer::new(&array()).unwrap();
    let input = rows(100, BIG);
    let raw = json!(input).to_string();
    let (out, receipt) = measured(|| fixer.fix_dropping_invalid_items(&raw));
    let SalvageOutcome::Salvaged {
        value,
        removed,
        fixes,
    } = out
    else {
        panic!("expected success")
    };
    assert!(fixes.is_empty());
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[0].path.as_str(), "/1");
    assert_eq!(removed[1].path.as_str(), "/99");
    assert_eq!(removed[0].before, input[1]);
    assert_eq!(removed[1].before, input[99]);
    assert_eq!(
        value,
        json!(
            input
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != 1 && *i != 99)
                .map(|(_, v)| v)
                .collect::<Vec<_>>()
        )
    );
    eprintln!("large rejected root {receipt:?}");
    assert!(receipt.2 <= 4, "{receipt:?}");
}
#[test]
fn matrix_and_rollback() {
    for (n, size) in [(3, 16), (20, 256), (100, BIG), (4096, 8)] {
        let input = rows(n, size);
        for named in [false, true] {
            let schema = if named {
                json!({"type":"object","properties":{"rows/~":array(),"keep":{"type":"string"}}})
            } else {
                array()
            };
            let value = if named {
                json!({"rows/~":input,"keep":"unchanged"})
            } else {
                json!(input)
            };
            let raw = value.to_string();
            let fixer = Fixer::new(&schema).unwrap();
            let (out, receipt) = measured(|| fixer.fix_dropping_invalid_items(&raw));
            assert!(matches!(out, SalvageOutcome::Salvaged { .. }));
            eprintln!("matrix {n} {size} {named} {receipt:?}");
        }
    }
    let cases = [
        (
            json!({"type":"array","items":{"type":"integer"},"minItems":3}),
            json!([1, "N/A", 2]),
        ),
        (
            json!({"type":"object","properties":{"a":array(),"b":array()}}),
            json!({"a":rows(4,64),"b":[{}]}),
        ),
        (
            json!({"type":"object","required":["missing"],"properties":{"a":array()}}),
            json!({"a":rows(4,64)}),
        ),
        (
            json!({"type":"array","items":{"type":"integer"},"uniqueItems":true}),
            json!([1, 1]),
        ),
        (array(), json!([{"id":1,"payload":"ok"}])),
    ];
    for (i, (schema, value)) in cases.into_iter().enumerate() {
        let fixer = Fixer::new(&schema).unwrap();
        let raw = value.to_string();
        let old = fixer.fix(&raw);
        let (out, receipt) = measured(|| fixer.fix_dropping_invalid_items(&raw));
        assert_eq!(out, SalvageOutcome::Unchanged(old));
        eprintln!("rollback {i} {receipt:?}");
    }
}
