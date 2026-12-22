use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn adjacent_scalar_block_comments_do_not_end_a_container_early() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("[true/* ] */ , false]", json!([true, false])),
        ("[42/* ] */ , 7]", json!([42, 7])),
        ("{\"n\":null/* } */,\"x\":1}", json!({"n":null,"x":1})),
    ] {
        let out = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(out.value(), Some(&expected), "{body}");
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}
