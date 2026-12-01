//! glibc `printf("%.*g")`, which libstdc++ uses to insert a `double`.
use std::fmt::Write as _;
use std::io;

/// Maximum significant digits handled on the stack without heap allocation.
const STACK_PRECISION_LIMIT: usize = 32;

struct StackFmtBuf {
    bytes: [u8; 64],
    len: usize,
}

impl StackFmtBuf {
    #[inline]
    fn new() -> Self {
        Self {
            bytes: [0; 64],
            len: 0,
        }
    }

    #[inline]
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("ASCII float formatting")
    }
}

impl std::fmt::Write for StackFmtBuf {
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
    let significant = precision.max(1);
    if significant > STACK_PRECISION_LIMIT {
        return out.write_all(format_general_heap(value, significant).as_bytes());
    }
    let mut sci = StackFmtBuf::new();
    let _ = write!(&mut sci, "{value:.*e}", significant - 1);
    let (mantissa, exponent_str) = sci.as_str().split_once('e').unwrap();
    let exponent: i64 = exponent_str.parse().unwrap();
    if exponent < -4 || exponent >= significant as i64 {
        out.write_all(strip_fraction_zeros(mantissa).as_bytes())?;
        return write!(out, "e{exponent:+03}");
    }
    write_fixed_layout(out, mantissa, exponent)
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
    let significant = precision.max(1);
    if significant > STACK_PRECISION_LIMIT {
        let heap = format_general_heap(value, significant);
        return visit(heap.as_bytes());
    }
    let mut buf = [0u8; 64];
    let mut cursor = io::Cursor::new(&mut buf[..]);
    let _ = write_general(&mut cursor, value, significant);
    let len = cursor.position() as usize;
    visit(&buf[..len])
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

fn write_fixed_layout(
    out: &mut (impl io::Write + ?Sized),
    mantissa: &str,
    exponent: i64,
) -> io::Result<()> {
    let negative = mantissa.starts_with('-');
    let mut digits = [0u8; STACK_PRECISION_LIMIT];
    let mut count = 0usize;
    for byte in mantissa.bytes() {
        if byte.is_ascii_digit() {
            digits[count] = byte;
            count += 1;
        }
    }
    if negative {
        out.write_all(b"-")?;
    }
    if exponent >= 0 {
        let integer_length = (exponent as usize + 1).min(count);
        out.write_all(&digits[..integer_length])?;
        let mut frac_end = count;
        while frac_end > integer_length && digits[frac_end - 1] == b'0' {
            frac_end -= 1;
        }
        if frac_end > integer_length {
            out.write_all(b".")?;
            out.write_all(&digits[integer_length..frac_end])?;
        }
        return Ok(());
    }
    let mut trimmed_end = count;
    while trimmed_end > 0 && digits[trimmed_end - 1] == b'0' {
        trimmed_end -= 1;
    }
    if trimmed_end == 0 {
        return out.write_all(b"0");
    }
    let zeros = (-exponent - 1) as usize;
    out.write_all(b"0.")?;
    out.write_all(&b"0000"[..zeros])?;
    out.write_all(&digits[..trimmed_end])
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
            0.1,
            -0.1,
            0.0001,
            0.00009999999,
            0.00001,
            123456.789,
            1e9,
            1e17,
            1e22,
            -1e-4,
            -1e-5,
            2.5,
            std::f64::consts::PI,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            -f64::NAN,
        ];
        for precision in [0, 1, 6, 9, 15, 17] {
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
