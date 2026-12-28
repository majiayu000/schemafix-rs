#![cfg(feature = "schemars")]

use schemafix::{Fixer, Outcome, parse};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use std::alloc::{GlobalAlloc, Layout, System};
use std::borrow::Cow;
use std::cell::Cell;

const ANNOTATION_BYTES: usize = 131_071;
thread_local! { static COPIES: Cell<Option<usize>> = const { Cell::new(None) }; }
struct Measure;

fn count(size: usize) {
    if size == ANNOTATION_BYTES {
        let _ = COPIES.try_with(|c| {
            if let Some(n) = c.get() {
                c.set(Some(n + 1));
            }
        });
    }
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

#[derive(Debug, Deserialize, PartialEq)]
#[serde(transparent)]
struct Sample(u32);

impl JsonSchema for Sample {
    fn schema_name() -> Cow<'static, str> {
        "Sample".into()
    }
    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({
            "type": "integer",
            "minimum": 0,
            "description": "x".repeat(ANNOTATION_BYTES)
        })
    }
}

fn measure<T>(f: impl FnOnce() -> T) -> (T, usize) {
    COPIES.set(Some(0));
    let result = f();
    let count = COPIES.replace(None).unwrap();
    (result, count)
}

#[test]
fn typed_parse_moves_generated_schema_instead_of_cloning_annotation() {
    // Initialize shared validation internals outside both measurements.
    let _ = parse::<Sample>("7").unwrap();
    let (borrowed, old) = measure(|| {
        let schema = schemars::schema_for!(Sample).to_value();
        let outcome = Fixer::new(&schema).unwrap().fix(r#""42""#);
        let Outcome::Fixed { value, fixes } = outcome else {
            panic!("expected fixed value");
        };
        (serde_json::from_value::<Sample>(value).unwrap(), fixes)
    });
    let (owned, new) = measure(|| parse::<Sample>(r#""42""#).unwrap());
    assert_eq!(owned, borrowed);
    assert_eq!(owned.0, Sample(42));
    eprintln!("generated annotation allocations: borrowed={old}, typed={new}");
    assert_eq!(new + 1, old);
}
