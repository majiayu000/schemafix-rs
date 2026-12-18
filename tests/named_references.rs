mod common;

use common::{expect_fixed, expect_invalid_untouched, run};
use schemafix::{FixKind, Fixer, Outcome};
use serde_json::json;

#[test]
fn static_anchors_support_corrections_and_chained_defaults() {
    for draft in ["2019-09", "2020-12"] {
        let schema = json!({
            "$schema": format!("https://json-schema.org/draft/{draft}/schema"),
            "$defs": {
                "setting": {"$anchor":"Count", "type":"integer", "default":4},
                "alias": {"$ref":"#Count"}
            },
            "properties": {"n":{"$ref":"#Count"}, "other":{"$ref":"#/$defs/alias"}},
            "required": ["other"]
        });
        let fixer = Fixer::new(&schema).unwrap();
        let result = fixer.fix(r#"{"n":"3"}"#);
        let paths: Vec<_> = result.fixes().iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["/n", "/other"]);
        let (value, kinds) = expect_fixed(result);
        assert_eq!(value, json!({"n":3, "other":4}));
        assert_eq!(kinds, [FixKind::StringToNumber, FixKind::FillDefault]);
        assert!(matches!(
            fixer.fix(&value.to_string()),
            Outcome::Valid { .. }
        ));
    }
}

#[test]
fn lookups_stay_in_their_resource_and_ignore_literal_keywords() {
    let schema = json!({
        "$defs":{"outer":{"$anchor":"Flag","type":"integer"}},
        "examples":[{"$anchor":"Flag","type":"string"}],
        "properties":{
            "outer":{"$ref":"#Flag"},
            "inner":{
                "$id":"https://example.test/inner",
                "$defs":{"inside":{"$anchor":"Flag","type":"boolean"}},
                "properties":{"value":{"$ref":"#Flag"}}
            }
        }
    });
    let (value, _) = expect_fixed(run(&schema, r#"{"outer":"1","inner":{"value":"TRUE"}}"#));
    assert_eq!(value, json!({"outer":1,"inner":{"value":true}}));
}

#[test]
fn named_branches_and_arrays_repair_only_convertible_values() {
    for keyword in ["anyOf", "oneOf"] {
        let schema = json!({
            "$defs":{"setting":{"$anchor":"Days","type":"integer"}},
            "items":{(keyword):[{"$ref":"#Days"},{"type":"null"}]}
        });
        let (value, _) = expect_fixed(run(&schema, r#"["2",null]"#));
        assert_eq!(value, json!([2, null]));
        assert_eq!(
            expect_invalid_untouched(run(&schema, r#"["two"]"#)),
            json!(["two"])
        );
    }
}

#[test]
fn a_legacy_resource_does_not_use_annotations_as_anchor_definitions() {
    let schema = json!({
        "$schema":"http://json-schema.org/draft-07/schema#",
        "properties":{"row":{
            "$id":"https://example.test/part",
            "definitions":{
                "actual":{"$id":"#Field","type":"integer"},
                "annotation":{"$anchor":"Field","type":"boolean"}
            },
            "properties":{"n":{"$ref":"#Field"}}
        }}
    });
    assert_eq!(
        expect_invalid_untouched(run(&schema, r#"{"row":{"n":"true"}}"#)),
        json!({"row":{"n":"true"}})
    );
}

#[test]
fn a_reused_named_item_rule_retains_the_real_array_index() {
    let schema = json!({
        "$defs":{"kind":{"$anchor":"Mode","enum":["On","Off"]}},
        "items":{"$ref":"#Mode"}
    });
    let result = run(&schema, r#"["ON","Off","oFf","On"]"#);
    let paths: Vec<_> = result.fixes().iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["/0", "/2"]);
    assert_eq!(expect_fixed(result).0, json!(["On", "Off", "Off", "On"]));
}
