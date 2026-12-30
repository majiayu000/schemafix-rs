use schemafix::{FixKind, FixOptions, Fixer, Outcome};
use serde_json::{Value, json};
use std::time::Instant;

#[test]
fn repeated_split_defaults_keep_exact_order_and_explicit_values() {
    let names: Vec<String> = (0..24).map(|i| format!("key_{i:02}")).collect();
    let mut parts = vec![json!({"required": names})];
    for (i, name) in names.iter().enumerate() {
        parts.push(json!({"properties": {(name): {"type":"integer","default":i}}}));
        parts.push(json!({"properties": {(name): {"description":"annotation"}}}));
    }
    // A duplicate requirement does not duplicate the audit; explicit values
    // and the direct property-default path retain their old behavior.
    parts.push(json!({"required":[names[0]]}));
    let schema = json!({"type":"array","items":{"allOf":parts}});
    let raw = serde_json::to_string(
        &(0..128)
            .map(|i| {
                if i % 2 == 0 {
                    json!({(names[0].as_str()):42})
                } else {
                    json!({})
                }
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let fixer = Fixer::new(&schema).unwrap();
    let mut samples = Vec::new();
    for _ in 0..4 {
        let start = Instant::now();
        let out = fixer.fix(&raw);
        samples.push(start.elapsed().as_micros());
        assert!(matches!(&out, Outcome::Fixed { .. }));
        let values = out.value().unwrap().as_array().unwrap();
        let mut fixes = out.fixes().iter();
        for (row, obj) in values.iter().enumerate() {
            for (i, name) in names.iter().enumerate() {
                if row % 2 == 0 && i == 0 {
                    assert_eq!(obj[name], json!(42));
                    continue;
                }
                assert_eq!(obj[name], json!(i));
                let fix = fixes.next().unwrap();
                assert_eq!(fix.path.as_str(), format!("/{row}/{name}"));
                assert_eq!(fix.kind, FixKind::FillDefault);
                assert_eq!(fix.before, None);
                assert_eq!(fix.after, Some(json!(i)));
            }
        }
        assert!(fixes.next().is_none());
    }
    samples.sort_unstable();
    println!(
        "repeated split defaults median_us={} samples_us={samples:?}",
        (samples[1] + samples[2]) / 2
    );
}

#[test]
fn no_candidates_or_conflicting_defaults_and_opt_out_remain_unmodified() {
    for schema in [
        json!({"type":"array","items":{"required":["x"],"allOf":[{"properties":{"x":{"default":1}}},{"properties":{"x":{"default":2}}}]}}),
        json!({"type":"array","items":{"required":["x"],"allOf":[{"properties":{"x":{"title":"annotation"}}}]}}),
    ] {
        let fixer = Fixer::new(&schema).unwrap();
        let out = fixer.fix("[{},{}]");
        assert!(matches!(&out, Outcome::Invalid { .. }));
        assert_eq!(out.value(), Some(&json!([{}, {}])));
        assert!(out.fixes().is_empty());
    }
    let schema = json!({"type":"array","items":{"required":["x"],"allOf":[{"properties":{"x":{"default":1}}}]}});
    let fixer = Fixer::with_options(
        &schema,
        FixOptions {
            fill_defaults: false,
            ..FixOptions::default()
        },
    )
    .unwrap();
    let out = fixer.fix("[{},{}]");
    assert!(matches!(&out, Outcome::Invalid { .. }));
    assert_eq!(out.value(), Some(&json!([{}, {}])));
    assert!(out.fixes().is_empty());
    // No correction of a valid document.
    let fixer = Fixer::new(&schema).unwrap();
    assert!(matches!(
        fixer.fix("[{\"x\":4}]"),
        Outcome::Valid {
            value: Value::Array(..)
        }
    ));
}
