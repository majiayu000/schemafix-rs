use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn adjacent_block_comments_after_single_quoted_tokens_keep_container_whole() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("['label'/* ] */, 'next']", json!(["label", "next"])),
        ("['label'// ]\n, 'next']", json!(["label", "next"])),
        ("['汉 \\'quote'/* ] */, 2]", json!(["汉 'quote", 2])),
        (r#"["label"/* ] */, "next"]"#, json!(["label", "next"])),
        (
            "{'name':'label'/* } */, 'count':2}",
            json!({"name":"label","count":2}),
        ),
        (
            "{'name'/* } */:'label','count':2}",
            json!({"name":"label","count":2}),
        ),
    ] {
        let out = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(out.value(), Some(&expected), "{body}");
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}
