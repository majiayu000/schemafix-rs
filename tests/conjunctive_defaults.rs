mod common;

use common::{expect_invalid_untouched, run, run_with};
use schemafix::{FixKind, FixOptions, Outcome};
use serde_json::json;

#[test]
fn an_unconditional_requirement_can_use_the_parent_property_default() {
    let schema = json!({
        "properties": {"query": {
            "properties": {"limit": {"type":"integer", "default": 10}},
            "allOf": [{"required":["limit"]}, {"required":["limit"]}]
        }}
    });
    let out = run(&schema, r#"{"query":{}}"#);
    assert!(matches!(out, Outcome::Fixed { .. }));
    assert_eq!(out.value(), Some(&json!({"query":{"limit":10}})));
    assert_eq!(out.fixes().len(), 1);
    let fix = &out.fixes()[0];
    assert_eq!(fix.path.as_str(), "/query/limit");
    assert_eq!(fix.kind, FixKind::FillDefault);
    assert_eq!(fix.before, None);
    assert_eq!(fix.after, Some(json!(10)));
}

#[test]
fn a_property_declared_in_an_all_of_member_can_supply_a_separate_requirement() {
    let definition = json!({"properties": {"mode": {"default":"compact"}}});
    let requirement = json!({"required":["mode"]});
    for schema in [
        json!({"required":["mode"], "allOf":[definition]}),
        json!({"allOf":[requirement,definition]}),
        json!({"allOf":[definition,requirement]}),
    ] {
        let out = run(&schema, "{}");
        assert!(matches!(out, Outcome::Fixed { .. }), "{schema}: {out:?}");
        assert_eq!(out.value(), Some(&json!({"mode":"compact"})));
        assert_eq!(out.fixes().len(), 1);
    }
}

#[test]
fn do_not_guess_between_competing_defaults_or_conditional_requirements() {
    let conflicting = json!({"required":["k"], "allOf":[
        {"properties":{"k":{"default":1}}}, {"properties":{"k":{"default":2}}}
    ]});
    assert_eq!(expect_invalid_untouched(run(&conflicting, "{}")), json!({}));
    let optional = json!({"properties":{"k":{"default":1}}, "allOf":[
        {"anyOf":[{"required":["k"]},{"required":["other"]}]}
    ]});
    assert_eq!(expect_invalid_untouched(run(&optional, "{}")), json!({}));
}

#[test]
fn respect_opt_out_and_explicit_fields() {
    let schema = json!({"properties":{"k":{"default":1}}, "allOf":[{"required":["k"]}]});
    let opts = FixOptions {
        fill_defaults: false,
        ..FixOptions::default()
    };
    assert_eq!(
        expect_invalid_untouched(run_with(&schema, "{}", opts)),
        json!({})
    );
    assert!(
        matches!(run(&schema, r#"{"k":null}"#), Outcome::Valid { value } if value == json!({"k":null}))
    );
}

#[test]
fn leave_reference_siblings_and_absent_optional_parents_alone() {
    let legacy = json!({
        "$schema":"http://json-schema.org/draft-04/schema#",
        "definitions":{"n":{"type":"integer"}},
        "allOf":[{"properties":{"k":{"$ref":"#/definitions/n","default":1}}},{"required":["k"]}]
    });
    assert_eq!(expect_invalid_untouched(run(&legacy, "{}")), json!({}));
    let optional = json!({
        "properties":{
            "settings":{"properties":{"k":{"default":1}},"allOf":[{"required":["k"]}]},
            "n":{"type":"integer"}
        }
    });
    let out = run(&optional, r#"{"n":"2"}"#);
    assert_eq!(out.value(), Some(&json!({"n":2})));
    assert_eq!(out.fixes().len(), 1);
}

#[test]
fn identical_conjunctive_property_definitions_supply_one_default() {
    let property = json!({"properties":{"k":{"type":"integer","default":1}}});
    let schema = json!({"required":["k"], "allOf":[property, property]});
    let out = run(&schema, "{}");
    assert!(matches!(out, Outcome::Fixed { .. }), "{out:?}");
    assert_eq!(out.value(), Some(&json!({"k":1})));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::FillDefault);
}

#[test]
fn unconstrained_properties_do_not_hide_a_separate_required_default() {
    let definition = json!({"properties":{"k":{"type":"integer","default":7}}});
    for noop in [
        json!({}),
        json!(true),
        json!({"title":"Title"}),
        json!({"description":"Description"}),
        json!({"examples":[7]}),
        json!({"deprecated":true}),
        json!({"readOnly":true}),
        json!({"writeOnly":false}),
        json!({"title":"Title","description":"Description","examples":[]}),
    ] {
        let placeholder = json!({"properties":{"k":noop}});
        for schema in [
            json!({"required":["k"],"properties":{"k":noop},"allOf":[definition]}),
            json!({"required":["k"],"allOf":[placeholder,definition]}),
            json!({"required":["k"],"allOf":[definition,placeholder]}),
        ] {
            let out = run(&schema, "{}");
            assert!(matches!(out, Outcome::Fixed { .. }), "{schema}: {out:?}");
            assert_eq!(out.value(), Some(&json!({"k":7})));
            assert_eq!(out.fixes().len(), 1);
            let fix = &out.fixes()[0];
            assert_eq!(fix.kind, FixKind::FillDefault);
            assert_eq!(fix.path.as_str(), "/k");
            assert_eq!(fix.before, None);
            assert_eq!(fix.after, Some(json!(7)));
        }
    }
}

#[test]
fn false_and_competing_property_schemas_still_block_the_join() {
    let definition = json!({"properties":{"k":{"type":"integer","default":7}}});
    for other in [
        json!(false),
        json!({"default":9}),
        json!({"default":null,"title":"A competing default"}),
        json!({"type":"string"}),
        json!({"title":"Documented","minimum":0}),
        json!({"title":"Documented","x-extension":true}),
    ] {
        let schema = json!({"required":["k"],"allOf":[
            {"properties":{"k":other}}, definition
        ]});
        assert_eq!(expect_invalid_untouched(run(&schema, "{}")), json!({}));
    }
}

#[test]
fn an_annotated_null_default_is_still_a_default() {
    let schema = json!({"required":["k"],"allOf":[
        {"properties":{"k":{"description":"Metadata only"}}},
        {"properties":{"k":{"title":"A default","default":null}}}
    ]});
    let out = run(&schema, "{}");
    assert!(matches!(out, Outcome::Fixed { .. }), "{out:?}");
    assert_eq!(out.value(), Some(&json!({"k":null})));
    assert_eq!(out.fixes().len(), 1);
    assert_eq!(out.fixes()[0].kind, FixKind::FillDefault);
    assert_eq!(out.fixes()[0].after, Some(json!(null)));
}
