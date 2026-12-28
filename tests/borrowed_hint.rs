use schemafix::{JsonPointer, Outcome, SchemaViolation};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Measure;
static BYTES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BYTES.fetch_add(layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        BYTES.fetch_add(size, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Measure = Measure;

struct Counter(usize);
impl Write for Counter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

#[test]
fn borrowed_display_matches_owned_hint_without_allocating_text() {
    let raw = format!("/雪/\n\t\r\u{1}\u{8}\u{c}\"\\{}", "x".repeat(160));
    let errors = (0..4096)
        .map(|i| SchemaViolation {
            path: JsonPointer::from(raw.as_str()),
            message: format!("sample violation {i}"),
        })
        .chain([
            SchemaViolation {
                path: JsonPointer::root(),
                message: "root".into(),
            },
            SchemaViolation {
                path: JsonPointer::from("/ordinary/雪"),
                message: "plain".into(),
            },
        ])
        .collect();
    let outcome = Outcome::Invalid {
        value: None,
        fixes: vec![],
        errors,
    };
    let before = BYTES.load(Relaxed);
    let owned = outcome.retry_hint().unwrap();
    let owned_bytes = BYTES.load(Relaxed) - before;
    let hint = outcome.retry_hint_display().unwrap();
    let mut counter = Counter(0);
    let before = BYTES.load(Relaxed);
    write!(counter, "{hint}").unwrap();
    let borrowed_bytes = BYTES.load(Relaxed) - before;
    assert_eq!(counter.0, owned.len());
    assert_eq!(hint.to_string(), owned);
    eprintln!(
        "owned {owned_bytes} bytes, streaming {borrowed_bytes} bytes; output {}",
        owned.len()
    );
    assert!(owned_bytes >= owned.len());
    assert_eq!(borrowed_bytes, 0);

    let valid = Outcome::Valid {
        value: serde_json::json!(1),
    };
    assert!(valid.retry_hint_display().is_none());
    let fixed = Outcome::Fixed {
        value: serde_json::json!(1),
        fixes: vec![],
    };
    assert!(fixed.retry_hint_display().is_none());
    let empty = Outcome::Invalid {
        value: None,
        fixes: vec![],
        errors: vec![],
    };
    assert_eq!(
        empty.retry_hint_display().unwrap().to_string(),
        empty.retry_hint().unwrap()
    );
    struct Reject;
    impl Write for Reject {
        fn write_str(&mut self, _: &str) -> fmt::Result {
            Err(fmt::Error)
        }
    }
    assert!(write!(Reject, "{hint}").is_err());
}
