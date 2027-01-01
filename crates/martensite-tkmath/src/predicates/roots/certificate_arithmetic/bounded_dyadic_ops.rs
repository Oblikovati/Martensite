// SPDX-License-Identifier: GPL-2.0-only
//! Inline and spilled product, shift, and floor/ceil division helpers for dyadic intervals.
use super::super::dyadic_int::{DyadicInt, WideProduct};
use super::{Checked, Interval, check_bits, checked};
use num_bigint::{BigInt, Sign};

pub(super) fn multiply_inline(a: &Interval, b: &Interval, shift: usize) -> Checked<Interval> {
    if let Some([(l0, l1), (u0, u1)]) = multiply_extrema(a, b)
        && let (Some(lo), Some(hi)) = (WideProduct::mul(l0, l1), WideProduct::mul(u0, u1))
    {
        return Ok(shift_wide_pair(lo, hi, shift));
    }
    multiply_inline_four_corners(a, b, shift)
}

fn multiply_inline_four_corners(a: &Interval, b: &Interval, shift: usize) -> Checked<Interval> {
    let (Some(p0), Some(p1), Some(p2), Some(p3)) = (
        WideProduct::mul(&a.lower, &b.lower),
        WideProduct::mul(&a.lower, &b.upper),
        WideProduct::mul(&a.upper, &b.lower),
        WideProduct::mul(&a.upper, &b.upper),
    ) else {
        return multiply_big(a, b, shift);
    };
    let lower = p0.min(p1).min(p2).min(p3);
    let upper = p0.max(p1).max(p2).max(p3);
    Ok(shift_wide_pair(lower, upper, shift))
}

fn shift_wide_pair(lower: WideProduct, upper: WideProduct, shift: usize) -> Interval {
    Interval {
        lower: lower.shr_floor(shift),
        upper: upper.shr_ceil(shift),
    }
}

pub(super) fn multiply_big(a: &Interval, b: &Interval, shift: usize) -> Checked<Interval> {
    if let Some([(l0, l1), (u0, u1)]) = multiply_extrema(a, b) {
        let lo = l0.to_bigint() * l1.to_bigint();
        let hi = u0.to_bigint() * u1.to_bigint();
        return rounded_shift_big(&lo, &hi, shift);
    }
    let [al, au] = [a.lower.to_bigint(), a.upper.to_bigint()];
    let [bl, bu] = [b.lower.to_bigint(), b.upper.to_bigint()];
    let products = [&al * &bl, &al * &bu, &au * &bl, &au * &bu];
    let [p0, p1, p2, p3] = &products;
    rounded_shift_big(
        p0.min(p1).min(p2).min(p3),
        p0.max(p1).max(p2).max(p3),
        shift,
    )
}

pub(super) fn rounded_shift_big(lower: &BigInt, upper: &BigInt, shift: usize) -> Checked<Interval> {
    check_bits(lower.bits().max(upper.bits()))?;
    let mut ceiling = upper >> shift;
    if upper
        .trailing_zeros()
        .is_some_and(|zeros| zeros < shift as u64)
    {
        ceiling += 1;
    }
    checked((lower >> shift).into(), ceiling.into())
}

pub(super) fn scaled_div_positive(
    num: &DyadicInt,
    shift: usize,
    den: &DyadicInt,
    ceil: bool,
) -> DyadicInt {
    if num.is_zero() {
        return DyadicInt::ZERO;
    }
    if let Some(power_shifted) = scaled_div_power_of_two(num, shift, den, ceil) {
        return power_shifted;
    }
    let (scaled, d) = (num.to_bigint() << shift, den.to_bigint());
    DyadicInt::from_bigint(if ceil {
        divide_ceil_big(&scaled, &d)
    } else {
        divide_floor_big(&scaled, &d)
    })
}

fn scaled_div_power_of_two(
    num: &DyadicInt,
    shift: usize,
    den: &DyadicInt,
    ceil: bool,
) -> Option<DyadicInt> {
    let den_bits = den.bits();
    if den_bits == 0 || den.trailing_zeros() != Some(den_bits - 1) {
        return None;
    }
    let k = (den_bits - 1) as usize;
    if shift >= k {
        return Some(num.shl_bits(shift - k));
    }
    Some(if ceil {
        num.shr_ceil(k - shift)
    } else {
        num.shr_floor(k - shift)
    })
}

pub(super) fn divide_floor_big(numerator: &BigInt, denominator: &BigInt) -> BigInt {
    let quotient = numerator / denominator;
    if numerator.sign() == Sign::Minus && numerator % denominator != BigInt::from(0) {
        return quotient - 1;
    }
    quotient
}

pub(super) fn divide_ceil_big(numerator: &BigInt, denominator: &BigInt) -> BigInt {
    -divide_floor_big(&(-numerator), denominator)
}

fn multiply_extrema<'a>(
    a: &'a Interval,
    b: &'a Interval,
) -> Option<[(&'a DyadicInt, &'a DyadicInt); 2]> {
    if a.lower > a.upper || b.lower > b.upper {
        return None;
    }
    sign_definite_product_extrema(a, b).or_else(|| sign_definite_product_extrema(b, a))
}

fn sign_definite_product_extrema<'a>(
    a: &'a Interval,
    b: &'a Interval,
) -> Option<[(&'a DyadicInt, &'a DyadicInt); 2]> {
    // The order of the right endpoints follows the sign of the left interval.
    let [lo, hi] = if a.lower.sign() != Sign::Minus {
        [&b.lower, &b.upper]
    } else if a.upper.sign() != Sign::Plus {
        [&b.upper, &b.lower]
    } else {
        return None;
    };
    let left = [&a.lower, &a.upper];
    let lower = left[usize::from(lo.sign() == Sign::Minus)];
    let upper = left[usize::from(hi.sign() != Sign::Minus)];
    Some([(lower, lo), (upper, hi)])
}
