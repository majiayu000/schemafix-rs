//! Conservative fallback for line-separated answers. Consume the entire
//! suffix as records; never search inside an arbitrary string or container.
use crate::{Fix, FixKind, JsonPointer, Outcome, duplicate::duplicate_key};
use serde_json::{Deserializer, Value};

/// Match the ordinary extraction against a plain example or option list.
/// Require a complete strict container so a broken first record cannot
/// expose a nested object as an independent answer.
fn after_example<'a>(raw: &'a str, first: &str) -> Option<&'a str> {
    if !first.starts_with(['{', '[']) {
        return None;
    }
    let (prefix, tail) = raw.split_once(first)?;
    let (prefix, tail) = if let Some(prefix) = prefix.strip_suffix('`') {
        (prefix, tail.strip_prefix('`')?)
    } else {
        (prefix, tail)
    };
    if !prefix
        .chars()
        .all(|c| c.is_alphanumeric() || c.is_whitespace() || ":.,：，".contains(c))
    {
        return None;
    }
    let (end, rest) = tail.split_once(['\r', '\n'])?;
    if !matches!(end.trim(), "" | "." | "。") {
        return None;
    }
    duplicate_key(first).is_none().then(|| rest.trim_start())
}

fn line(text: &str) -> (&str, &str) {
    text.split_once(['\r', '\n'])
        .map_or((text, ""), |(head, tail)| (head, tail.trim_start()))
}

pub(crate) fn select(
    raw: &str,
    parse_fixes: &[Fix],
    validator: &jsonschema::Validator,
) -> Option<Outcome> {
    // Parsing a non-strict extraction always records SyntaxRepair too.
    // An extraction alone proves the example already parsed strictly;
    // later schema corrections do not affect that fact.
    let [extraction] = parse_fixes else {
        return None;
    };
    if extraction.kind != FixKind::ExtractJson {
        return None;
    }
    let mut rest = after_example(raw, extraction.after.as_ref()?.as_str()?)?;
    let mut selected = None;
    while !rest.is_empty() {
        let (label, tail) = line(rest);
        if label.trim_end().eq_ignore_ascii_case("Final answer:") {
            rest = tail;
        }
        let (opening, tail) = line(rest);
        let fenced = matches!(opening.trim_end(), "```" | "```json");
        if fenced {
            rest = tail;
        }
        if !rest.starts_with('{') {
            return None;
        }
        let mut stream = Deserializer::from_str(rest).into_iter::<Value>();
        let value = stream.next()?.ok()?;
        let (span, remaining) = rest.split_at(stream.byte_offset());
        let (end, tail) = line(remaining);
        if !end.trim().is_empty() || duplicate_key(span).is_some() {
            return None;
        }
        rest = tail;
        if fenced {
            let (closing, tail) = line(rest);
            if closing.trim_end() != "```" {
                return None;
            }
            rest = tail;
        }
        if validator.is_valid(&value) {
            if selected.is_some() {
                return None;
            }
            selected = Some((value, span));
        }
    }
    let (value, span) = selected?;
    Some(Outcome::Fixed {
        value,
        fixes: vec![Fix::replaced(
            &JsonPointer::root(),
            FixKind::ExtractJson,
            Value::String(raw.to_owned()),
            Value::String(span.to_owned()),
        )],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FixOptions, Fixer};
    use serde_json::json;

    #[test]
    fn only_the_chosen_record_contributes_to_the_audit() {
        let schema =
            json!({"type":"object","required":["n","s"],"properties":{"n":{"type":"integer"}}});
        let answer = "{\n  \"s\":\"}\\\"[\", \"n\":7\n}";
        let raw = format!("{{\"n\":\"1\"}}\n{{}}\n{answer}\n{{\"n\":2}}");
        let original = Fixer::new(&schema).unwrap().fix(&raw);
        assert!(matches!(original, Outcome::Invalid { .. }));
        assert_eq!(original.fixes().len(), 2);
        let result = Fixer::new(&schema).unwrap().with_unique_object().fix(&raw);
        assert_eq!(result.value(), Some(&json!({"n":7,"s":"}\"["})));
        assert_eq!(result.fixes().len(), 1);
        let fix = &result.fixes()[0];
        assert_eq!(fix.kind, FixKind::ExtractJson);
        assert_eq!(fix.before, Some(json!(raw)));
        assert_eq!(fix.after, Some(json!(answer)));
        assert_eq!(result.retry_hint(), None);

        let bounded = Fixer::with_options(
            &schema,
            FixOptions {
                max_input_bytes: Some(raw.len() - 1),
                ..Default::default()
            },
        )
        .unwrap();
        let rejected = bounded.fix(&raw);
        assert_eq!(bounded.with_unique_object().fix(&raw), rejected);
    }

    #[test]
    fn unsupported_boundaries_preserve_the_entire_original_outcome() {
        let schema = json!({"type":"object","required":["n"]});
        let plain = Fixer::new(&schema).unwrap();
        let opted = Fixer::new(&schema).unwrap().with_unique_object();
        for raw in [
            "{}\n```json\n{\"n\":1}",
            "{}\n```text\n{\"n\":1}\n```",
            "{}\n{\"n\":1}\n[",
            "{}\n{\"n\":1} extra",
            "{}\n{\"n\":1} {\"n\":2}",
            "{}\n{\"child\":{\"n\":1}}",
            "{}\n{\"n\":{\"k\":0,\"k\":1}}",
            "{\"foo\":1,\"foo\":2}\n{\"n\":1}",
            "{}\n\"{\\\"n\\\":1}\"",
            "{}\n'\n{\"n\":1}\n'",
            "{}\n/*\n{\"n\":1}\n*/",
            "{}\nExample:\n{\"n\":1}",
            "\"{}\n{\"n\":1}",
        ] {
            assert_eq!(plain.fix(raw), opted.fix(raw), "{raw}");
        }
    }
}
