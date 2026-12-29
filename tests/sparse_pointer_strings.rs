use schemafix::{FixKind, Fixer};
use serde_json::json;

#[test]
fn property_corrections_preserve_long_unicode_and_reserved_pointer_tokens() {
    for key in [
        String::new(),
        "plain".into(),
        "é東京".repeat(500),
        format!(
            "{}~{}/{}",
            "東京".repeat(500),
            "é".repeat(200),
            "word".repeat(100)
        ),
        "~/東京/".repeat(300),
        "a\n/b~\t猫".into(),
    ] {
        let schema = json!({"items":{"properties":{(&key):{"type":"integer"}}}});
        let input = json!([{(&key):"7"},{(&key):8}]).to_string();
        let outcome = Fixer::new(&schema).unwrap().fix(&input);
        assert_eq!(outcome.value(), Some(&json!([{(&key):7},{(&key):8}])));
        assert_eq!(outcome.fixes().len(), 1);
        let fix = &outcome.fixes()[0];
        assert_eq!(fix.kind, FixKind::StringToNumber);
        assert_eq!(
            fix.path.as_str(),
            format!("/0/{}", key.replace('~', "~0").replace('/', "~1"))
        );
        assert_eq!(fix.before.as_ref(), Some(&json!("7")));
        assert_eq!(fix.after.as_ref(), Some(&json!(7)));
    }
}
