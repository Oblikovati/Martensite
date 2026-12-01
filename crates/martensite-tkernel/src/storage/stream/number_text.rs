//! glibc `printf("%.*g")`, which libstdc++ uses to insert a `double`.
use std::fmt::Write as _;
use std::io;

/// Maximum significant digits handled on the stack without heap allocation.
const STACK_PRECISION_LIMIT: usize = 32;
/// Leading headroom in `StackFmtBuf` so `-4 <= exponent < 0` fixed layouts can
/// prepend `"-0.000"` in place without a second buffer.
const HEADROOM: usize = 6;

struct StackFmtBuf<'a> {
    bytes: &'a mut [u8; 64],
    len: usize,
}

impl<'a> StackFmtBuf<'a> {
    #[inline]
    fn new(bytes: &'a mut [u8; 64]) -> Self {
        Self {
            bytes,
            len: HEADROOM,
        }
    }
}

impl std::fmt::Write for StackFmtBuf<'_> {
    #[inline]
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let src = s.as_bytes();
        let end = self.len + src.len();
        if end > self.bytes.len() {
            return Err(std::fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(src);
        self.len = end;
        Ok(())
    }
}

/// Writes `value` formatted like `printf("%.*g", precision, value)` in the "C" locale
/// directly to `out` without heap allocation for typical precisions (`<= 32`).
///
/// ```
/// use martensite_tkernel::storage::write_general;
/// let mut out = Vec::new();
/// write_general(&mut out, 0.1, 17).unwrap();
/// assert_eq!(out, b"0.10000000000000001");
/// ```
pub fn write_general(
    out: &mut (impl io::Write + ?Sized),
    value: f64,
    precision: usize,
) -> io::Result<()> {
    if !value.is_finite() {
        return out.write_all(glibc_nonfinite_bytes(value));
    }
    if value == 0.0 {
        return out.write_all(if value.is_sign_negative() {
            b"-0"
        } else {
            b"0"
        });
    }
    let significant = precision.max(1);
    if significant > STACK_PRECISION_LIMIT {
        return out.write_all(format_general_heap(value, significant).as_bytes());
    }
    let mut buf = [0u8; 64];
    let (start, end) = format_general_stack(value, significant, &mut buf);
    out.write_all(&buf[start..end])
}

/// Formats `value` like `printf("%.*g", precision, value)` in the "C" locale.
///
/// Rust's `{:.N e}` rounds the exact binary value half-to-even, as glibc does, so the
/// significant digits agree; this function only rearranges them into `%g` layout.
///
/// ```
/// use martensite_tkernel::storage::format_general;
/// assert_eq!(format_general(0.1, 17), "0.10000000000000001");
/// assert_eq!(format_general(1e22, 17), "1e+22");
/// assert_eq!(format_general(2.5, 1), "2");
/// ```
pub fn format_general(value: f64, precision: usize) -> String {
    let mut buf = Vec::with_capacity(precision.clamp(8, 32) + 8);
    let _ = write_general(&mut buf, value, precision);
    String::from_utf8(buf).expect("ASCII float formatting")
}

/// Writes `value` into a stack buffer and passes the formatted slice to `visit`.
#[inline]
pub(super) fn with_formatted_general<R>(
    value: f64,
    precision: usize,
    visit: impl FnOnce(&[u8]) -> R,
) -> R {
    if !value.is_finite() {
        return visit(glibc_nonfinite_bytes(value));
    }
    if value == 0.0 {
        return visit(if value.is_sign_negative() {
            b"-0"
        } else {
            b"0"
        });
    }
    let significant = precision.max(1);
    if significant > STACK_PRECISION_LIMIT {
        let heap = format_general_heap(value, significant);
        return visit(heap.as_bytes());
    }
    let mut buf = [0u8; 64];
    let (start, end) = format_general_stack(value, significant, &mut buf);
    visit(&buf[start..end])
}

/// Formats finite, non-zero `value` with `1 <= significant <= STACK_PRECISION_LIMIT`
/// in place inside `buf`, returning the `(start, end)` byte range.
#[inline]
fn format_general_stack(value: f64, significant: usize, buf: &mut [u8; 64]) -> (usize, usize) {
    if let Some(range) = try_format_exact_int(value, significant, buf) {
        return range;
    }
    let total_len = {
        let mut sci = StackFmtBuf::new(buf);
        let _ = write!(&mut sci, "{value:.*e}", significant - 1);
        sci.len
    };
    let mut e_pos = total_len - 1;
    while e_pos > HEADROOM && buf[e_pos] != b'e' {
        e_pos -= 1;
    }
    let exponent = parse_ascii_exponent(&buf[e_pos + 1..total_len]);
    if exponent < -4 || exponent >= significant as i64 {
        return layout_scientific_in_place(buf, e_pos, exponent);
    }
    layout_fixed_in_place(buf, e_pos, exponent)
}

/// Exact integer fast path: bypasses Dragon4 when `value` is an exact integer whose
/// decimal representation has at most `significant` digits (so zero rounding occurs).
#[inline]
fn try_format_exact_int(
    value: f64,
    significant: usize,
    buf: &mut [u8; 64],
) -> Option<(usize, usize)> {
    let limit = if significant >= 9 {
        1_000_000_000.0
    } else if significant >= 6 {
        1_000_000.0
    } else {
        return None;
    };
    let abs = value.abs();
    if abs >= limit || value.fract() != 0.0 {
        return None;
    }
    let mut n = abs as u64;
    let mut pos = buf.len();
    while n > 0 {
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    if value.is_sign_negative() {
        pos -= 1;
        buf[pos] = b'-';
    }
    Some((pos, buf.len()))
}

#[inline]
fn parse_ascii_exponent(bytes: &[u8]) -> i64 {
    let (neg, digits) = match bytes.first() {
        Some(b'-') => (true, &bytes[1..]),
        Some(b'+') => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    let mut acc = 0_i64;
    for &b in digits {
        acc = acc * 10 + i64::from(b - b'0');
    }
    if neg { -acc } else { acc }
}

#[inline]
fn layout_scientific_in_place(buf: &mut [u8; 64], e_pos: usize, exponent: i64) -> (usize, usize) {
    let first_digit = if buf[HEADROOM] == b'-' {
        HEADROOM + 1
    } else {
        HEADROOM
    };
    let mut end = e_pos;
    if first_digit + 1 < e_pos && buf[first_digit + 1] == b'.' {
        while end > first_digit + 2 && buf[end - 1] == b'0' {
            end -= 1;
        }
        if end == first_digit + 2 && buf[end - 1] == b'.' {
            end -= 1;
        }
    }
    buf[end] = b'e';
    end += 1;
    let abs_exp = if exponent < 0 {
        buf[end] = b'-';
        end += 1;
        (-exponent) as u32
    } else {
        buf[end] = b'+';
        end += 1;
        exponent as u32
    };
    if abs_exp >= 100 {
        buf[end] = b'0' + (abs_exp / 100) as u8;
        buf[end + 1] = b'0' + ((abs_exp / 10) % 10) as u8;
        buf[end + 2] = b'0' + (abs_exp % 10) as u8;
        end += 3;
    } else {
        buf[end] = b'0' + (abs_exp / 10) as u8;
        buf[end + 1] = b'0' + (abs_exp % 10) as u8;
        end += 2;
    }
    (HEADROOM, end)
}

#[inline]
fn layout_fixed_in_place(buf: &mut [u8; 64], e_pos: usize, exponent: i64) -> (usize, usize) {
    let negative = buf[HEADROOM] == b'-';
    let first_digit = if negative { HEADROOM + 1 } else { HEADROOM };
    let has_dot = first_digit + 1 < e_pos && buf[first_digit + 1] == b'.';
    if exponent >= 0 {
        let exp = exponent as usize;
        if !has_dot {
            return (HEADROOM, e_pos);
        }
        let dot = first_digit + 1;
        if exp > 0 {
            buf.copy_within(dot + 1..dot + 1 + exp, dot);
            buf[dot + exp] = b'.';
        }
        let new_dot = dot + exp;
        let mut end = e_pos;
        while end > new_dot + 1 && buf[end - 1] == b'0' {
            end -= 1;
        }
        if end == new_dot + 1 {
            end = new_dot;
        }
        return (HEADROOM, end);
    }
    let digits_start = if has_dot {
        let dot = first_digit + 1;
        buf[dot] = buf[first_digit];
        dot
    } else {
        first_digit
    };
    let mut end = e_pos;
    while end > digits_start && buf[end - 1] == b'0' {
        end -= 1;
    }
    let zeros = (-exponent - 1) as usize;
    let mut pos = digits_start;
    for _ in 0..zeros {
        pos -= 1;
        buf[pos] = b'0';
    }
    pos -= 1;
    buf[pos] = b'.';
    pos -= 1;
    buf[pos] = b'0';
    if negative {
        pos -= 1;
        buf[pos] = b'-';
    }
    (pos, end)
}

/// glibc's `inf`/`nan` spelling, signed by the sign bit, on every target. Stream
/// text is compared across platforms, so Windows UCRT's `-nan(ind)` is not used
/// here (#201).
#[inline]
fn glibc_nonfinite_bytes(value: f64) -> &'static [u8] {
    match (value.is_nan(), value.is_sign_negative()) {
        (true, true) => b"-nan",
        (true, false) => b"nan",
        (false, true) => b"-inf",
        (false, false) => b"inf",
    }
}

fn format_general_heap(value: f64, significant: usize) -> String {
    let scientific = format!("{value:.*e}", significant - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap();
    let exponent: i64 = exponent.parse().unwrap();
    if exponent < -4 || exponent >= significant as i64 {
        return format!("{}e{exponent:+03}", strip_fraction_zeros(mantissa));
    }
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let text = if exponent >= 0 {
        let integer_length = exponent as usize + 1;
        let (integer, fraction) = digits.split_at(integer_length.min(digits.len()));
        format!("{integer}.{fraction}")
    } else {
        format!("0.{}{digits}", "0".repeat((-exponent - 1) as usize))
    };
    let text = strip_fraction_zeros(&text);
    if negative {
        format!("-{text}")
    } else {
        text.to_string()
    }
}

fn strip_fraction_zeros(text: &str) -> &str {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_write_general_matches_heap_across_edge_cases() {
        let values = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            42.0,
            -42.0,
            100.0,
            999_999.0,
            1_000_000.0,
            -999_999_999.0,
            1_000_000_000.0,
            0.1,
            -0.1,
            0.0001,
            0.00009999999,
            0.00001,
            123456.789,
            f64::from(0.57735_f32),
            1e9,
            1e17,
            1e22,
            1e100,
            -1e-4,
            -1e-5,
            -1e-100,
            f64::MIN_POSITIVE,
            5e-324,
            2.5,
            std::f64::consts::PI,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            -f64::NAN,
        ];
        for precision in [0, 1, 2, 3, 6, 9, 15, 17] {
            for value in values {
                let actual = format_general(value, precision);
                let expected = if !value.is_finite() {
                    String::from_utf8_lossy(glibc_nonfinite_bytes(value)).into_owned()
                } else {
                    format_general_heap(value, precision.max(1))
                };
                assert_eq!(actual, expected, "value={value:?} precision={precision}");
            }
        }
    }
}
