use std::fmt::{self, Write};

use schemafix::{Fix, FixKind, Fixer, JsonPointer, Outcome};
use serde_json::json;

#[test]
fn distinguishes_absent_values_from_null_and_keeps_compact_json() {
    let mut fix = Fix {
        path: JsonPointer::root().child("a~/b"),
        kind: FixKind::FillDefault,
        before: None,
        after: Some(json!(null)),
    };
    assert_eq!(fix.to_string(), "/a~0~1b fill_default: <none> -> null");
    fix.kind = FixKind::DropAdditionalProperty;
    fix.before = Some(json!({"a":["雪\n",true]}));
    fix.after = None;
    let expected = r#"/a~0~1b drop_additional_property: {"a":["雪\n",true]} -> <none>"#;
    assert_eq!(fix.to_string(), expected);
    assert_eq!(format!("{fix:#}"), expected);
}

#[test]
fn formats_large_collections_without_a_whole_array_write() {
    // A sequence of small numbers can be serialized incrementally.
    // This does not impose a chunk limit on individual JSON strings.
    #[derive(Default)]
    struct Sink {
        longest: usize,
        output: String,
    }
    impl Write for Sink {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.longest = self.longest.max(s.len());
            self.output.push_str(s);
            Ok(())
        }
    }

    let schema = json!({"type":"array"});
    let values = json!((0..4096).collect::<Vec<_>>());
    let raw = json!({"values":values});
    let Outcome::Fixed { fixes, .. } = Fixer::new(&schema).unwrap().fix(&raw.to_string()) else {
        panic!("expected the object to be wrapped");
    };
    let mut sink = Sink::default();
    write!(sink, "{}", fixes[0]).unwrap();
    assert_eq!(
        sink.output,
        format!("(root) wrap_in_array: {raw} -> [{raw}]")
    );
    assert!(sink.longest < values.to_string().len(), "{}", sink.longest);
}
