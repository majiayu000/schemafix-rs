use schemafix::{FixKind, Fixer};
use serde_json::{Value, json};

#[test]
fn direct_hash_comments_after_unquoted_scalars_preserve_container() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for (body, expected) in [
        ("[true# ]\n,false]", json!([true, false])),
        ("[false# ]\r\n,true]", json!([false, true])),
        ("{\"n\":null# }\n,\"x\":1}", json!({"n":null,"x":1})),
        ("[null# ]\r\n,false]", json!([null, false])),
    ] {
        let direct: Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
        assert_eq!(direct, expected, "direct repair {body}");
        let out = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(out.value(), Some(&expected), "{body}");
        assert_eq!(out.fixes()[0].kind, FixKind::ExtractJson);
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}

#[test]
fn hash_in_unquoted_words_urls_and_quoted_strings_remains_data() {
    let fixer = Fixer::new(&json!({})).unwrap();
    for body in [
        r#"{"link":https://example.test/42#section,"value":abc42#suffix}"#,
        r#"{"quoted":"true# ]","value":"abc42#suffix"}"#,
        r#"["42#token","null#token"]"#,
        "[42#token,7]",
        "[-3#token,4]",
    ] {
        let direct: Value =
            serde_json::from_str(&jsonrepair_rs::jsonrepair(body).unwrap()).unwrap();
        let out = fixer.fix(&format!("Result: {body} Done."));
        assert_eq!(out.value(), Some(&direct), "{body}");
        assert_eq!(out.fixes()[0].after, Some(json!(body)));
    }
}
