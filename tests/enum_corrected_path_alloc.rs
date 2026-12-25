use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}
const PATH_BYTES: usize = 131_071;

fn count(size: usize) {
    let _ = COUNTS.try_with(|counts| {
        if let Some((all, pointer)) = counts.get() {
            counts.set(Some((all + 1, pointer + usize::from(size == PATH_BYTES))));
        }
    });
}
unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Measure = Measure;

#[test]
fn corrected_child_moves_new_pointer_into_audit() {
    // The key is one byte shorter than the pointer so parsing the key itself
    // is not counted as a pointer-sized allocation.
    let key = "x".repeat(PATH_BYTES - 1);
    let input = json!({(&key):"up"}).to_string();
    let expected = json!({(&key):"UP"});
    let mut observations = Vec::new();
    for schema in [
        json!({"properties":{(&key):{"enum":["UP"]}}}),
        json!({"properties":{(&key):{"type":"string","enum":["UP"],"minLength":2}}}),
        json!({"additionalProperties":{"enum":["UP"]}}),
    ] {
        let fixer = Fixer::new(&schema).unwrap();
        COUNTS.with(|counts| counts.set(Some((0, 0))));
        let out = fixer.fix(&input);
        let (all, pointer) = COUNTS.with(|counts| counts.replace(None)).unwrap();
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.value(), Some(&expected));
        assert_eq!(out.fixes().len(), 1);
        let audit = &out.fixes()[0];
        assert_eq!(audit.path.as_str(), format!("/{key}"));
        assert_eq!(audit.kind, FixKind::EnumCase);
        assert_eq!(audit.before, Some(json!("up")));
        assert_eq!(audit.after, Some(json!("UP")));
        eprintln!("{all} total allocations, {pointer} pointer-sized allocations");
        observations.push(pointer);
    }
    // The array path is newly constructed by the index fast path. Include an
    // escaped Unicode property prefix to protect the precise audit pointer.
    let key = format!("é/~{}", "x".repeat(PATH_BYTES - 9));
    let expected_path = format!("/é~1~0{}/0", "x".repeat(PATH_BYTES - 9));
    assert_eq!(expected_path.len(), PATH_BYTES);
    let input = json!({(&key):["up","UP","no"]}).to_string();
    let fixer = Fixer::new(&json!({"properties":{(&key):{"items":{"enum":["UP"]}}}})).unwrap();
    COUNTS.with(|counts| counts.set(Some((0, 0))));
    let out = fixer.fix(&input);
    let (all, pointer) = COUNTS.with(|counts| counts.replace(None)).unwrap();
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(out.value(), Some(&json!({(&key):["UP","UP","no"]})));
    assert_eq!(out.fixes().len(), 1);
    let audit = &out.fixes()[0];
    assert_eq!(audit.path.as_str(), expected_path);
    assert_eq!(audit.kind, FixKind::EnumCase);
    assert_eq!(audit.before, Some(json!("up")));
    assert_eq!(audit.after, Some(json!("UP")));
    eprintln!(
        "array invalid control: {all} total allocations, {pointer} pointer-sized allocations"
    );
    observations.push(pointer);
    assert_eq!(observations, vec![1, 1, 1, 2]);
}
