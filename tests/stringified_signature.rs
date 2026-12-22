mod common;

use common::{expect_invalid_untouched, run};
use schemafix::{FixKind, Outcome};
use serde_json::json;

#[test]
fn decode_bom_prefixed_array_instead_of_wrapping_the_serialized_text() {
    let schema = json!({"properties":{"notes":{"type":"array","items":{"type":"string"}}}});
    let expected = json!(["one", "\u{feff}two"]);
    let encoded = json!(format!("\u{feff}{expected}"));
    let raw = json!({"notes": encoded});
    let Outcome::Fixed { value, fixes } = run(&schema, &raw.to_string()) else {
        panic!("expected the encoded array to be decoded");
    };
    assert_eq!(value, json!({"notes": expected}));
    assert_eq!(fixes.len(), 1);
    assert_eq!(fixes[0].kind, FixKind::ParseStringifiedJson);
    assert_eq!(fixes[0].path.as_str(), "/notes");
    assert_eq!(fixes[0].before, Some(encoded));
    assert_eq!(fixes[0].after, Some(expected));
}

#[test]
fn decode_bom_prefixed_object_then_correct_children_and_keep_signature_in_keys() {
    let schema = json!({"type":"object","properties":{"id":{"type":"integer"}}});
    let data = json!({"id":"7", "\u{feff}key":"\u{feff}value"});
    let raw = json!(format!("\u{feff} {data}")).to_string();
    let Outcome::Fixed { value, fixes } = run(&schema, &raw) else {
        panic!("expected a decoded object");
    };
    assert_eq!(value, json!({"id":7,"\u{feff}key":"\u{feff}value"}));
    assert_eq!(fixes.len(), 2);
    assert_eq!(fixes[0].kind, FixKind::ParseStringifiedJson);
    assert_eq!(fixes[1].kind, FixKind::StringToNumber);
}

#[test]
fn only_one_initial_signature_on_a_matching_container_is_ignored() {
    let schema = json!({"type":"object"});
    for text in [
        "\u{feff}[]",
        "\u{feff}bad",
        "\u{feff}\u{feff}{}",
        " \u{feff}{}",
    ] {
        let raw = json!(text).to_string();
        assert_eq!(expect_invalid_untouched(run(&schema, &raw)), json!(text));
    }
    let text = "\u{feff}{}";
    let raw = json!(text).to_string();
    let union = json!({"type":["object","string"]});
    assert!(matches!(run(&union, &raw), Outcome::Valid { value } if value == json!(text)));
}
