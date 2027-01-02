//! String → null / boolean / number conversions driven by `type`.

use std::{fmt, io::Write as _, sync::OnceLock};

use serde_json::{Number, Value};

use super::Corrector;
use crate::fix::{Fix, FixKind, JsonPointer};

pub(super) fn correct(
    c: &mut Corrector<'_>,
    value: &mut Value,
    types: &[&str],
    path: &JsonPointer,
) {
    if let Some(text) = integer_text(value, types) {
        let after = Value::String(text);
        let before = std::mem::replace(value, after.clone());
        c.record(Fix::replaced(path, FixKind::NumberToString, before, after));
        return;
    }
    let Some(text) = value.as_str() else {
        return;
    };
    // A string that the schema accepts as a string is never reinterpreted.
    if types.is_empty() || types.contains(&"string") {
        return;
    }
    let Some((kind, converted)) = convert(text, types) else {
        return;
    };
    let before = std::mem::replace(value, converted.clone());
    c.record(Fix::replaced(path, kind, before, converted));
}

/// Borrow the declared scalar types without building a heap-allocated list.
/// Container types and unknown names require the normal correction walk.
pub(super) fn leaf_types<'a, 'b>(
    declared: &'a Value,
    buffer: &'b mut [&'a str; 5],
) -> Option<&'b [&'a str]> {
    let names = match declared {
        Value::Array(names) => names.as_slice(),
        _ => std::slice::from_ref(declared),
    };
    let types = buffer.get_mut(..names.len())?;
    for (slot, name) in types.iter_mut().zip(names) {
        let name @ ("string" | "null" | "boolean" | "integer" | "number") = name.as_str()? else {
            return None;
        };
        *slot = name;
    }
    Some(types)
}

/// A string or integer child of a single scalar-type leaf has at most one correction.
/// Defer its path allocation until conversion succeeds and move that path
/// directly into the audit. Containers, unions and other types use traversal.
pub(super) fn correct_scalar_child(
    c: &mut Corrector<'_>,
    value: &mut Value,
    declared: Option<&Value>,
    path: impl FnOnce() -> JsonPointer,
) -> bool {
    if let Some(declared @ Value::Array(_)) = declared {
        if value.is_array() {
            return false;
        }
        let mut buffer = [""; 5];
        let Some(types) = leaf_types(declared, &mut buffer) else {
            return false;
        };
        let correction = if let Some(text) = integer_text(value, types) {
            Some((FixKind::NumberToString, Value::String(text)))
        } else if types.contains(&"string") || types.is_empty() {
            None
        } else {
            value.as_str().and_then(|text| convert(text, types))
        };
        if let Some((kind, converted)) = correction {
            let before = std::mem::replace(value, converted.clone());
            c.record(Fix {
                path: path(),
                kind,
                before: Some(before),
                after: Some(converted),
            });
        }
        return true;
    }
    if declared.and_then(Value::as_str) == Some("string")
        && let Some(text) = integer_text(value, &["string"])
    {
        let after = Value::String(text);
        let before = std::mem::replace(value, after.clone());
        c.record(Fix {
            path: path(),
            kind: FixKind::NumberToString,
            before: Some(before),
            after: Some(after),
        });
        return true;
    }
    // A non-string, non-array value needs no further scalar leaf correction:
    // integer-to-string conversion was handled above, and only arrays can
    // still be unwrapped into another value that might convert.
    if !value.is_string()
        && !value.is_array()
        && matches!(
            declared.and_then(Value::as_str),
            Some("string" | "null" | "boolean" | "integer" | "number")
        )
    {
        return true;
    }
    let (Some(text), Some(name @ ("null" | "boolean" | "integer" | "number"))) =
        (value.as_str(), declared.and_then(Value::as_str))
    else {
        return false;
    };
    if let Some((kind, converted)) = convert(text, &[name]) {
        let before = std::mem::replace(value, converted.clone());
        c.record(Fix {
            path: path(),
            kind,
            before: Some(before),
            after: Some(converted),
        });
    }
    true
}

/// An integer's decimal text when the schema accepts strings but no numbers.
/// Floats are left alone: their original spelling (`1.50`) is already lost.
fn integer_text(value: &Value, types: &[&str]) -> Option<String> {
    let wants_only_string =
        types.contains(&"string") && !types.contains(&"number") && !types.contains(&"integer");
    let integral = value.is_i64() || value.is_u64();
    (wants_only_string && integral).then(|| value.to_string())
}

pub(super) fn convert(text: &str, types: &[&str]) -> Option<(FixKind, Value)> {
    if types.contains(&"null") && text == "null" {
        return Some((FixKind::StringToNull, Value::Null));
    }
    if types.contains(&"boolean") {
        if text.eq_ignore_ascii_case("true") {
            return Some((FixKind::StringToBoolean, Value::Bool(true)));
        }
        if text.eq_ignore_ascii_case("false") {
            return Some((FixKind::StringToBoolean, Value::Bool(false)));
        }
    }
    let wants_number = types.contains(&"number");
    if !wants_number && !types.contains(&"integer") {
        return None;
    }
    // In arbitrary-precision builds serde_json scans an integer into a
    // temporary String before rendering its Number. Canonical in-range
    // integers can use the public constructor directly.
    if arbitrary_precision()
        && let Some(number) = canonical_integer(text)
    {
        return Some((FixKind::StringToNumber, Value::Number(number)));
    }
    let number = text.parse::<Number>().ok()?;
    let integral = number.is_i64() || number.is_u64();
    if integral || (wants_number && numeric_string_round_trips(text, &number)) {
        return Some((FixKind::StringToNumber, Value::Number(number)));
    }
    if let Some(whole) = exact_whole_number(text, &number) {
        return Some((FixKind::StringToNumber, Value::from(whole)));
    }
    None
}

/// The constructor must emit the input spelling unchanged. In particular,
/// leave negative zero, leading zeros, plus signs, fractions, exponents and
/// out-of-range values to serde_json's existing parser and precision checks.
fn canonical_integer(text: &str) -> Option<Number> {
    match text.as_bytes() {
        b"0" => Some(Number::from(0_u64)),
        [b'1'..=b'9', rest @ ..] if rest.len() < 20 && rest.iter().all(u8::is_ascii_digit) => {
            text.parse::<u64>().ok().map(Number::from)
        }
        [b'-', b'1'..=b'9', rest @ ..]
            if rest.len() < 19 && rest.iter().all(u8::is_ascii_digit) =>
        {
            text.parse::<i64>().ok().map(Number::from)
        }
        _ => None,
    }
}

/// `"3.0"` / `"3e2"` as an integer, only when the decimal is exactly a whole
/// number that f64 represents without rounding (|n| <= 2^53).
fn exact_whole_number(text: &str, number: &Number) -> Option<i64> {
    const MAX_EXACT: f64 = 9_007_199_254_740_992.0; // 2^53
    let float = number.as_f64()?;
    let whole = float.fract() == 0.0 && float.abs() <= MAX_EXACT;
    if !whole {
        return None;
    }
    let integer = float as i64;
    // Compare against the integer we would emit, not the parsed Number,
    // which can retain the entire fractional spelling in downstream builds.
    let (negative, digits, exponent) = normalized_decimal(text)?;
    // The digits have no trailing zeros, so a negative exponent is fractional.
    // Compare the exact magnitude without allocating a decimal rendering of
    // the integer or losing precision through a second float conversion.
    let scale = 10_u64.checked_pow(u32::try_from(exponent).ok()?)?;
    let magnitude = decimal_digits(digits)
        .try_fold(0_u64, |value, digit| {
            value.checked_mul(10)?.checked_add(u64::from(digit - b'0'))
        })?
        .checked_mul(scale)?;
    (negative == (integer < 0) && magnitude == integer.unsigned_abs()).then_some(integer)
}

fn arbitrary_precision() -> bool {
    // Only arbitrary_precision can store u128::MAX. In that mode, compare the
    // retained decimal directly, since as_f64() may round an exact Number.
    // The dependency's unified feature set cannot change while this
    // process runs. Probe once: constructing the sentinel Number allocates
    // its decimal string in arbitrary_precision builds.
    static ARBITRARY_PRECISION: OnceLock<bool> = OnceLock::new();
    *ARBITRARY_PRECISION.get_or_init(|| Number::from_u128(u128::MAX).is_some())
}

/// Whether converting `text` to `number` loses no precision.
fn numeric_string_round_trips(text: &str, number: &Number) -> bool {
    if arbitrary_precision() {
        // Parsing can lowercase E and insert an exponent's optional + sign.
        return equivalent_decimal_spelling(text, number);
    }
    // Above 2^53 a shortest-roundtrip JSON decimal may denote a different
    // integer from the exact binary value. Check the decimal we will emit
    // as well as the full integer rendering below.
    if number
        .as_f64()
        .is_some_and(|value| value.abs() > 9_007_199_254_740_992.0)
    {
        let mut buf = [0_u8; 32];
        let capacity = buf.len();
        let mut rest = buf.as_mut_slice();
        if write!(&mut rest, "{number}").is_err() {
            return false;
        }
        let used = capacity - rest.len();
        let emitted = std::str::from_utf8(&buf[..used]).expect("number display is ASCII");
        if !same_decimal(text, emitted) {
            return false;
        }
    }
    // The shortest float representation can hide rounding of large integers.
    // Render integral floats in full; ordinary fractions use JSON's decimal form.
    // Finite f64 integral values have at most 309 decimal digits and a
    // sign, while JSON's shortest fractional spelling is much shorter.
    // Format into fixed stack scratch rather than allocating a String
    // for each numeric string correction. Keep the old formatting fallback
    // if the rendered representation ever exceeds this bound.
    let mut scratch = [0_u8; 320];
    let capacity = scratch.len();
    let mut remaining = scratch.as_mut_slice();
    let result = match number.as_f64() {
        Some(value) if value.fract() == 0.0 => write!(&mut remaining, "{value:.0}"),
        _ => write!(&mut remaining, "{number}"),
    };
    let len = capacity - remaining.len();
    let fallback;
    let rendered = if result.is_ok() {
        std::str::from_utf8(&scratch[..len]).expect("number display is ASCII")
    } else {
        fallback = match number.as_f64() {
            Some(value) if value.fract() == 0.0 => format!("{value:.0}"),
            _ => number.to_string(),
        };
        &fallback
    };
    same_decimal(text, rendered)
}

fn same_decimal(text: &str, rendered: &str) -> bool {
    // Identical strict number spellings need no digit normalization.
    if text == rendered {
        return true;
    }
    match (normalized_decimal(text), normalized_decimal(rendered)) {
        (Some((a_negative, a_digits, a_exponent)), Some((b_negative, b_digits, b_exponent))) => {
            a_negative == b_negative
                && a_exponent == b_exponent
                && decimal_digits(a_digits).eq(decimal_digits(b_digits))
        }
        _ => false,
    }
}

// Compare Number's display directly without constructing a temporary
// String. Normalize only the exponent marker and optional plus sign;
// maintain the state across formatter chunks.
fn equivalent_decimal_spelling(text: &str, number: &Number) -> bool {
    fn normalized(byte: u8, after_exponent: &mut bool) -> Option<u8> {
        let skip = *after_exponent && byte == b'+';
        *after_exponent = matches!(byte, b'E' | b'e');
        (!skip).then_some(if byte == b'E' { b'e' } else { byte })
    }

    struct Compare<I> {
        expected: I,
        after_exponent: bool,
    }

    impl<I: Iterator<Item = u8>> fmt::Write for Compare<I> {
        fn write_str(&mut self, chunk: &str) -> fmt::Result {
            for byte in chunk.bytes() {
                if let Some(byte) = normalized(byte, &mut self.after_exponent)
                    && self.expected.next() != Some(byte)
                {
                    return Err(fmt::Error);
                }
            }
            Ok(())
        }
    }

    let mut after_exponent = false;
    let expected = text
        .bytes()
        .filter_map(|byte| normalized(byte, &mut after_exponent));
    let mut compare = Compare {
        expected,
        after_exponent: false,
    };
    fmt::write(&mut compare, format_args!("{number}")).is_ok() && compare.expected.next().is_none()
}

fn decimal_digits(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.bytes().filter(|&byte| byte != b'.')
}

/// Split a decimal into (negative, significant slice, base-10 exponent).
/// The significant slice may contain a decimal point; iterate its digits
/// directly rather than building a joined string for every conversion.
fn normalized_decimal(text: &str) -> Option<(bool, &str, i64)> {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let fraction_len = mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let negative = mantissa.starts_with('-');
    let unsigned = mantissa.trim_start_matches('-');
    let significant = |ch: char| ch != '0' && ch != '.';
    let Some(first) = unsigned.find(significant) else {
        // A zero mantissa is exact regardless of sign or exponent.
        return Some((false, "0", 0));
    };
    let last = unsigned.rfind(significant)? + 1;
    let trailing_zeros = unsigned[last..]
        .bytes()
        .filter(|&byte| byte == b'0')
        .count();
    let exponent = exponent
        .parse::<i64>()
        .ok()?
        .checked_sub(i64::try_from(fraction_len).ok()?)?
        .checked_add(i64::try_from(trailing_zeros).ok()?)?;
    Some((negative, &unsigned[first..last], exponent))
}
