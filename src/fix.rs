//! Audit records for every change made to the model output.

use std::fmt::{self, Write as _};

use serde_json::Value;

/// An RFC 6901 JSON Pointer into the instance (`""` is the root).
/// Display quotes pointers containing ASCII control bytes below 0x20 as JSON.
/// Use [`Self::as_str`] for the raw pointer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct JsonPointer(String);

impl JsonPointer {
    /// The pointer to the document root.
    pub fn root() -> Self {
        Self::default()
    }

    /// Return a pointer to a child property or array index.
    pub fn child(&self, token: impl fmt::Display) -> Self {
        let mut pointer = String::with_capacity(self.0.len() + 1 + 24);
        pointer.push_str(&self.0);
        pointer.push('/');
        write!(TokenWriter(&mut pointer), "{token}")
            .expect("formatting a JSON Pointer token failed");
        Self(pointer)
    }

    /// Append an already borrowed property name without formatting a temporary string.
    pub(crate) fn child_key(&self, token: &str) -> Self {
        // Each reserved byte expands to two ASCII bytes. Count only this
        // token; the parent's escapes must stay verbatim.
        let extra = token.bytes().filter(|b| matches!(b, b'~' | b'/')).count();
        let mut pointer = String::with_capacity(self.0.len() + 1 + token.len() + extra);
        pointer.push_str(&self.0);
        pointer.push('/');
        if extra == 0 {
            pointer.push_str(token);
            return Self(pointer);
        }
        if token.len() >= 64 && extra < token.len() / 8 {
            // Sparse escapes in long UTF-8 keys can copy entire unchanged
            // spans, avoiding character-by-character decoding and encoding.
            TokenWriter(&mut pointer)
                .write_str(token)
                .expect("writing to a String cannot fail");
            return Self(pointer);
        }
        for ch in token.chars() {
            match ch {
                '~' => pointer.push_str("~0"),
                '/' => pointer.push_str("~1"),
                _ => pointer.push(ch),
            }
        }
        Self(pointer)
    }

    /// Append an array index directly; its decimal digits never need escaping.
    pub(crate) fn child_index(&self, index: usize) -> Self {
        let digits = index.checked_ilog10().unwrap_or(0) as usize + 1;
        let mut pointer = String::with_capacity(self.0.len() + 1 + digits);
        pointer.push_str(&self.0);
        pointer.push('/');
        write!(&mut pointer, "{index}").expect("formatting into a String cannot fail");
        Self(pointer)
    }

    /// The pointer text, e.g. `/items/0/name`.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Escape only the freshly formatted token, never its already encoded parent.
struct TokenWriter<'a>(&'a mut String);

impl fmt::Write for TokenWriter<'_> {
    fn write_str(&mut self, token: &str) -> fmt::Result {
        let mut start = 0;
        for (index, reserved) in token.match_indices(['~', '/']) {
            self.0.push_str(&token[start..index]);
            self.0.push_str(if reserved == "~" { "~0" } else { "~1" });
            start = index + 1;
        }
        self.0.push_str(&token[start..]);
        Ok(())
    }
}

impl From<&str> for JsonPointer {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl fmt::Display for JsonPointer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("(root)")
        } else {
            write_diagnostic_text(f, &self.0)
        }
    }
}

// ASCII syntax bytes are UTF-8 boundaries, so each untouched span can
// be written as-is, including any non-ASCII characters in the pointer.
pub(crate) fn write_diagnostic_text(f: &mut fmt::Formatter<'_>, path: &str) -> fmt::Result {
    if !path.bytes().any(|byte| byte < 0x20) {
        return f.write_str(path);
    }
    f.write_str("\"")?;
    let mut start = 0;
    for (index, byte) in path.bytes().enumerate() {
        let escape = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            8 => "\\b",
            12 => "\\f",
            0..=31 => {
                f.write_str(&path[start..index])?;
                write!(f, "\\u{byte:04x}")?;
                start = index + 1;
                continue;
            }
            _ => continue,
        };
        f.write_str(&path[start..index])?;
        f.write_str(escape)?;
        start = index + 1;
    }
    f.write_str(&path[start..])?;
    f.write_str("\"")
}

/// What kind of correction was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FixKind {
    /// The JSON was cut out of surrounding prose or a Markdown code fence.
    ExtractJson,
    /// The raw text was not valid JSON and was repaired by jsonrepair-rs.
    SyntaxRepair,
    /// A string holding a JSON object/array was parsed where the schema wants one.
    ParseStringifiedJson,
    /// An integer was converted to its decimal string where the schema wants a string.
    NumberToString,
    /// A numeric string was converted to a number or integer.
    StringToNumber,
    /// `"true"` / `"false"` (any ASCII case) was converted to a boolean.
    StringToBoolean,
    /// The string `"null"` was converted to `null`.
    StringToNull,
    /// A string was replaced by the unique enum member that matches it ignoring ASCII case.
    EnumCase,
    /// A single value was wrapped in a one-element array.
    WrapInArray,
    /// A one-element array was replaced by its element where no array is allowed.
    UnwrapSingleton,
    /// A missing required property was filled from its schema `default`.
    FillDefault,
    /// A property forbidden by `additionalProperties: false` was removed.
    DropAdditionalProperty,
}

impl fmt::Display for FixKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::ExtractJson => "extract_json",
            Self::SyntaxRepair => "syntax_repair",
            Self::ParseStringifiedJson => "parse_stringified_json",
            Self::NumberToString => "number_to_string",
            Self::StringToNumber => "string_to_number",
            Self::StringToBoolean => "string_to_boolean",
            Self::StringToNull => "string_to_null",
            Self::EnumCase => "enum_case",
            Self::WrapInArray => "wrap_in_array",
            Self::UnwrapSingleton => "unwrap_singleton",
            Self::FillDefault => "fill_default",
            Self::DropAdditionalProperty => "drop_additional_property",
        };
        f.write_str(name)
    }
}

/// One change made to the value. `before` is `None` for inserted values,
/// `after` is `None` for removed values. For [`FixKind::ExtractJson`] and
/// [`FixKind::SyntaxRepair`] both hold the text before and after as JSON strings.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub path: JsonPointer,
    pub kind: FixKind,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

impl Fix {
    pub(crate) fn replaced(path: &JsonPointer, kind: FixKind, before: Value, after: Value) -> Self {
        Self {
            path: path.clone(),
            kind,
            before: Some(before),
            after: Some(after),
        }
    }
}

impl fmt::Display for Fix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn show(f: &mut fmt::Formatter<'_>, value: &Option<Value>) -> fmt::Result {
            match value {
                Some(value) => write!(f, "{value}"),
                None => f.write_str("<none>"),
            }
        }
        // Write directly to the caller instead of keeping both serialized
        // values in temporary strings for the lifetime of this record.
        write!(f, "{} {}: ", self.path, self.kind)?;
        show(f, &self.before)?;
        f.write_str(" -> ")?;
        show(f, &self.after)
    }
}
