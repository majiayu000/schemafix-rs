use schemafix::{JsonPointer, Outcome, SchemaViolation};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Measure = Measure;

#[test]
fn escaped_pointer_hints_reserve_the_emitted_length() {
    let raw = "/Résumé/\n\t\r\u{1}\u{8}\u{c}\"\\雪".repeat(8);
    let display = serde_json::to_string(&raw).unwrap();
    let errors = (0..1024)
        .map(|i| SchemaViolation {
            path: JsonPointer::from(raw.as_str()),
            message: format!("sample violation {i}"),
        })
        .chain([
            SchemaViolation {
                path: JsonPointer::from(""),
                message: "root control".to_owned(),
            },
            SchemaViolation {
                path: JsonPointer::from("/normal/雪"),
                message: "ordinary control".to_owned(),
            },
        ])
        .collect();
    let outcome = Outcome::Invalid {
        value: None,
        fixes: vec![],
        errors,
    };
    let before = ALLOCATIONS.load(Relaxed);
    let actual = outcome.retry_hint().unwrap();
    let requests = ALLOCATIONS.load(Relaxed) - before;
    let lines: Vec<_> = actual.lines().skip(2).collect();
    assert_eq!(lines.len(), 1026);
    for (i, line) in lines[..1024].iter().enumerate() {
        assert_eq!(*line, format!("- {display}: sample violation {i}"));
    }
    assert_eq!(lines[1024], "- (root): root control");
    assert_eq!(lines[1025], "- /normal/雪: ordinary control");
    eprintln!(
        "{requests} allocations; length {}; capacity {}",
        actual.len(),
        actual.capacity()
    );
    assert_eq!(actual.capacity(), actual.len());
    assert!(
        requests <= 2,
        "escaped paths should not allocate temporary strings"
    );
    let all_controls: String = (0..=31).map(char::from).collect();
    let mixed = format!("/雪{all_controls}/\"\\/é");
    assert_eq!(
        JsonPointer::from(mixed.as_str()).to_string(),
        serde_json::to_string(&mixed).unwrap()
    );
}
