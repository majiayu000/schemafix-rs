//! Render schema violations as text for the next model turn.

use std::fmt::{self, Write};

use crate::SchemaViolation;

const HEADER: &str = "Your previous output did not match the required JSON schema. \
Fix the problems below and reply with only the corrected JSON value, no prose or code fences.\n\
Problems (JSON Pointer: error):";

pub(crate) fn render(errors: &[SchemaViolation]) -> String {
    // Reserve once for ordinary pointers. Display still decides how to render
    // each path; an escaped pointer can grow the buffer if needed.
    let capacity = errors.iter().fold(HEADER.len(), |size, error| {
        let path = error.path.as_str();
        let path_len = if path.is_empty() {
            "(root)".len()
        } else {
            path.len()
        };
        size + "\n- : ".len() + path_len + error.message.len()
    });
    let mut text = String::with_capacity(capacity);
    write_to(&mut text, errors).expect("writing to a String cannot fail");
    text
}

pub(crate) fn write_to(out: &mut impl Write, errors: &[SchemaViolation]) -> fmt::Result {
    out.write_str(HEADER)?;
    for error in errors {
        write!(out, "\n- {error}")?;
    }
    Ok(())
}
