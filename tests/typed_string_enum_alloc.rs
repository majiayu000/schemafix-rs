use schemafix::FixKind;
use schemafix::{Fixer, Outcome};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Measure;
thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|count| {
        if let Some(n) = count.get() {
            count.set(Some(n + 1));
        }
    });
}

unsafe impl GlobalAlloc for Measure {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_allocation();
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
    (out, ALLOCATIONS.with(|count| count.replace(None)).unwrap())
}

#[test]
fn matching_typed_string_enums_skip_unused_paths() {
    let input = json!({
      "rows": vec![json!({"é/~":"TEXT","extra":"UP","count":"7"});1024],
      "strings": vec!["TEXT";1024]
    })
    .to_string();
    let schema = |e| {
        json!({"properties":{
          "rows":{"items":{"properties":{"é/~":e,"count":{"type":"integer"}},"additionalProperties":e}},
          "strings":{"items":e}
        }})
    };
    let control = Fixer::new(&schema(json!({"type":"string","minLength":1}))).unwrap();
    let typed = Fixer::new(&schema(
        json!({"type":"string","enum":["TEXT","UP"],"minLength":1}),
    ))
    .unwrap();
    let (before, baseline) = measured(&control, &input);
    let (after, actual) = measured(&typed, &input);
    assert!(matches!(after, Outcome::Fixed { .. }));
    assert_eq!(after.value(), before.value());
    assert_eq!(after.fixes(), before.fixes());
    assert_eq!(after.fixes().len(), 1024);
    eprintln!("typed string enum allocations: {actual}; matching leaf control: {baseline}");
    assert_eq!(actual, baseline);
}

#[test]
fn typed_enum_keeps_case_unwrap_number_and_validation() {
    let typed =
        Fixer::new(&json!({"items":{"type":"string","enum":["TEXT","7","UP","on","ON"]}})).unwrap();
    let out = typed.fix(r#"["text",["up"],7,"ON","On","no"]"#);
    assert!(matches!(out, Outcome::Invalid { .. }));
    assert_eq!(
        out.value(),
        Some(&json!(["TEXT", "UP", "7", "ON", "On", "no"]))
    );
    assert_eq!(
        out.fixes().iter().map(|f| f.kind).collect::<Vec<_>>(),
        vec![
            FixKind::EnumCase,
            FixKind::UnwrapSingleton,
            FixKind::EnumCase,
            FixKind::NumberToString
        ]
    );
}

#[test]
fn nullable_enum_skips_paths_for_matching_strings() {
    let raw = json!({
        "rows": vec![json!({"mode":"ON","extra":"OFF","n":"2"}); 1024],
        "modes": vec!["ON"; 1024],
    })
    .to_string();
    let run = |ty| {
        let mode = json!({"type":ty,"enum":["ON","OFF",null],"minLength":2});
        let fixer = Fixer::new(&json!({"properties":{
            "rows":{"items":{"properties":{"mode":mode,"n":{"type":"integer"}},
                "additionalProperties":mode}},
            "modes":{"items":mode}
        }}))
        .unwrap();
        measured(&fixer, &raw)
    };
    let (control, baseline) = run(json!("string"));
    let (out, actual) = run(json!(["null", "string"]));
    assert_eq!(out, control);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.fixes().len(), 1024);
    eprintln!("nullable enum allocations: {actual}; string control: {baseline}");
    assert_eq!(actual, baseline);
}

#[test]
fn string_unions_keep_non_string_and_nested_corrections() {
    let fixer = Fixer::new(&json!({"items":{
        "type":["string","null","array"],"enum":["ON",null,[7]],
        "items":{"type":"integer"}
    }}))
    .unwrap();
    let out = fixer.fix(r#"["on",null,["7"]]"#);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!(["ON", null, [7]])));
    let scalar = Fixer::new(&json!({"items":{
        "type":["string","null"],"enum":["ON","7",null]
    }}))
    .unwrap();
    let out = scalar.fix(r#"[null,7,["on"]]"#);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!([null, "7", "ON"])));
}

#[test]
fn repeated_numeric_enum_children_reuse_leaf_paths() {
    let run = |extra: bool, raw: &str| {
        let mut code = json!({"type":["integer","null"],"enum":[0,1,2,null],"minimum":0});
        if extra {
            // An opaque keyword forces ordinary traversal of each child.
            code["x-reference"] = json!(true);
        }
        let fixer = Fixer::new(&json!({"properties":{
            "codes":{"items":code},
            "byKey":{"additionalProperties":code}
        }}))
        .unwrap();
        measured(&fixer, raw)
    };
    let mut by_key = serde_json::Map::new();
    for n in 0..512 {
        by_key.insert(format!("a~/{n}"), json!("2"));
    }
    let raw = json!({"codes":vec!["1";512],"byKey":by_key}).to_string();
    let (reference, slow) = run(true, &raw);
    let (actual, fast) = run(false, &raw);
    assert_eq!(actual, reference);
    assert!(matches!(actual, Outcome::Fixed { .. }));
    assert_eq!(actual.fixes().len(), 1024);
    eprintln!("numeric enum allocations: {fast}; ordinary traversal: {slow}");
    assert!(fast + 1024 <= slow);
}

#[test]
fn shared_enums_preserve_full_audits_and_validation() {
    let values = json!([1,0,"0","2","3","Bad","on",["on"],[1],["1"],true,"false","null",null,{},[],[1,2],{"a":"1"}]);
    let mut by_key = serde_json::Map::new();
    for (index, value) in values.as_array().unwrap().iter().enumerate() {
        by_key.insert(format!("é~/{index}"), value.clone());
    }
    let raw = json!({"codes":values,"byKey":by_key}).to_string();
    for mut code in [
        json!({"type":"integer","enum":[0,1]}),
        json!({"type":["boolean","null"],"enum":[false,null]}),
        json!({"type":"integer","enum":[0,1,"ON"]}),
        json!({"type":["string","null"],"enum":["ON",null]}),
        json!({"type":"array","enum":[[1],[2]]}),
        json!({"type":"object","enum":[{"a":1}],"properties":{"a":{"type":"integer"}}}),
    ] {
        let run = |child: &serde_json::Value| {
            Fixer::new(&json!({"properties":{
                "codes":{"items":child},
                "byKey":{"additionalProperties":child}
            }}))
            .unwrap()
            .fix(&raw)
        };
        let actual = run(&code);
        assert!(matches!(actual, Outcome::Invalid { .. }));
        code["x-reference"] = json!(true);
        assert_eq!(actual, run(&code));
    }
}
