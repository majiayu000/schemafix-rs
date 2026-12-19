mod common;

use common::{expect_fixed, run};
use schemafix::FixKind;
use serde_json::json;

#[test]
fn extracts_complete_repairable_containers_with_single_quoted_brackets() {
    for (raw, expected) in [
        ("Result: {'a': '}', 'b': 2} done", json!({"a":"}","b":2})),
        (
            "Result: ['\u{6c49} ]', 'it\\'s [fine]', 2] done",
            json!(["汉 ]", "it's [fine]", 2]),
        ),
        (
            "Result: { /* example } */ 'a': '}', 'b': 2} done",
            json!({"a":"}","b":2}),
        ),
        ("Result: {'a}': 1, 'b': 2} done", json!({"a}":1,"b":2})),
    ] {
        let (value, kinds) = expect_fixed(run(&json!({}), raw));
        assert_eq!(value, expected, "{raw}");
        assert_eq!(kinds, [FixKind::ExtractJson, FixKind::SyntaxRepair]);
    }
}

#[test]
fn double_quotes_and_apostrophes_inside_bare_words_keep_their_behavior() {
    let raw = r#"Result: {"a":"} and '","b":2} done"#;
    let (value, kinds) = expect_fixed(run(&json!({}), raw));
    assert_eq!(value, json!({"a":"} and '","b":2}));
    assert_eq!(kinds, [FixKind::ExtractJson]);
    // A bare apostrophe is not a string opener for the span scanner even
    // when the downstream syntax repairer cannot interpret the bare word.
    let raw = "Result: {name: don't, value: 2} done";
    let outcome = run(&json!({}), raw);
    assert_eq!(
        outcome.fixes()[0].after,
        Some(json!("{name: don't, value: 2}"))
    );
}
