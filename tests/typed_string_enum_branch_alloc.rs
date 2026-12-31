use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

const PAYLOAD_BYTES: usize = 131_071;

fn count(size: usize) {
    if size == PAYLOAD_BYTES {
        let _ = ALLOCATIONS.try_with(|count| {
            if let Some(n) = count.get() {
                count.set(Some(n + 1));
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

fn measured(fixer: &Fixer, input: &str) -> (Outcome, usize) {
    ALLOCATIONS.with(|count| count.set(Some(0)));
    let out = fixer.fix(input);
    let count = ALLOCATIONS.with(|count| count.replace(None)).unwrap();
    (out, count)
}

#[test]
fn typed_string_enum_trials_avoid_cloning_unmodified_payload() {
    let payload = "x".repeat(PAYLOAD_BYTES);
    let corrected = payload.to_ascii_uppercase();
    let input = json!(payload).to_string();
    let mut observations = Vec::new();
    for keyword in ["anyOf", "oneOf"] {
        let typed = Fixer::new(&json!({(keyword):[
            {"type":"string","enum":["unrelated"]},
            {"type":"string","enum":[format!("X{}", &payload[1..]), format!("xX{}", &payload[2..])]},
            {"type":"string","enum":[corrected.clone()],"maxLength":10},
            {"type":"string","enum":[corrected.clone()],"minLength":PAYLOAD_BYTES}
        ]})).unwrap();
        let control = Fixer::new(&json!({(keyword):[
            {"enum":["unrelated"]},
            {"enum":[format!("X{}", &payload[1..]), format!("xX{}", &payload[2..])]},
            {"type":"string","enum":[corrected.clone()],"maxLength":10},
            {"enum":[corrected.clone()]}
        ]}))
        .unwrap();
        let (actual, observed) = measured(&typed, &input);
        let (expected, baseline) = measured(&control, &input);
        assert!(matches!(actual, Outcome::Fixed { .. }));
        assert_eq!(actual.value(), Some(&json!(corrected)));
        assert_eq!(actual.value(), expected.value());
        assert_eq!(actual.fixes(), expected.fixes());
        assert_eq!(actual.fixes().len(), 1);
        assert_eq!(actual.fixes()[0].kind, FixKind::EnumCase);
        eprintln!("{keyword}: typed {observed}, control {baseline} payload allocations");
        // Parsing, selected candidate, rejected candidate and audit clone.
        observations.push(observed);
    }
    assert!(observations.iter().all(|n| *n <= 4), "{observations:?}");
}

#[test]
fn typed_string_enum_trial_preserves_assertions_and_non_string_coercion() {
    for keyword in ["anyOf", "oneOf"] {
        let repaired = Fixer::new(&json!({(keyword):[
            {"type":"string","enum":["UP","7"],"minLength":1},
            {"type":"boolean"}
        ]}))
        .unwrap();
        for (input, expected, kinds) in [
            (r#""up""#, json!("UP"), vec![FixKind::EnumCase]),
            (
                r#"["up"]"#,
                json!("UP"),
                vec![FixKind::UnwrapSingleton, FixKind::EnumCase],
            ),
            ("7", json!("7"), vec![FixKind::NumberToString]),
            ("true", json!(true), vec![]),
        ] {
            let out = repaired.fix(input);
            assert_eq!(out.value(), Some(&expected));
            assert_eq!(
                out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
                kinds
            );
        }
        let constrained = Fixer::new(&json!({(keyword):[
            {"type":"string","enum":["UP"],"maxLength":1}
        ]}))
        .unwrap();
        let out = constrained.fix(r#""up""#);
        assert!(matches!(out, Outcome::Invalid { .. }));
        assert_eq!(out.value(), Some(&json!("up")));
        assert!(out.fixes().is_empty());
    }
    let ambiguous = Fixer::new(&json!({"oneOf":[
        {"type":"string","enum":["UP"],"minLength":2},
        {"type":"string","enum":["UP"],"maxLength":2}
    ]}))
    .unwrap();
    let out = ambiguous.fix(r#""up""#);
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(out.value(), Some(&json!("up")));
    assert!(out.fixes().is_empty());
}

#[test]
fn nullable_enum_trials_avoid_cloning_unmatched_strings() {
    let payload = "x".repeat(PAYLOAD_BYTES);
    let input = json!(payload).to_string();
    for keyword in ["anyOf", "oneOf"] {
        let run = |ty| {
            let fixer = Fixer::new(&json!({(keyword):[
                {"type":ty,"enum":["other",null]},
                {"type":ty,"enum":[payload.to_uppercase()],"maxLength":1},
                {"type":ty,"enum":[payload.to_uppercase()]}
            ]}))
            .unwrap();
            measured(&fixer, &input)
        };
        let (expected, baseline) = run(json!("string"));
        let (out, actual) = run(json!(["string", "null"]));
        assert_eq!(out, expected);
        assert!(matches!(out, Outcome::Fixed { .. }));
        assert_eq!(out.fixes()[0].kind, FixKind::EnumCase);
        eprintln!("{keyword} nullable payload allocations: {actual}; string control: {baseline}");
        assert_eq!(actual, baseline);
    }
}
