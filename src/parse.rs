//! Raw model text → JSON value: prose/fence extraction, then syntax repair.

use serde_json::Value;

use crate::fix::{Fix, FixKind, JsonPointer};

const FENCE: &str = "```";

/// Parse `raw`, recording an [`FixKind::ExtractJson`] and/or
/// [`FixKind::SyntaxRepair`] fix when the text needed either.
pub(crate) fn parse(raw: &str, fixes: &mut Vec<Fix>) -> Result<Value, String> {
    if let Ok(value) = serde_json::from_str(raw) {
        return Ok(value);
    }
    // A leading UTF-8 signature may wrap an otherwise valid JSON scalar.
    // Parse the whole document before treating brackets in its text as prose.
    if let Some(document) = raw.strip_prefix('\u{feff}')
        && let Ok(value) = serde_json::from_str(document)
    {
        fixes.push(text_fix(FixKind::ExtractJson, raw, document));
        return Ok(value);
    }
    let text = match tilde_fence(raw).or_else(|| embedded_json(raw)) {
        Some(span) => {
            fixes.push(text_fix(FixKind::ExtractJson, raw, span));
            if let Ok(value) = serde_json::from_str(span) {
                return Ok(value);
            }
            span
        }
        // The initial strict parse already rejected the unchanged input.
        None => raw,
    };
    let mut repaired = jsonrepair_rs::jsonrepair(text)
        .map_err(|err| format!("output is not valid JSON and could not be repaired: {err}"))?;
    let value = serde_json::from_str(&repaired)
        .map_err(|err| format!("repaired output is not valid JSON: {err}"))?;
    // Reuse the repair buffer unless stripped comments left it mostly empty.
    if repaired.capacity() > repaired.len().saturating_mul(2) {
        repaired.shrink_to_fit();
    }
    fixes.push(text_fix(FixKind::SyntaxRepair, text, repaired));
    Ok(value)
}

fn text_fix(kind: FixKind, before: &str, after: impl Into<String>) -> Fix {
    Fix::replaced(
        &JsonPointer::root(),
        kind,
        Value::String(before.to_owned()),
        Value::String(after.into()),
    )
}

/// A tilde fence is line-oriented: inline tildes in prose or JSON strings do
/// not open or close it. Respect an earlier container or backtick fence.
fn tilde_fence(raw: &str) -> Option<&str> {
    if !raw.contains("~~~") {
        return None;
    }
    let mut rest = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    // Tildes in a leading comment can be a sample rather than the result.
    while let Some(end) = comment_end(rest.trim_start(), 0) {
        rest = &rest.trim_start()[end..];
    }
    // Split on either line ending without normalizing the audit text.
    // The extra empty line at a CRLF boundary cannot open or close a fence.
    let endings = ['\r', '\n'];
    while let Some((line, tail)) = rest.split_once(endings) {
        let marker = line.trim_start_matches(' ');
        if line.len() - marker.len() <= 3 && marker.starts_with("~~~") {
            let width = marker.len() - marker.trim_start_matches('~').len();
            let mut end = 0;
            for line in tail.split_inclusive(endings) {
                let trimmed = line.trim_start_matches(' ');
                let close = trimmed.trim_end_matches([' ', '\t', '\r', '\n']);
                if line.len() - trimmed.len() <= 3
                    && close.len() >= width
                    && close.bytes().all(|b| b == b'~')
                {
                    break;
                }
                end += line.len();
            }
            let body = tail[..end].trim();
            return (!body.is_empty()).then_some(body);
        }
        if line.contains(['{', '[']) || line.contains(FENCE) {
            return None;
        }
        rest = tail;
    }
    None
}

/// The JSON-looking part of `raw` when it is wrapped in prose or a code
/// fence: the body of the first fence, otherwise the first bracketed value
/// (to the end of the text when it never closes, i.e. truncated output).
/// `None` when there is nothing to cut away.
fn embedded_json(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    // A leading comment can contain sample JSON. Ignore consecutive
    // prefix comments before choosing the first *actual* document.
    let mut content = trimmed;
    while let Some(end) = comment_end(content, 0) {
        content = content[end..].trim_start();
    }
    if content != trimmed && serde_json::from_str::<Value>(content).is_ok() {
        return Some(content);
    }
    let bracket = content.find(['{', '[']);
    // A fence only counts when it opens before any JSON bracket, so a fence
    // inside a string value is not mistaken for a wrapper.
    let span = match content.find(FENCE) {
        Some(open) if bracket.is_none_or(|b| open < b) => fence_body(&content[open..]),
        _ => prose_span(&content[bracket?..]),
    };
    let span = span.trim();
    (!span.is_empty() && span != trimmed).then_some(span)
}

fn fence_body(fenced: &str) -> &str {
    let width = fenced.bytes().take_while(|&b| b == b'`').count();
    let (marker, after_open) = fenced.split_at(width);
    // Skip the info string (e.g. `json`) up to the end of the fence line.
    let endings = ['\r', '\n'];
    let body = after_open
        .find(endings)
        .map_or(after_open, |eol| &after_open[eol + 1..]);
    // Prefer a Markdown closing fence on its own line. An inline run of
    // backticks may belong to a JSON string rather than close the wrapper.
    let mut end = 0;
    for line in body.split_inclusive(endings) {
        let marker = line.trim_start_matches(' ');
        let close = marker.trim_end_matches([' ', '\t', '\r', '\n']);
        if line.len() - marker.len() <= 3
            && close.len() >= width
            && close.bytes().all(|b| b == b'`')
        {
            return &body[..end];
        }
        end += line.len();
    }
    // Preserve extraction for nonstandard inline wrappers.
    body.find(marker).map_or(body, |close| &body[..close])
}

/// Ignore simple Markdown citations before a document. A marker such as
/// [1](https://example.invalid) can itself look like a valid integer array.
fn prose_span(first: &str) -> &str {
    let mut candidate = first;
    while let Some(tail) = after_source_link(candidate) {
        let next = tail.find(['{', '[']).unwrap_or(tail.len());
        if let Some(open) = tail[..next].find(FENCE) {
            return fence_body(&tail[open..]);
        }
        if next == tail.len() {
            // No other document candidate: preserve the previous fallback.
            return bracket_span(first);
        }
        candidate = &tail[next..];
    }
    bracket_span(candidate)
}

/// Only a plain label followed immediately by a complete HTTP(S) destination.
/// Keep arrays of strings, objects or multiple values out of this heuristic.
fn after_source_link(text: &str) -> Option<&str> {
    let (label, dest) = text.strip_prefix('[')?.split_once("](")?;
    if label.is_empty() || label.contains(['[', ']', '{', '}', '"', ',', '\r', '\n']) {
        return None;
    }
    let url = dest
        .strip_prefix("https://")
        .or_else(|| dest.strip_prefix("http://"))?;
    let mut depth = 0usize;
    for (i, byte) in url.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' if depth == 0 => return (i > 0).then(|| &url[i + 1..]),
            b')' => depth -= 1,
            _ if byte.is_ascii_whitespace() => return None,
            _ => {}
        }
    }
    None
}

/// Up to the matching bracket, skipping strings and comments. Keep the
/// entire remainder if the value is truncated.
fn bracket_span(rest: &str) -> &str {
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    let mut skip_to = 0;
    for (index, byte) in rest.bytes().enumerate() {
        if index < skip_to {
            continue;
        }
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        if matches!(byte, b'/' | b'#')
            && let Some(end) = comment_end(rest, index)
        {
            skip_to = end;
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &rest[..=index];
                }
            }
            _ => {}
        }
    }
    rest
}

/// Skip standalone comments that the syntax repairer will strip. In
/// particular, the slashes in an unquoted URL are not a comment.
fn comment_end(text: &str, index: usize) -> Option<usize> {
    if index > 0 {
        let prev = text.as_bytes()[index - 1];
        if !prev.is_ascii_whitespace() && !matches!(prev, b'{' | b'[' | b',' | b'"' | b'}' | b']') {
            return None;
        }
    }
    let tail = &text[index..];
    if let Some(body) = tail.strip_prefix("/*") {
        Some(body.find("*/").map_or(text.len(), |n| index + n + 4))
    } else if tail.starts_with("//") || tail.starts_with('#') {
        Some(tail.find('\n').map_or(text.len(), |n| index + n))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::embedded_json;

    #[test]
    fn extracts_fence_body_after_prose() {
        let raw = "Here you go:\n```json\n{\"a\": 1}\n```\nThanks!";
        assert_eq!(embedded_json(raw), Some("{\"a\": 1}"));
    }

    #[test]
    fn extracts_bracket_span_from_prose() {
        let raw = "Sure! The arguments are: {\"a\": [1]} Hope this helps.";
        assert_eq!(embedded_json(raw), Some("{\"a\": [1]}"));
    }

    #[test]
    fn keeps_truncated_tail() {
        assert_eq!(embedded_json("Result: {\"a\": 1"), Some("{\"a\": 1"));
    }

    #[test]
    fn keeps_truncated_nested_value_whole() {
        assert_eq!(embedded_json(r#"{"a": {"b": 1}, "c": [{"d": 2"#), None);
    }

    #[test]
    fn cuts_trailing_prose_and_ignores_brackets_in_strings() {
        let raw = r#"{"a": "}]"} -- done"#;
        assert_eq!(embedded_json(raw), Some(r#"{"a": "}]"}"#));
    }

    #[test]
    fn nothing_to_cut_from_bare_json() {
        assert_eq!(embedded_json("  {\"a\": 1,}  "), None);
        assert_eq!(embedded_json("just words"), None);
    }
}
