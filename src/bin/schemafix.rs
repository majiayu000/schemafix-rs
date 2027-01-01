//! `schemafix --schema s.json < llm_output.txt`
//!
//! Exit codes: 0 valid as-is, 1 fixed, 2 still invalid, 3 input/schema/usage/output error.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use schemafix::{FixOptions, Fixer, JsonPointer, Outcome, SchemaViolation};
use serde_json::Value;

const USAGE: &str = "usage: schemafix --schema <schema.json> [--drop-additional] [--no-defaults] \
[--max-input-bytes <n>] [--valid-only] [--prefix-integers] [--reject-duplicate-schema-keys] < input

Reads LLM output on stdin and writes any resulting JSON on stdout.
Use --schema=<path> to pass a path that looks like an option.
--max-input-bytes=<n> is also accepted.
Use --prefix-integers to correct plain integer prefixItems in draft 2020-12.
Use --valid-only to omit JSON that still fails schema validation.
Use --reject-duplicate-schema-keys to reject repeated keys in any schema file object.
Fixes and retry hints stay on stderr.

exit codes: 0 valid, 1 fixed, 2 invalid, 3 input/schema/usage/output error";

const EXIT_VALID: u8 = 0;
const EXIT_FIXED: u8 = 1;
const EXIT_INVALID: u8 = 2;
const EXIT_ERROR: u8 = 3;

struct Args {
    schema_path: PathBuf,
    opts: FixOptions,
    valid_only: bool,
    prefix_integers: bool,
    reject_duplicate_schema_keys: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            // The failing stream may itself be stderr. Keep the intended exit code.
            let _ = writeln!(std::io::stderr().lock(), "schemafix: {message}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn write_stdout(line: impl std::fmt::Display) -> Result<(), String> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(|err| format!("cannot write stdout: {err}"))
}

fn run() -> Result<u8, String> {
    let Some(args) = parse_args(std::env::args_os().skip(1))? else {
        write_stdout(USAGE)?;
        return Ok(EXIT_VALID);
    };
    let schema_text = std::fs::read_to_string(&args.schema_path)
        .map_err(|err| format!("cannot read schema {}: {err}", args.schema_path.display()))?;
    // Some editors write a UTF-8 signature at the start of the schema file.
    // Do not remove U+FEFF from any string values or property names.
    let schema_doc = schema_text.strip_prefix('\u{feff}').unwrap_or(&schema_text);
    let schema: Value = serde_json::from_str(schema_doc)
        .map_err(|err| format!("schema {} is not JSON: {err}", args.schema_path.display()))?;
    if args.reject_duplicate_schema_keys
        && let Some(key) = duplicate_key(schema_doc)
    {
        return Err(format!(
            "schema {} has duplicate key {}",
            args.schema_path.display(),
            Value::String(key)
        ));
    }
    // The parsed Value owns its strings; release the source buffer.
    drop(schema_text);
    let limit = args.opts.max_input_bytes;
    let fixer = Fixer::with_options(&schema, args.opts).map_err(|err| {
        format!(
            "cannot compile schema {}: {err}",
            args.schema_path.display()
        )
    })?;
    let fixer = if args.prefix_integers {
        fixer.with_prefix_integers()
    } else {
        fixer
    };
    // The compiled fixer owns its schema; do not retain the input copy.
    drop(schema);
    let outcome = match read_input(std::io::stdin().lock(), limit)
        .map_err(|err| format!("cannot read stdin: {err}"))?
    {
        Some(raw) => fixer.fix(&raw),
        None => Outcome::Invalid {
            value: None,
            fixes: Vec::new(),
            errors: vec![SchemaViolation {
                path: JsonPointer::root(),
                message: format!("input exceeds {} bytes", limit.expect("bounded input")),
            }],
        },
    };
    if (!args.valid_only || !matches!(outcome, Outcome::Invalid { .. }))
        && let Some(value) = outcome.value()
    {
        write_stdout(value)?;
    }
    let hint = outcome.retry_hint_display();
    if !outcome.fixes().is_empty() || hint.is_some() {
        // Audit records stream multiple display fragments per line. Buffer
        // them together with the hint, without materializing either as text.
        let mut err = std::io::BufWriter::new(std::io::stderr().lock());
        for fix in outcome.fixes() {
            writeln!(err, "fixed {fix}").map_err(|err| format!("cannot write stderr: {err}"))?;
        }
        if let Some(hint) = hint {
            writeln!(err, "{hint}").map_err(|err| format!("cannot write stderr: {err}"))?;
        }
        err.flush()
            .map_err(|err| format!("cannot write stderr: {err}"))?;
    }
    Ok(match outcome {
        Outcome::Valid { .. } => EXIT_VALID,
        Outcome::Fixed { .. } => EXIT_FIXED,
        Outcome::Invalid { .. } => EXIT_INVALID,
    })
}

/// Only scan after the entire document has parsed, so syntax errors win.
/// A colon after a string identifies a key. Track only open objects:
/// arrays don't introduce a key scope and values need no decoding.
fn duplicate_key(doc: &str) -> Option<String> {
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
                let key: String = serde_json::from_str(&doc[start..=i]).expect("key in valid JSON");
                let seen = objects.last_mut().expect("key inside an object");
                if seen.contains(&key) {
                    return Some(key);
                }
                seen.insert(key);
            }
            _ => {}
        }
    }
    None
}

/// `None` means the input exceeds its configured byte budget.
fn read_input(mut input: impl Read, limit: Option<usize>) -> std::io::Result<Option<String>> {
    let Some(limit) = limit else {
        let mut raw = String::new();
        input.read_to_string(&mut raw)?;
        return Ok(Some(raw));
    };
    let mut raw = Vec::new();
    // The extra byte distinguishes exact-limit EOF from oversized input.
    (&mut input)
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut raw)?;
    if raw.len() > limit {
        return Ok(None);
    }
    String::from_utf8(raw).map(Some).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "stream did not contain valid UTF-8",
        )
    })
}

fn parse_limit(text: &str) -> Result<usize, String> {
    text.parse()
        .map_err(|_| format!("--max-input-bytes: not a number: {text}"))
}

/// `Ok(None)` means help was requested.
fn parse_args(mut argv: impl Iterator<Item = OsString>) -> Result<Option<Args>, String> {
    let mut schema_path = None;
    let mut opts = FixOptions::default();
    let mut valid_only = false;
    let mut prefix_integers = false;
    let mut reject_duplicate_schema_keys = false;
    while let Some(arg) = argv.next() {
        // The ASCII separator is an encoded-string boundary even when the
        // path itself is not valid UTF-8.
        if let Some(path) = arg.as_encoded_bytes().strip_prefix(b"--schema=") {
            if schema_path.is_some() {
                return Err("--schema may only be specified once".into());
            }
            if path.is_empty() {
                return Err("--schema needs a path".into());
            }
            // SAFETY: path is from this OsStr on this target and was
            // split immediately after an ASCII (UTF-8) substring.
            let path = unsafe { OsStr::from_encoded_bytes_unchecked(path) };
            schema_path = Some(PathBuf::from(path));
            continue;
        }
        match arg.to_str().ok_or("option is not valid UTF-8")? {
            "-h" | "--help" => return Ok(None),
            "--schema" => {
                if schema_path.is_some() {
                    return Err("--schema may only be specified once".into());
                }
                let path = argv.next().ok_or("--schema needs a path")?;
                if path.is_empty()
                    || path.as_encoded_bytes().starts_with(b"--schema=")
                    || path.as_encoded_bytes().starts_with(b"--max-input-bytes=")
                    || matches!(
                        path.to_str(),
                        Some(
                            "-h" | "--help"
                                | "--schema"
                                | "--drop-additional"
                                | "--no-defaults"
                                | "--valid-only"
                                | "--prefix-integers"
                                | "--reject-duplicate-schema-keys"
                                | "--max-input-bytes"
                        )
                    )
                {
                    return Err("--schema needs a path".into());
                }
                schema_path = Some(PathBuf::from(path));
            }
            "--drop-additional" => opts.drop_additional_properties = true,
            "--no-defaults" => opts.fill_defaults = false,
            "--prefix-integers" => prefix_integers = true,
            "--valid-only" => valid_only = true,
            "--reject-duplicate-schema-keys" => reject_duplicate_schema_keys = true,
            "--max-input-bytes" => {
                if opts.max_input_bytes.is_some() {
                    return Err("--max-input-bytes may only be specified once".into());
                }
                let text = argv.next().ok_or("--max-input-bytes needs a number")?;
                let text = text
                    .to_str()
                    .ok_or("--max-input-bytes: not a UTF-8 number")?;
                if text.starts_with("--") || text == "-h" {
                    return Err("--max-input-bytes needs a number".into());
                }
                opts.max_input_bytes = Some(parse_limit(text)?);
            }
            option if option.starts_with("--max-input-bytes=") => {
                if opts.max_input_bytes.is_some() {
                    return Err("--max-input-bytes may only be specified once".into());
                }
                opts.max_input_bytes = Some(parse_limit(&option["--max-input-bytes=".len()..])?);
            }
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    let schema_path = schema_path.ok_or_else(|| format!("--schema is required\n{USAGE}"))?;
    Ok(Some(Args {
        schema_path,
        opts,
        valid_only,
        prefix_integers,
        reject_duplicate_schema_keys,
    }))
}

#[cfg(test)]
mod tests {
    use super::read_input;
    use std::io::Cursor;

    #[test]
    fn bounded_input_reads_at_most_one_byte_beyond_the_limit() {
        let mut reader = Cursor::new(b"123456789");
        assert_eq!(read_input(&mut reader, Some(4)).unwrap(), None);
        assert_eq!(reader.position(), 5);
        let mut reader = Cursor::new(b"1234");
        assert_eq!(
            read_input(&mut reader, Some(4)).unwrap().as_deref(),
            Some("1234")
        );
        assert_eq!(reader.position(), 4);
    }
}
