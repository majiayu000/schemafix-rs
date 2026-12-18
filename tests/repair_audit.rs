use schemafix::{FixKind, Fixer, JsonPointer, Outcome};
use serde_json::json;

#[test]
fn repair_keeps_exact_text_separate_from_the_parsed_value() {
    let fixer = Fixer::new(&json!({"type": "object"})).unwrap();
    let raw = r#"{"message":"清风🎐\nline",}"#;
    let clean = r#"{"message":"清风🎐\nline"}"#;
    let result = fixer.fix(raw);
    assert_eq!(result.value(), Some(&json!({"message": "清风🎐\nline"})));
    let [repair] = result.fixes() else {
        panic!("expected one repair: {result:?}");
    };
    assert_eq!(repair.kind, FixKind::SyntaxRepair);
    assert_eq!(repair.path, JsonPointer::root());
    assert_eq!(repair.before, Some(json!(raw)));
    assert_eq!(repair.after, Some(json!(clean)));
    assert!(matches!(fixer.fix(clean), Outcome::Valid { .. }));
}

#[test]
fn extracted_and_repaired_text_form_a_continuous_audit() {
    let fixer = Fixer::new(&json!({"type": "array"})).unwrap();
    let raw = "Results:\n[1,2,]\nDone.";
    let result = fixer.fix(raw);
    assert_eq!(result.value(), Some(&json!([1, 2])));
    let [extract, repair] = result.fixes() else {
        panic!("expected extraction then repair: {result:?}");
    };
    assert_eq!(extract.kind, FixKind::ExtractJson);
    assert_eq!(extract.before, Some(json!(raw)));
    assert_eq!(extract.after, Some(json!("[1,2,]")));
    assert_eq!(repair.kind, FixKind::SyntaxRepair);
    assert_eq!(repair.before, extract.after);
    assert_eq!(repair.after, Some(json!("[1,2]")));
}

#[test]
fn stripped_comments_are_only_in_the_before_text() {
    let fixer = Fixer::new(&json!({"type": "object"})).unwrap();
    let note = "observations ".repeat(100);
    let raw = format!("{{\"message\":/*{note}*/\"ok\",}}");
    let result = fixer.fix(&raw);
    let [repair] = result.fixes() else {
        panic!("expected one repair: {result:?}");
    };
    assert_eq!(repair.before, Some(json!(raw)));
    assert_eq!(repair.after, Some(json!(r#"{"message":"ok"}"#)));
    assert_eq!(result.value(), Some(&json!({"message": "ok"})));
}
