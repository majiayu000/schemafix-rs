use schemafix::{Fixer, SalvageOutcome};
use serde_json::{Value, json};

fn array() -> Value {
    json!({"type":"array","items":{"type":"object","required":["id"],"properties":{"id":{"type":"integer"},"tag":{"type":"string"}}}})
}

fn named(arr: Value) -> Value {
    json!({"$schema":"https://json-schema.org/draft/2020-12/schema","$id":"https://example.invalid/root",
        "type":"object","required":["rows/~","run"],"properties":{"rows/~":arr,"run":{"type":"object"}}})
}

#[test]
fn audit_preserves_original_value_positions_and_ordinary_fixes() {
    let fixer = Fixer::new(&named(array())).unwrap();
    let raw = json!({"rows/~":[{"tag":"bad"},{"id":1},{"id":"2"},{"id":"3","tag":false},{"id":4}],"run":{"preserve":true}}).to_string();
    let SalvageOutcome::Salvaged {
        value,
        fixes,
        removed,
    } = fixer.fix_dropping_invalid_items(&raw)
    else {
        panic!("expected successful audited omission")
    };
    assert_eq!(
        value,
        json!({"rows/~":[{"id":1},{"id":2},{"id":4}],"run":{"preserve":true}})
    );
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[0].path.as_str(), "/rows~1~0/0");
    assert_eq!(removed[0].before, json!({"tag":"bad"}));
    assert_eq!(removed[1].path.as_str(), "/rows~1~0/3");
    assert_eq!(removed[1].before, json!({"id":"3","tag":false}));
    assert_eq!(removed[1].errors[0].path.as_str(), "/rows~1~0/3/tag");
    assert!(!removed[1].errors[0].message.is_empty());
    assert_eq!(
        fixes.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        ["/rows~1~0/2/id", "/rows~1~0/3/id"]
    );
    assert_eq!(
        fixer.fix(&raw).value().unwrap()["rows/~"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
}

#[test]
fn unsupported_and_unsuccessful_attempts_return_exact_ordinary_outcome() {
    let mixed = json!([{"id":1},{"tag":false},{"id":3}]);
    let mut cases = vec![
        (array(), json!([{}, {}])),
        (array(), json!([{"id":"2"},{"id":3}])),
        (array(), json!([])),
        (array(), json!({"id":1})),
        (
            json!({"type":"array","items":{"type":"integer"},"uniqueItems":true}),
            json!([1, 1]),
        ),
        (
            json!({"type":"array","items":{"type":"integer"},"minItems":3}),
            json!([1, "N/A", 3]),
        ),
        (
            json!({"type":"array","items":{"type":"integer"},"contains":{"const":"N/A"}}),
            json!([1, "N/A", 3]),
        ),
        (
            json!({"type":"array","prefixItems":[{"type":"object"}],"items":array()["items"]}),
            mixed.clone(),
        ),
        (
            json!({"type":"array","items":{"$ref":"#/$defs/row"},"$defs":{"row":array()["items"]}}),
            mixed.clone(),
        ),
        (
            json!({"$schema":"http://json-schema.org/draft-07/schema#","type":"array","items":array()["items"]}),
            mixed.clone(),
        ),
        (
            json!({"type":"array","items":{"anyOf":[array()["items"],{"type":"boolean"}]}}),
            mixed,
        ),
        (
            json!({"type":"object","required":["a","b"],"properties":{"a":array(),"b":{"type":"integer"}}}),
            json!({"a":[{"id":1},{}],"b":"N/A"}),
        ),
        (
            json!({"type":"object","properties":{"a":array(),"b":array()}}),
            json!({"a":[{"id":1},{}],"b":[{}]}),
        ),
        (
            json!({"type":"array","items":{"type":"string","pattern":"^[a-z]+$"}}),
            json!(["ok", "123"]),
        ),
    ];
    for (schema, data) in cases.drain(..) {
        let fixer = Fixer::new(&schema).unwrap();
        let raw = data.to_string();
        assert_eq!(
            fixer.fix_dropping_invalid_items(&raw),
            SalvageOutcome::Unchanged(fixer.fix(&raw)),
            "{schema} {data}"
        );
    }
    let fixer = Fixer::new(&array()).unwrap();
    for raw in [
        "prose [{\"id\":1},{}]",
        r#"[{"id":1,"id":2},{}]"#,
        r#"[{"id":1},{}"#,
    ] {
        assert_eq!(
            fixer.fix_dropping_invalid_items(raw),
            SalvageOutcome::Unchanged(fixer.fix(raw))
        );
    }
}

#[test]
fn successful_root_and_multiple_named_groups_preserve_order() {
    let fixer = Fixer::new(&array()).unwrap();
    let raw = "[{\"id\":1},{},{\"id\":2},{}]";
    let SalvageOutcome::Salvaged { value, removed, .. } = fixer.fix_dropping_invalid_items(raw)
    else {
        panic!()
    };
    assert_eq!(value, json!([{"id":1},{"id":2}]));
    assert_eq!(
        removed.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
        ["/1", "/3"]
    );
    let fixer =
        Fixer::new(&json!({"type":"object","properties":{"a":array(),"b":array()}})).unwrap();
    let SalvageOutcome::Salvaged { value, removed, .. } =
        fixer.fix_dropping_invalid_items(r#"{"a":[{"id":1},{}],"b":[{},{"id":2}]}"#)
    else {
        panic!()
    };
    assert_eq!(value, json!({"a":[{"id":1}],"b":[{"id":2}]}));
    assert_eq!(
        removed.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
        ["/a/1", "/b/0"]
    );
}
