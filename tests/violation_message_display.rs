use schemafix::{Fixer, JsonPointer, Outcome, SchemaViolation};
use serde_json::json;

#[test]
fn unlisted_property_with_newline_remains_one_problem() {
    let schema = json!({"type":"object", "additionalProperties":false});
    let key = "session\nnotes";
    let raw = json!({(key): 7}).to_string();
    let outcome = Fixer::new(&schema).unwrap().fix(&raw);
    let Outcome::Invalid { errors, .. } = &outcome else {
        panic!("unexpected outcome: {outcome:?}");
    };
    assert_eq!(errors.len(), 1);
    let message = &errors[0].message;
    assert!(message.contains(key));
    let expected = format!("- (root): {}", serde_json::to_string(message).unwrap());
    let owned = outcome.retry_hint().unwrap();
    assert_eq!(owned.lines().count(), 3);
    assert_eq!(owned.lines().last(), Some(expected.as_str()));
    assert_eq!(owned.capacity(), owned.len());
    assert_eq!(outcome.retry_hint_display().unwrap().to_string(), owned);
}

#[test]
fn ordinary_messages_stay_verbatim_and_control_text_round_trips() {
    let all: String = (0..=31).map(char::from).collect();
    for message in ["", "unknown \"field\" in 雪\\notes", &all] {
        let violation = SchemaViolation {
            path: JsonPointer::from("/record"),
            message: message.to_owned(),
        };
        let expected = if message == all {
            serde_json::to_string(message).unwrap()
        } else {
            message.to_owned()
        };
        assert_eq!(violation.to_string(), format!("/record: {expected}"));
        assert_eq!(violation.message, message);
    }
}
