// SPDX-License-Identifier: MIT
//! Number parsing with the rules of the C library, and the 24-bit float of the GPU.

fn skip_space(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|&c| !is_space(c));
    &text[start.unwrap_or(text.len())..]
}

/// `isspace` in the C locale.
pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t'..=b'\r')
}

fn sign(text: &[u8]) -> (bool, &[u8]) {
    match text.first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    }
}

fn digit(c: u8, base: u32) -> Option<i64> {
    char::from(c).to_digit(base).map(i64::from)
}

/// `strtoll` that ignores what follows the number. `base` 0 takes C prefixes.
/// Returns `None` when there is no number.
pub(crate) fn strtoll(text: &[u8], base: u32) -> Option<i64> {
    let (negative, mut text) = sign(skip_space(text));
    let mut base = base;
    if base == 0 {
        base = match text {
            [b'0', b'x' | b'X', d, ..] if d.is_ascii_hexdigit() => {
                text = &text[2..];
                16
            }
            [b'0', ..] => 8,
            _ => 10,
        };
    }
    digit(*text.first()?, base)?;
    let mut value = 0i64;
    for d in text.iter().map_while(|&c| digit(c, base)) {
        let d = if negative { -d } else { d };
        value = value.saturating_mul(i64::from(base)).saturating_add(d);
    }
    Some(value)
}

pub(crate) fn atoi(text: &[u8]) -> i32 {
    strtoll(text, 10).unwrap_or(0) as i32
}

/// `atof`: the longest number at the start of `text`, or zero.
pub(crate) fn atof(text: &[u8]) -> f64 {
    let (negative, text) = sign(skip_space(text));
    let starts = |word: &[u8]| {
        text.get(..word.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(word))
    };
    let value = if starts(b"inf") {
        f64::INFINITY
    } else if starts(b"nan") {
        f64::NAN
    } else {
        match text {
            [b'0', b'x' | b'X', rest @ ..] => hex_float(rest),
            _ => match decimal(text) {
                Some(value) => value,
                // Without a number there is nothing to negate.
                None => return 0.0,
            },
        }
    };
    if negative { -value } else { value }
}

fn digits(text: &[u8]) -> usize {
    text.iter().take_while(|c| c.is_ascii_digit()).count()
}

fn decimal(text: &[u8]) -> Option<f64> {
    let mut end = digits(text);
    let mut count = end;
    if text.get(end) == Some(&b'.') {
        let fraction = digits(&text[end + 1..]);
        count += fraction;
        end += 1 + fraction;
    }
    if count == 0 {
        return None;
    }
    if matches!(text.get(end), Some(b'e' | b'E')) {
        let signed = usize::from(matches!(text.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits(&text[(end + 1 + signed).min(text.len())..]);
        if exponent > 0 {
            end += 1 + signed + exponent;
        }
    }
    std::str::from_utf8(&text[..end])
        .ok()
        .and_then(|number| number.parse().ok())
}

/// The part of a hexadecimal float after `0x`.
fn hex_float(text: &[u8]) -> f64 {
    let mut mantissa = 0u64;
    let mut exponent = 0i64;
    let mut point = false;
    let mut end = 0;
    for &c in text {
        match digit(c, 16) {
            Some(d) if mantissa >> 56 == 0 => {
                mantissa = mantissa << 4 | d as u64;
                exponent -= if point { 4 } else { 0 };
            }
            // Bits past the precision of a double only decide the rounding.
            Some(d) => {
                mantissa |= u64::from(d != 0);
                exponent += if point { 0 } else { 4 };
            }
            None if c == b'.' && !point => point = true,
            None => break,
        }
        end += 1;
    }
    if let [b'p' | b'P', rest @ ..] = &text[end..] {
        let (negative, rest) = sign(rest);
        if digits(rest) > 0 {
            let value = strtoll(rest, 10).unwrap_or(0).min(1 << 20);
            exponent += if negative { -value } else { value };
        }
    }
    let exponent = exponent.clamp(-4000, 4000) as i32;
    mantissa as f64 * 2f64.powi(exponent / 2) * 2f64.powi(exponent - exponent / 2)
}

/// The float format of the GPU: 1 sign, 7 exponent and 16 mantissa bits.
/// The mantissa is truncated, small values become zero and large ones infinity.
pub fn f32_to_f24(value: f32) -> u32 {
    let bits = value.to_bits();
    let sign = bits >> 31 << 23;
    let mantissa = (bits & 0x7F_FFFF) >> 7;
    let exponent = (bits >> 23 & 0xFF) as i32 - 127 + 63;
    match exponent {
        ..0 => sign,
        0..=0x7F => sign | (exponent as u32) << 16 | mantissa,
        _ => sign | 0x7F << 16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_like_c() {
        assert_eq!(strtoll(b"0x1F]", 0), Some(31));
        assert_eq!(strtoll(b"010", 0), Some(8));
        assert_eq!(strtoll(b"09", 0), Some(0));
        assert_eq!(strtoll(b"0x", 0), Some(0));
        assert_eq!(strtoll(b" -3z", 0), Some(-3));
        assert_eq!(strtoll(b"z", 0), None);
        assert_eq!(atoi(b"99999999999999999999"), -1);
    }

    #[test]
    fn floats_like_c() {
        assert_eq!(atof(b"1.5f"), 1.5);
        assert_eq!(atof(b"-.5e1x"), -5.0);
        assert_eq!(atof(b"2e+"), 2.0);
        assert_eq!(atof(b"."), 0.0);
        assert!(atof(b"-Jan").is_sign_positive());
        assert!(atof(b"-0").is_sign_negative());
        assert_eq!(atof(b"0x1.8p1"), 3.0);
        assert_eq!(atof(b"-Infinity"), f64::NEG_INFINITY);
    }

    #[test]
    fn f24() {
        assert_eq!(f32_to_f24(1.0), 0x3F0000);
        assert_eq!(f32_to_f24(-2.0), 0xC00000);
        assert_eq!(f32_to_f24(0.5), 0x3E0000);
        assert_eq!(f32_to_f24(0.0), 0);
        assert_eq!(f32_to_f24(f32::MAX), 0x7F0000);
        assert_eq!(f32_to_f24(-1e-30), 0x800000);
    }
}
