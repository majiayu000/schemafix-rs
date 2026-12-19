//! String → null / boolean / number conversions driven by `type`.

use std::borrow::Cow;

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

/// An integer's decimal text when the schema accepts strings but no numbers.
/// Floats are left alone: their original spelling (`1.50`) is already lost.
fn integer_text(value: &Value, types: &[&str]) -> Option<String> {
    let wants_only_string =
        types.contains(&"string") && !types.contains(&"number") && !types.contains(&"integer");
    let integral = value.is_i64() || value.is_u64();
    (wants_only_string && integral).then(|| value.to_string())
}

fn convert(text: &str, types: &[&str]) -> Option<(FixKind, Value)> {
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
    let magnitude = digits.parse::<u64>().ok()?.checked_mul(scale)?;
    (negative == (integer < 0) && magnitude == integer.unsigned_abs()).then_some(integer)
}

/// Whether converting `text` to `number` loses no precision.
fn numeric_string_round_trips(text: &str, number: &Number) -> bool {
    // Only arbitrary_precision can store u128::MAX. In that mode, compare the
    // retained decimal directly, since as_f64() may round an exact Number.
    if Number::from_u128(u128::MAX).is_some() {
        // Parsing can lowercase E and insert an exponent's optional + sign.
        let decimal_spelling = |text: &str| text.replace('E', "e").replace("e+", "e");
        return decimal_spelling(text) == decimal_spelling(&number.to_string());
    }
    // The shortest float representation can hide rounding of large integers.
    // Render integral floats in full; ordinary fractions use JSON's decimal form.
    let rendered = match number.as_f64() {
        Some(value) if value.fract() == 0.0 => format!("{value:.0}"),
        _ => number.to_string(),
    };
    // Identical strict number spellings need no digit normalization.
    if text == rendered {
        return true;
    }
    match (normalized_decimal(text), normalized_decimal(&rendered)) {
        (Some(original), Some(converted)) => original == converted,
        _ => false,
    }
}

/// Split a decimal into (negative, significant digits, base-10 exponent).
fn normalized_decimal(text: &str) -> Option<(bool, Cow<'_, str>, i64)> {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let fraction_len = mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let negative = mantissa.starts_with('-');
    let unsigned = mantissa.trim_start_matches('-');
    let significant = |ch: char| ch != '0' && ch != '.';
    let Some(first) = unsigned.find(significant) else {
        // A zero mantissa is exact regardless of sign or exponent.
        return Some((false, Cow::Borrowed("0"), 0));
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
    let significant = &unsigned[first..last];
    let digits = match significant.split_once('.') {
        Some((whole, fraction)) => {
            let mut joined = String::with_capacity(whole.len() + fraction.len());
            joined.push_str(whole);
            joined.push_str(fraction);
            Cow::Owned(joined)
        }
        None => Cow::Borrowed(significant),
    };
    Some((negative, digits, exponent))
}
