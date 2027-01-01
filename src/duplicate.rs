use std::{borrow::Cow, collections::HashSet};

/// Only scan after the entire document has parsed, so syntax errors win.
/// A colon after a string identifies a key. Track only open objects:
/// arrays don't introduce a key scope and values need no decoding.
pub(crate) fn duplicate_key(doc: &str) -> Option<String> {
    let mut objects = Vec::new();
    let mut string_start = None;
    let mut bytes = doc.bytes().enumerate();
    while let Some((i, byte)) = bytes.next() {
        match (string_start, byte) {
            (None, b'{') => objects.push(HashSet::new()),
            (None, b'}') => {
                objects.pop();
            }
            (None, b'"') => string_start = Some(i),
            (Some(_), b'\\') => {
                // Skip the escaped byte, including quotes and backslashes.
                bytes.next();
            }
            (Some(start), b'"') => {
                string_start = None;
                if !doc[i + 1..].trim_start().starts_with(':') {
                    continue;
                }
                // Plain UTF-8 already equals the decoded key. Only escapes
                // need storage to compare e.g. "n" and "\u006e" as equal.
                let raw = &doc[start + 1..i];
                let key: Cow<'_, str> = if raw.contains('\\') {
                    Cow::Owned(serde_json::from_str(&doc[start..=i]).expect("key in valid JSON"))
                } else {
                    Cow::Borrowed(raw)
                };
                let seen = objects.last_mut().expect("key inside an object");
                if seen.contains(&key) {
                    return Some(key.into_owned());
                }
                seen.insert(key);
            }
            _ => {}
        }
    }
    None
}
