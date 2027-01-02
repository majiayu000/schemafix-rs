use std::{borrow::Cow, collections::HashSet};

// A singleton object needs no hash table. Defer it until the second
// distinct key, then keep the ordinary lookup behavior for wider objects.
enum Keys<'a> {
    Empty,
    One(Cow<'a, str>),
    Many(HashSet<Cow<'a, str>>),
}

impl<'a> Keys<'a> {
    fn duplicate(&mut self, key: Cow<'a, str>) -> Option<String> {
        match self {
            Self::Empty => *self = Self::One(key),
            Self::One(first) if first == &key => return Some(key.into_owned()),
            Self::One(_) => {
                let Self::One(first) = std::mem::replace(self, Self::Empty) else {
                    unreachable!("promote one key");
                };
                *self = Self::Many(HashSet::from([first, key]));
            }
            Self::Many(seen) => {
                if seen.contains(&key) {
                    return Some(key.into_owned());
                }
                seen.insert(key);
            }
        }
        None
    }
}

/// Only scan after the entire document has parsed, so syntax errors win.
/// A colon after a string identifies a key. Track only open objects:
/// arrays don't introduce a key scope and values need no decoding.
pub(crate) fn duplicate_key(doc: &str) -> Option<String> {
    let mut objects = Vec::new();
    let mut string_start = None;
    let mut bytes = doc.bytes().enumerate();
    while let Some((i, byte)) = bytes.next() {
        match (string_start, byte) {
            (None, b'{') => objects.push(Keys::Empty),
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
                if let Some(key) = seen.duplicate(key) {
                    return Some(key);
                }
            }
            _ => {}
        }
    }
    None
}
