use schemafix::{Fixer, SalvageOutcome};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Tracker;
thread_local! { static ALLOCS: Cell<Option<usize>> = const { Cell::new(None) }; }
#[global_allocator]
static ALLOC: Tracker = Tracker;
fn record() {
    let _ = ALLOCS.try_with(|cell| {
        if let Some(n) = cell.get() {
            cell.set(Some(n + 1));
        }
    });
}
unsafe impl GlobalAlloc for Tracker {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record();
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
fn measured<T>(run: impl FnOnce() -> T) -> (T, usize) {
    ALLOCS.set(Some(0));
    let result = run();
    let calls = ALLOCS.replace(None).unwrap();
    (result, calls)
}

#[test]
fn numeric_rows_preserve_values_and_removed_item_audits() {
    let schema = json!({"type":"array","items":{"type":"integer"}});
    let fixer = Fixer::new(&schema).unwrap();
    for n in [1024, 4096] {
        let mut rows: Vec<_> = (0..n).map(|i| json!(i)).collect();
        rows[10] = json!("N/A");
        rows[n - 1] = json!({});
        let raw = json!(rows).to_string();
        let (ordinary, base) = measured(|| fixer.fix(&raw));
        let (salvage, opted) = measured(|| fixer.fix_dropping_invalid_items(&raw));
        let SalvageOutcome::Salvaged {
            value,
            fixes,
            removed,
        } = salvage
        else {
            panic!("expected two invalid items to be omitted");
        };
        assert_eq!(removed.len(), 2);
        assert_eq!(removed[0].path.as_str(), "/10");
        assert_eq!(removed[1].path.as_str(), format!("/{}", n - 1));
        assert_eq!(removed[0].before, json!("N/A"));
        assert_eq!(removed[1].before, json!({}));
        assert_eq!(removed[0].errors[0].path, removed[0].path);
        assert_eq!(removed[1].errors[0].path, removed[1].path);
        assert_eq!(fixes, ordinary.fixes());
        rows.pop();
        rows.remove(10);
        assert_eq!(value, json!(rows));
        eprintln!(
            "scalar {n}: ordinary {base}, opted {opted}, overhead {}",
            opted - base
        );
    }
}

#[test]
fn numeric_named_batch_preserves_original_indices_corrections_and_multiple_errors() {
    let schema = json!({"type":"object","properties":{"rows/~":{"type":"array","items":{
      "type":"object","required":["id","tag"],"properties":{"id":{"type":"integer"},"tag":{"type":"string"}}
    }}}});
    let fixer = Fixer::new(&schema).unwrap();
    let mut rows: Vec<_> = (0..1024).map(|i| json!({"id":i,"tag":"ok"})).collect();
    rows[17] = json!({"id":"17","tag":false});
    rows[511] = json!({});
    rows[777] = json!({"id":"777","tag":"ok"});
    let raw = json!({"rows/~":rows,"run":"synthetic"}).to_string();
    let (ordinary, base) = measured(|| fixer.fix(&raw));
    let (salvage, opted) = measured(|| fixer.fix_dropping_invalid_items(&raw));
    let SalvageOutcome::Salvaged {
        value,
        fixes,
        removed,
    } = salvage
    else {
        panic!("expected two invalid rows to be omitted");
    };
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[0].path.as_str(), "/rows~1~0/17");
    assert_eq!(removed[0].before, rows[17]);
    assert_eq!(removed[0].errors[0].path.as_str(), "/rows~1~0/17/tag");
    assert_eq!(removed[1].path.as_str(), "/rows~1~0/511");
    assert_eq!(removed[1].before, json!({}));
    assert_eq!(removed[1].errors.len(), 2);
    assert!(removed[1].errors.iter().all(|e| e.path == removed[1].path));
    assert_eq!(fixes, ordinary.fixes());
    rows[777]["id"] = json!(777);
    rows.remove(511);
    rows.remove(17);
    assert_eq!(value, json!({"rows/~":rows,"run":"synthetic"}));
    eprintln!(
        "named 1024: ordinary {base}, opted {opted}, overhead {}",
        opted - base
    );
}

// Avoid Number storage costs, which change when another crate enables
// serde_json/arbitrary_precision. Both budgets still detect an unnecessary
// owned index pointer for every valid member in the same salvage pipeline.
#[test]
fn mostly_valid_boolean_rows_do_not_allocate_discarded_audit_paths() {
    let fixer = Fixer::new(&json!({"type":"array","items":{"type":"boolean"}})).unwrap();
    for n in [1024, 4096] {
        let mut rows: Vec<_> = (0..n).map(|i| json!(i % 2 == 0)).collect();
        rows[10] = json!("N/A");
        rows[n - 1] = json!({});
        let raw = json!(rows).to_string();
        let (ordinary, base) = measured(|| fixer.fix(&raw));
        let (salvage, opted) = measured(|| fixer.fix_dropping_invalid_items(&raw));
        let SalvageOutcome::Salvaged {
            value,
            fixes,
            removed,
        } = salvage
        else {
            panic!("expected two invalid items to be omitted");
        };
        assert_eq!(removed.len(), 2);
        assert_eq!(removed[0].path.as_str(), "/10");
        assert_eq!(removed[1].path.as_str(), format!("/{}", n - 1));
        assert_eq!(removed[0].before, rows[10]);
        assert_eq!(removed[1].before, rows[n - 1]);
        assert_eq!(removed[0].errors[0].path, removed[0].path);
        assert_eq!(removed[1].errors[0].path, removed[1].path);
        assert_eq!(fixes, ordinary.fixes());
        rows.pop();
        rows.remove(10);
        assert_eq!(value, json!(rows));
        eprintln!(
            "boolean {n}: ordinary {base}, opted {opted}, overhead {}",
            opted - base
        );
        assert!(opted - base <= n + 256, "{base} -> {opted}");
    }
}

#[test]
fn mixed_text_boolean_named_rows_only_allocate_paths_for_rejections() {
    let schema = json!({"type":"object","properties":{"rows/~":{"type":"array","items":{
      "type":"object","required":["enabled","tag"],"properties":{"enabled":{"type":"boolean"},"tag":{"type":"string"}}
    }}}});
    let fixer = Fixer::new(&schema).unwrap();
    let mut rows: Vec<_> = (0..1024)
        .map(|i| json!({"enabled":i % 2 == 0,"tag":"ok"}))
        .collect();
    rows[17] = json!({"enabled":"true","tag":false});
    rows[511] = json!({});
    rows[777] = json!({"enabled":"false","tag":"ok"});
    let raw = json!({"rows/~":rows,"run":"synthetic"}).to_string();
    let (ordinary, base) = measured(|| fixer.fix(&raw));
    let (salvage, opted) = measured(|| fixer.fix_dropping_invalid_items(&raw));
    let SalvageOutcome::Salvaged {
        value,
        fixes,
        removed,
    } = salvage
    else {
        panic!("expected two invalid rows to be omitted");
    };
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[0].path.as_str(), "/rows~1~0/17");
    assert_eq!(removed[0].before, rows[17]);
    assert_eq!(removed[0].errors[0].path.as_str(), "/rows~1~0/17/tag");
    assert_eq!(removed[1].path.as_str(), "/rows~1~0/511");
    assert_eq!(removed[1].before, json!({}));
    assert_eq!(removed[1].errors.len(), 2);
    assert!(removed[1].errors.iter().all(|e| e.path == removed[1].path));
    assert_eq!(fixes, ordinary.fixes());
    assert_eq!(fixes.len(), 2);
    rows[777]["enabled"] = json!(false);
    rows.remove(511);
    rows.remove(17);
    assert_eq!(value, json!({"rows/~":rows,"run":"synthetic"}));
    eprintln!(
        "named bool 1024: ordinary {base}, opted {opted}, overhead {}",
        opted - base
    );
    assert!(opted - base <= 10 * 1024 + 512, "{base} -> {opted}");
}
