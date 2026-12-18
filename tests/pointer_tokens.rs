use std::fmt;

use schemafix::JsonPointer;
use serde_json::json;

#[test]
fn appending_a_token_does_not_reencode_the_parent() {
    let root = JsonPointer::root();
    let parent = root.child("~1/名");
    assert_eq!(parent.as_str(), "/~01~1名");
    let child = parent.child("").child(17).child("~0/~1");
    assert_eq!(child.as_str(), "/~01~1名//17/~00~1~01");
    assert_eq!(parent.as_str(), "/~01~1名");
    assert_eq!(root.as_str(), "");
}

#[test]
fn formatted_tokens_round_trip_through_json_pointer_lookup() {
    struct Token;
    impl fmt::Display for Token {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a~")?;
            f.write_str("/b\n中")
        }
    }
    let data = json!({"a~/b\n中":[{"~//~": 7}]});
    let path = JsonPointer::root().child(Token).child(0).child("~//~");
    assert_eq!(path.as_str(), "/a~0~1b\n中/0/~0~1~1~0");
    assert_eq!(data.pointer(path.as_str()), Some(&json!(7)));
}
