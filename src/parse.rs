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
    // A complete quoted string can still need syntax repair (single quotes
    // or a raw control character). Its brackets and fence markers belong
    // to the string, not a separate JSON document.
    let extracted = if let Some(span) = quoted_document(raw) {
        (span != raw.trim()).then_some((span, None))
    } else {
        tilde_fence(raw).or_else(|| embedded_json(raw))
    };
    let text = match extracted {
        Some((span, parsed)) => {
            fixes.push(text_fix(FixKind::ExtractJson, raw, span));
            if let Some(value) = parsed.or_else(|| serde_json::from_str(span).ok()) {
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

/// Recognize only an entire quoted token, not quoted prose followed by
/// another document. Let the repair library interpret its escapes.
fn quoted_document(raw: &str) -> Option<&str> {
    let mut text = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
    while let Some(end) = comment_end(text) {
        text = text[end..].trim_start();
    }
    let span = quoted_token(text)?;
    let mut rest = text[span.len()..].trim_start();
    while let Some(end) = comment_end(rest) {
        rest = rest[end..].trim_start();
    }
    rest.is_empty().then_some(span)
}

/// Return one complete quoted token, preserving its original spelling.
fn quoted_token(text: &str) -> Option<&str> {
    let quote = *text.as_bytes().first()?;
    if !matches!(quote, b'\'' | b'"') {
        return None;
    }
    let body = &text[1..];
    let mut escaped = false;
    for (index, byte) in body.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == quote {
            return Some(&text[..index + 2]);
        }
    }
    None
}

/// A tilde fence is line-oriented: inline tildes in prose or JSON strings do
/// not open or close it. Respect an earlier container or backtick fence.
fn tilde_fence(raw: &str) -> Option<(&str, Option<Value>)> {
    if !raw.contains("~~~") {
        return None;
    }
    let mut rest = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    // Tildes in a leading comment can be a sample rather than the result.
    while let Some(end) = comment_end(rest.trim_start()) {
        rest = &rest.trim_start()[end..];
    }
    // A line-oriented fence inside a trailing comment belongs to the
    // comment, not the result. Keep a complete scalar before scanning for
    // fence markers; return the already parsed value instead of reparsing.
    let content = rest.trim();
    if !content.starts_with(['{', '['])
        && content.contains(['/', '#'])
        && let Some((span, value)) = scalar_with_trailing_comments(content)
    {
        return Some((span, Some(value)));
    }
    // Split on either line ending without normalizing the audit text.
    // The extra empty line at a CRLF boundary cannot open or close a fence.
    let endings = ['\r', '\n'];
    while let Some((line, tail)) = rest.split_once(endings) {
        let marker = line.trim_start_matches(' ');
        if line.len() - marker.len() <= 3 && marker.starts_with("~~~") {
            let width = marker.len() - marker.trim_start_matches('~').len();
            let mut end = 0;
            let mut after_close = None;
            for line in tail.split_inclusive(endings) {
                let trimmed = line.trim_start_matches(' ');
                let close = trimmed.trim_end_matches([' ', '\t', '\r', '\n']);
                if line.len() - trimmed.len() <= 3
                    && close.len() >= width
                    && close.bytes().all(|b| b == b'~')
                {
                    after_close = Some(&tail[end + line.len()..]);
                    break;
                }
                end += line.len();
            }
            let body = tail[..end].trim();
            if !body.is_empty() {
                return Some((body, None));
            }
            // A closed, empty example is not a document. Look for the next one.
            rest = after_close?;
            continue;
        }
        // A citation label is not an earlier JSON document. Leave real
        // bracketed values and backtick fences ahead of tildes alone.
        let remaining = after_leading_source_links(line);
        if remaining.contains(['{', '[']) || remaining.contains(FENCE) {
            return None;
        }
        rest = tail;
    }
    None
}

/// The JSON-looking part of `raw` when it is wrapped in prose or a code
/// fence: the body of the first fence, otherwise the first bracketed value
/// (to the end of the text when it never closes, i.e. truncated output).
/// `None` when there is nothing to cut away. If removing leading comments
/// reveals a complete JSON document, return its parsed value with the span.
fn embedded_json(raw: &str) -> Option<(&str, Option<Value>)> {
    let trimmed = raw.trim();
    // Ignore the transport signature before recognizing leading comments.
    let document = raw.strip_prefix('\u{feff}').map_or(trimmed, str::trim);
    // A leading comment can contain sample JSON. Ignore consecutive
    // prefix comments before choosing the first *actual* document.
    let mut content = document;
    while let Some(end) = comment_end(content) {
        content = content[end..].trim_start();
    }
    if content != document
        && let Ok(parsed) = serde_json::from_str(content)
    {
        return Some((content, Some(parsed)));
    }
    if !content.starts_with(['{', '['])
        && content.contains(['/', '#'])
        && let Some((span, value)) = scalar_with_trailing_comments(content)
    {
        return Some((span, Some(value)));
    }
    loop {
        content = skip_source_links(content);
        let bracket = content.find(['{', '[']);
        // A fence only counts if it opens before the first JSON bracket.
        let (span, parsed) = match content.find(FENCE) {
            Some(open) if bracket.is_none_or(|b| open < b) => {
                let (span, parsed, next) = fence_body(&content[open..]);
                if let Some(next) = next {
                    // The earlier backtick fence was empty. A subsequent
                    // tilde fence can now be the first actual document.
                    if let Some(document) = tilde_fence(next) {
                        return Some(document);
                    }
                    content = next;
                    continue;
                }
                (span, parsed)
            }
            _ => (bracket_span(content, bracket?), None),
        };
        let span = span.trim();
        return (!span.is_empty() && span != trimmed).then_some((span, parsed));
    }
}

/// Drop Markdown citations that precede a document: the label of
/// `[1](https://example.invalid)` is itself a valid integer array. Without
/// another candidate after the links, keep the text unchanged.
fn skip_source_links(content: &str) -> &str {
    let rest = after_leading_source_links(content);
    if rest.contains(['{', '[']) || rest.contains(FENCE) {
        rest
    } else {
        content
    }
}

fn after_leading_source_links(content: &str) -> &str {
    let mut rest = content;
    while let Some(bracket) = rest.find(['{', '[']) {
        if rest[..bracket].contains(FENCE) {
            return rest;
        }
        let Some(tail) = after_source_link(&rest[bracket..]) else {
            return rest;
        };
        rest = tail;
    }
    rest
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
    let mut escaped = false;
    for (i, byte) in url.bytes().enumerate() {
        // A backslash escapes ASCII punctuation in Markdown link destinations.
        // An escaped parenthesis is URL data, not a nesting boundary.
        if escaped && byte.is_ascii_punctuation() {
            escaped = false;
            continue;
        }
        escaped = byte == b'\\';
        match byte {
            b'(' => depth += 1,
            b')' if depth == 0 => return (i > 0).then(|| &url[i + 1..]),
            b')' => depth -= 1,
            // A quoted, single-line Markdown title can itself contain
            // brackets or parentheses. Require the complete link before
            // treating its label as a citation rather than a JSON array.
            b' ' | b'\t' if i > 0 && depth == 0 => {
                let rest = url[i..].trim_start_matches([' ', '\t']);
                let title = quoted_token(rest)?;
                if title.contains(['\r', '\n']) {
                    return None;
                }
                return rest[title.len()..]
                    .trim_start_matches([' ', '\t'])
                    .strip_prefix(')');
            }
            _ if byte.is_ascii_whitespace() => return None,
            _ => {}
        }
    }
    None
}

/// A strict scalar followed only by comments is a complete document.
fn scalar_with_trailing_comments(content: &str) -> Option<(&str, Value)> {
    // The stream parser needs a delimiter after an unquoted scalar. End the
    // text at the comment so `true/* note */` parses like `true /* note */`.
    let scalar = if content.starts_with('"') {
        content
    } else {
        &content[..content.find(['/', '#'])?]
    };
    let mut values = serde_json::Deserializer::from_str(scalar).into_iter::<Value>();
    let value = values.next()?.ok()?;
    let (span, rest) = content.split_at(values.byte_offset());
    let mut rest = rest.trim_start();
    // Require at least one comment rather than changing ordinary extraction.
    let mut end = comment_end(rest)?;
    loop {
        rest = rest[end..].trim_start();
        if rest.is_empty() {
            return Some((span, value));
        }
        end = comment_end(rest)?;
    }
}

fn fence_body(fenced: &str) -> (&str, Option<Value>, Option<&str>) {
    let width = fenced.bytes().take_while(|&b| b == b'`').count();
    let (marker, after_open) = fenced.split_at(width);
    // Skip the info string (e.g. `json`) up to the end of the fence line.
    let endings = ['\r', '\n'];
    let lines = after_open.split_once(endings);
    let first = lines.map_or(after_open, |(first, _)| first);
    // Models also put the language label and value on the same line.
    // Only consume the label for a complete inline wrapper. Otherwise
    // retain the original info string and multiline/inline fallback.
    let labeled = first
        .strip_prefix("json")
        .filter(|rest| rest.starts_with([' ', '\t']))
        .map(|rest| rest.trim_start_matches([' ', '\t']));
    if (lines.is_some() || labeled.is_some()) && first.contains(marker) {
        let inline = labeled.unwrap_or(first);
        if let Some((span, value)) = strict_fenced_value(inline, marker, false) {
            return (span, Some(value), None);
        }
        if let Some(span) = repairable_fenced_value(inline, marker) {
            return (span, None, None);
        }
    }
    let body = lines.map_or(after_open, |(_, rest)| rest);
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
            let span = &body[..end];
            let next = span.trim().is_empty().then(|| &body[end + line.len()..]);
            return (span, None, next);
        }
        end += line.len();
    }
    // Preserve extraction for nonstandard inline wrappers.
    let Some(close) = body.find(marker) else {
        return (body, None, None);
    };
    // A marker in a JSON string does not end the wrapper. Parse one value
    // and look for the closing marker only after that value.
    if let Some((span, value)) = strict_fenced_value(body, marker, true) {
        return (span, Some(value), None);
    }
    let span = repairable_fenced_value(body, marker).unwrap_or(&body[..close]);
    (span, None, None)
}

/// A complete quoted string or bracketed container can still need
/// syntax repair. Preserve internal backticks only if a closing fence
/// immediately follows the entire token.
fn repairable_fenced_value<'a>(body: &'a str, marker: &str) -> Option<&'a str> {
    let body = body.trim_start();
    let span = if body.starts_with(['{', '[']) {
        bracket_span(body, 0)
    } else if body.starts_with(['\'', '"']) {
        quoted_token(body)?
    } else {
        return None;
    };
    body[span.len()..]
        .trim_start()
        .starts_with(marker)
        .then_some(span)
}

fn strict_fenced_value<'a>(
    body: &'a str,
    marker: &str,
    allow_unclosed: bool,
) -> Option<(&'a str, Value)> {
    let mut values = serde_json::Deserializer::from_str(body).into_iter::<Value>();
    if let Some(Ok(value)) = values.next() {
        let (span, rest) = body.split_at(values.byte_offset());
        let rest = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        if (allow_unclosed && rest.is_empty()) || rest.starts_with(marker) {
            return Some((span, value));
        }
    }
    // A stream parser requires a delimiter after an unquoted scalar.
    // A closing fence is not a JSON delimiter, but its prefix may
    // still be a complete standalone JSON value.
    let (prefix, _) = body.split_once(marker)?;
    serde_json::from_str(prefix)
        .ok()
        .map(|value| (prefix, value))
}

/// From `start` up to the bracket that closes it, skipping brackets inside
/// quoted strings and comments; the whole rest when it never closes.
fn bracket_span(text: &str, start: usize) -> &str {
    let rest = &text[start..];
    let (mut depth, mut quote, mut escaped) = (0usize, 0, false);
    let mut token = 0;
    let mut skip_to = 0;
    let mut value_comment_end = None;
    let mut single_quote_end = None;
    let mut closed_quoted_token = false;
    let mut key_colon_end = None;
    // Strict JSON parsing limits nesting to 128. Track container kinds
    // inline at those depths, leaving deeper malformed input to repair.
    let mut object_levels = [false; 128];
    let mut expecting_key = false;
    // First non-trivia byte of the current key. Remember it once so
    // repeated comments or malformed slash-containing text do not rescan
    // the growing prefix.
    let mut key_start = None;
    for (index, byte) in rest.bytes().enumerate() {
        if index < skip_to {
            continue;
        }
        if quote != 0 {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                _ if byte == quote => {
                    if quote == b'\'' {
                        single_quote_end = Some(index + 1);
                    }
                    quote = 0;
                    token = byte;
                    closed_quoted_token = true;
                }
                _ => {}
            }
            continue;
        }
        if matches!(byte, b'/' | b'#')
            && let Some(end) = if single_quote_end == Some(index)
                || key_colon_end == Some(index)
                || (skip_to != 0 && skip_to == index)
                || (expecting_key
                    && key_start.is_some_and(|start| comment_before_key_colon(rest, start, index)))
            {
                // A recognized single-quoted token, like a double-quoted
                // one, may be followed immediately by a comment. Do not
                // treat apostrophes in an unquoted word as token boundaries.
                // A recognized comment can also be directly followed by another.
                // A colon after an object key starts a value, unlike
                // the colon in an unquoted URL. Adjacent line comments
                // here must not expose their brackets to extraction.
                comment_end(&rest[index..]).map(|end| index + end)
            } else {
                inline_comment_end(rest, index, value_comment_end)
            }
        {
            // Leading comments can separate a scalar from its delimiter.
            // Remember them only at the start of an array item or member value.
            if !expecting_key && (matches!(token, b'[' | b',') || key_colon_end.is_some()) {
                value_comment_end = Some(end);
            }
            skip_to = end;
            continue;
        }
        // A recognized comment was skipped above. Like whitespace, it
        // cannot start a key. Only inspect a Unicode character at its
        // leading byte so slicing remains valid.
        if expecting_key
            && key_start.is_none()
            && rest.is_char_boundary(index)
            && !rest[index..].chars().next().unwrap().is_whitespace()
        {
            key_start = Some(index);
        }
        match byte {
            b'"' => quote = byte,
            // Syntax repair accepts single-quoted strings. Only recognize
            // them at token boundaries, not apostrophes in unquoted words.
            b'\'' if matches!(token, b'{' | b'[' | b',' | b':') => quote = byte,
            b'{' | b'[' => {
                if let Some(level) = object_levels.get_mut(depth) {
                    *level = byte == b'{';
                }
                depth += 1;
                expecting_key = byte == b'{' && depth <= object_levels.len();
                key_start = None;
            }
            b',' => {
                expecting_key = depth > 0 && object_levels.get(depth - 1).copied().unwrap_or(false);
                key_start = None;
            }
            b'}' | b']' => {
                expecting_key = false;
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &rest[..=index];
                }
            }
            _ => {}
        }
        if !byte.is_ascii_whitespace() {
            key_colon_end =
                (byte == b':' && (closed_quoted_token || expecting_key)).then_some(index + 1);
            if byte == b':' {
                expecting_key = false;
            }
            closed_quoted_token = false;
            token = byte;
        }
    }
    rest
}

/// A slash comment may sit between a plain unquoted key and its colon.
/// Require the complete comment sequence and an explicit colon, so this
/// does not change extraction of slash-containing values or unknown tokens.
fn comment_before_key_colon(text: &str, key_start: usize, index: usize) -> bool {
    let tail = &text[index..];
    if !tail.starts_with("/*") && !tail.starts_with("//") {
        return false;
    }
    let key = &text[key_start..index];
    if key.is_empty()
        // Reject a malformed suffix locally instead of rescanning a long
        // plain prefix on each later slash.
        || !key
            .chars()
            .rev()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return false;
    }
    let mut rest = tail;
    while let Some(end) = comment_end(rest) {
        rest = rest[end..].trim_start();
    }
    rest.starts_with(':')
}

/// Skip standalone comments that the syntax repairer will strip. In
/// particular, the slashes in an unquoted URL are not a comment.
fn inline_comment_end(text: &str, index: usize, value_comment_end: Option<usize>) -> Option<usize> {
    if index > 0 {
        let prev = text.as_bytes()[index - 1];
        // A block comment can start directly after an object member's colon.
        // Do not add the colon to the shared line-comment delimiters: the
        // slashes in an unquoted URL such as https://example.test are data.
        let beside_colon = prev == b':' && text[index..].starts_with("/*");
        if !beside_colon
            && !prev.is_ascii_whitespace()
            && !matches!(prev, b'{' | b'[' | b',' | b'"' | b'}' | b']')
            && !((text[index..].starts_with("/*")
                || text[index..].starts_with("//")
                || text[index..].starts_with('#'))
                && scalar_before(text, index, value_comment_end))
        {
            return None;
        }
    }
    comment_end(&text[index..]).map(|end| index + end)
}

fn comment_end(tail: &str) -> Option<usize> {
    if let Some(body) = tail.strip_prefix("/*") {
        Some(body.find("*/").map_or(tail.len(), |n| n + 4))
    } else if tail.starts_with("//") || tail.starts_with('#') {
        Some(tail.find(['\r', '\n']).unwrap_or(tail.len()))
    } else {
        None
    }
}

/// A complete unquoted JSON scalar can also directly precede a comment.
/// Require an array/object value boundary, not a suffix of an unquoted word
/// or URL, so ordinary slash- or hash-containing data retains its existing treatment.
fn scalar_before(text: &str, index: usize, value_comment_end: Option<usize>) -> bool {
    let prefix = &text[..index];
    let start = prefix
        .rfind(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '+' | '.')))
        .map_or(0, |end| {
            end + prefix[end..].chars().next().unwrap().len_utf8()
        });
    let left = prefix[..start].trim_end();
    let Some(boundary) = left.chars().last() else {
        return false;
    };
    // Only whitespace may separate a recognized leading comment from
    // this token. Trimming can also remove spaces inside a line comment.
    let after_comment = value_comment_end.is_some_and(|end| left.len() <= end && end <= start);
    (matches!(boundary, '[' | ':' | ',') || after_comment)
        && match serde_json::from_str::<Value>(&prefix[start..]) {
            Ok(Value::Null | Value::Bool(_)) => true,
            // The repairer's number scanner accepts adjacent slash comments,
            // but treats a directly adjacent hash as unquoted string data.
            Ok(Value::Number(_)) => text.as_bytes()[index] != b'#',
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    fn embedded_json(raw: &str) -> Option<&str> {
        super::embedded_json(raw).map(|(span, _)| span)
    }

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
