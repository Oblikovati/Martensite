// SPDX-License-Identifier: GPL-2.0-only
//! Exact enclosure arithmetic; rounding is postponed until a proved endpoint.
use super::super::DyadicBound;
use num_bigint::{BigInt, Sign};
use std::cmp::Ordering;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::predicates::roots) struct ExactRatio {
    numerator: BigInt,
    denominator: BigInt,
}
impl ExactRatio {
    pub(in crate::predicates::roots) fn new(
        mut numerator: BigInt,
        mut denominator: BigInt,
    ) -> Self {
        assert_ne!(
            denominator,
            BigInt::from(0),
            "denominator 0; expected nonzero"
        );
        if denominator.sign() == Sign::Minus {
            numerator = -numerator;
            denominator = -denominator;
        }
        if numerator.sign() == Sign::NoSign {
            return Self {
                numerator,
                denominator: 1.into(),
            };
        }
        if denominator.bits() != 1 {
            // Fast path: power-of-2 denominator (e.g. dyadic rationals) reduces by one bit shift.
            if let Some(den_tz) = denominator.trailing_zeros() {
                if denominator.bits() == den_tz + 1 {
                    let shift = numerator.trailing_zeros().map_or(0, |n| n.min(den_tz));
                    if shift > 0 {
                        numerator >>= shift;
                        denominator >>= shift;
                    }
                    return Self {
                        numerator,
                        denominator,
                    };
                }
            }
            let divisor = positive_gcd_bigint(&numerator, &denominator);
            if divisor.bits() != 1 {
                numerator /= &divisor;
                denominator /= divisor;
            }
        }
        Self {
            numerator,
            denominator,
        }
    }
    pub(in crate::predicates::roots) fn from_dyadic(bound: &DyadicBound) -> Self {
        let (numerator, denominator) = bound.ratio();
        // Canonical dyadics give either a unit denominator or an odd numerator
        // over a positive power of two. Both forms are already reduced.
        Self {
            numerator,
            denominator,
        }
    }
    pub(in crate::predicates::roots) fn from_finite(value: f64) -> Self {
        let bound = DyadicBound::from_f64(value).expect("finite input already validated");
        Self::from_dyadic(&bound)
    }
    pub(in crate::predicates::roots) fn add(&self, other: &Self) -> Self {
        if self.denominator == other.denominator {
            return Self::new(&self.numerator + &other.numerator, self.denominator.clone());
        }
        let g = positive_gcd_bigint(&self.denominator, &other.denominator);
        if g.bits() == 1 {
            let numerator =
                &self.numerator * &other.denominator + &other.numerator * &self.denominator;
            return Self::new(numerator, &self.denominator * &other.denominator);
        }
        let left_d = &self.denominator / &g;
        let right_d = &other.denominator / &g;
        let numerator = &self.numerator * &right_d + &other.numerator * &left_d;
        Self::new(numerator, left_d * &other.denominator)
    }
    pub(in crate::predicates::roots) fn negated(&self) -> Self {
        Self {
            numerator: -&self.numerator,
            denominator: self.denominator.clone(),
        }
    }
    /// Multiplies `self` by `2^exponent` via exact trailing-zero cancellation and shifts,
    /// avoiding GCD and BigInt multiplication while preserving the reduced invariant.
    pub(in crate::predicates::roots) fn scale_pow2(&self, exponent: i64) -> Self {
        if self.numerator.sign() == Sign::NoSign || exponent == 0 {
            return self.clone();
        }
        if exponent > 0 {
            let shift = exponent as u64;
            let tz = self.denominator.trailing_zeros().unwrap_or(0);
            let cancel = shift.min(tz);
            let rem = shift - cancel;
            let numerator = if rem == 0 {
                self.numerator.clone()
            } else {
                &self.numerator << rem
            };
            let denominator = if cancel == 0 {
                self.denominator.clone()
            } else {
                &self.denominator >> cancel
            };
            Self {
                numerator,
                denominator,
            }
        } else {
            let shift = exponent.unsigned_abs();
            let tz = self.numerator.trailing_zeros().unwrap_or(0);
            let cancel = shift.min(tz);
            let rem = shift - cancel;
            let numerator = if cancel == 0 {
                self.numerator.clone()
            } else {
                &self.numerator >> cancel
            };
            let denominator = if rem == 0 {
                self.denominator.clone()
            } else {
                &self.denominator << rem
            };
            Self {
                numerator,
                denominator,
            }
        }
    }
    pub(in crate::predicates::roots) fn subtract(&self, other: &Self) -> Self {
        if self.denominator == other.denominator {
            return Self::new(&self.numerator - &other.numerator, self.denominator.clone());
        }
        let g = positive_gcd_bigint(&self.denominator, &other.denominator);
        if g.bits() == 1 {
            let numerator =
                &self.numerator * &other.denominator - &other.numerator * &self.denominator;
            return Self::new(numerator, &self.denominator * &other.denominator);
        }
        let left_d = &self.denominator / &g;
        let right_d = &other.denominator / &g;
        let numerator = &self.numerator * &right_d - &other.numerator * &left_d;
        Self::new(numerator, left_d * &other.denominator)
    }
    pub(in crate::predicates::roots) fn multiply(&self, other: &Self) -> Self {
        if self.numerator.sign() == Sign::NoSign || other.numerator.sign() == Sign::NoSign {
            return Self {
                numerator: BigInt::from(0),
                denominator: BigInt::from(1),
            };
        }
        let g1 = positive_gcd_bigint(&self.numerator, &other.denominator);
        let g2 = positive_gcd_bigint(&other.numerator, &self.denominator);
        let n1 = if g1.bits() == 1 {
            self.numerator.clone()
        } else {
            &self.numerator / &g1
        };
        let d2 = if g1.bits() == 1 {
            other.denominator.clone()
        } else {
            &other.denominator / &g1
        };
        let n2 = if g2.bits() == 1 {
            other.numerator.clone()
        } else {
            &other.numerator / &g2
        };
        let d1 = if g2.bits() == 1 {
            self.denominator.clone()
        } else {
            &self.denominator / &g2
        };
        Self {
            numerator: n1 * n2,
            denominator: d1 * d2,
        }
    }
    pub(in crate::predicates::roots) fn divide(&self, other: &Self) -> Self {
        let numerator = &self.numerator * &other.denominator;
        Self::new(numerator, &self.denominator * &other.numerator)
    }
    pub(in crate::predicates::roots) fn sign(&self) -> Ordering {
        self.numerator.cmp(&BigInt::from(0))
    }
    /// Reduced numerator; the sign of the value is carried here.
    pub(in crate::predicates::roots) fn numerator(&self) -> &BigInt {
        &self.numerator
    }
    /// Reduced, strictly positive denominator.
    pub(in crate::predicates::roots) fn denominator(&self) -> &BigInt {
        &self.denominator
    }
}
impl Ord for ExactRatio {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.denominator == other.denominator {
            return self.numerator.cmp(&other.numerator);
        }
        let left = &self.numerator * &other.denominator;
        let right = &other.numerator * &self.denominator;
        left.cmp(&right)
    }
}
impl PartialOrd for ExactRatio {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
/// Computes the positive GCD of a sequence of `BigInt`s, starting from the smallest
/// nonzero element by bit-length and short-circuiting as soon as the GCD reaches 1.
pub(in crate::predicates::roots) fn iter_gcd_bigint<'a>(
    values: impl Iterator<Item = &'a BigInt> + Clone,
) -> BigInt {
    let mut smallest: Option<(usize, u64, &'a BigInt)> = None;
    for (idx, value) in values.clone().enumerate() {
        if value.sign() == Sign::NoSign {
            continue;
        }
        let bits = value.bits();
        if bits == 1 {
            return BigInt::from(1);
        }
        if smallest.is_none_or(|(_, best_bits, _)| bits < best_bits) {
            smallest = Some((idx, bits, value));
        }
    }
    let Some((seed_idx, _, seed)) = smallest else {
        return BigInt::from(0);
    };
    let mut gcd = BigInt::from_biguint(Sign::Plus, seed.magnitude().clone());
    for (idx, value) in values.enumerate() {
        if idx == seed_idx || value.sign() == Sign::NoSign {
            continue;
        }
        gcd = positive_gcd_bigint(&gcd, value);
        if gcd.bits() == 1 {
            return gcd;
        }
    }
    gcd
}

/// Hybrid multi-precision GCD on magnitudes:
/// - Strips common factors of 2 up front.
/// - Uses register-only `u64` / `u128` binary GCD once operands fit in 128 bits.
/// - Uses in-place binary GCD for medium sizes (`<= 256` bits) to avoid heap churn.
/// - Uses Lehmer's algorithm for large sizes (`> 256` bits), reusing `a`/`b` buffers in place.
pub(in crate::predicates::roots) fn positive_gcd_bigint(left: &BigInt, right: &BigInt) -> BigInt {
    use num_bigint::BigUint;
    let mut a = left.magnitude().clone();
    let mut b = right.magnitude().clone();
    if a == BigUint::ZERO {
        return BigInt::from_biguint(Sign::Plus, b);
    }
    if b == BigUint::ZERO {
        return BigInt::from_biguint(Sign::Plus, a);
    }
    let tz_a = a.trailing_zeros().unwrap_or(0);
    let tz_b = b.trailing_zeros().unwrap_or(0);
    let shift = tz_a.min(tz_b);
    if tz_a > 0 {
        a >>= tz_a;
    }
    if tz_b > 0 {
        b >>= tz_b;
    }
    if a < b {
        std::mem::swap(&mut a, &mut b);
    }
    while b != BigUint::ZERO {
        let a_bits = a.bits();
        if a_bits <= 64 {
            let g = binary_gcd_u64(
                u64::try_from(&a).unwrap_or(0),
                u64::try_from(&b).unwrap_or(0),
            );
            return BigInt::from_biguint(Sign::Plus, BigUint::from(g) << shift);
        }
        if a_bits <= 128 {
            let g = binary_gcd_u128(
                u128::try_from(&a).unwrap_or(0),
                u128::try_from(&b).unwrap_or(0),
            );
            return BigInt::from_biguint(Sign::Plus, BigUint::from(g) << shift);
        }
        let b_bits = b.bits();
        if a_bits <= 256 {
            if a_bits > b_bits + 32 {
                a %= &b;
            } else {
                a -= &b;
            }
            if a != BigUint::ZERO {
                let tz = a.trailing_zeros().unwrap_or(0);
                if tz > 0 {
                    a >>= tz;
                }
            }
            if a < b {
                std::mem::swap(&mut a, &mut b);
            }
            continue;
        }
        // Large operands (> 256 bits): double-word (126-bit) Lehmer eliminates ~62 bits per
        // multi-precision step while keeping all cofactors in u64.
        if a_bits > b_bits + 126 {
            a %= &b;
            std::mem::swap(&mut a, &mut b);
            continue;
        }
        let top_shift = a_bits - 126;
        let x = top_bits_shifted_u128(&a, top_shift);
        let y = top_bits_shifted_u128(&b, top_shift);
        let (u0, v0, u1, v1, even) = lehmer_cofactors_u128(x, y);
        if u1 == 0 {
            a %= &b;
            std::mem::swap(&mut a, &mut b);
        } else if even {
            let mut new_a = &a * u0;
            let tmp = &b * v0;
            new_a -= &tmp;
            a *= u1;
            b *= v1;
            b -= &a;
            a = new_a;
            if a < b {
                std::mem::swap(&mut a, &mut b);
            }
        } else {
            let mut new_a = &b * v0;
            let tmp = &a * u0;
            new_a -= &tmp;
            a *= u1;
            b *= v1;
            a -= &b;
            b = a;
            a = new_a;
            if a < b {
                std::mem::swap(&mut a, &mut b);
            }
        }
    }
    BigInt::from_biguint(Sign::Plus, a << shift)
}

/// Extracts `(n >> shift) as u128` without allocating a shifted `BigUint`.
/// Precondition: `n.bits() <= shift + 128`.
#[inline]
fn top_bits_shifted_u128(n: &num_bigint::BigUint, shift: u64) -> u128 {
    let limb_idx = (shift / 64) as usize;
    let bit_off = (shift % 64) as u32;
    let mut digits = n.iter_u64_digits();
    let len = digits.len();
    if limb_idx >= len {
        return 0;
    }
    let d0 = u128::from(digits.nth(limb_idx).unwrap_or(0));
    let d1 = u128::from(digits.next().unwrap_or(0));
    if bit_off == 0 {
        return d0 | (d1 << 64);
    }
    let d2 = u128::from(digits.next().unwrap_or(0));
    (d0 >> bit_off) | (d1 << (64 - bit_off)) | (d2 << (128 - bit_off))
}

/// Runs double-word Lehmer steps on 126-bit prefixes `(x, y)` (`0 <= y <= x < 2^126`),
/// returning `u64` cofactors `(u0, v0, u1, v1, even)` such that every step is exact on `(a, b)`.
#[inline]
fn lehmer_cofactors_u128(mut x: u128, mut y: u128) -> (u64, u64, u64, u64, bool) {
    let (mut u0, mut v0, mut u1, mut v1): (u64, u64, u64, u64) = (1, 0, 0, 1);
    let mut even = true;
    loop {
        let (u0w, v0w, u1w, v1w) = (
            u128::from(u0),
            u128::from(v0),
            u128::from(u1),
            u128::from(v1),
        );
        let (num_lo, den_hi, num_hi, den_lo) = if even {
            if y <= u1w || x < v0w {
                break;
            }
            (x - v0w, y + v1w, x + u0w, y - u1w)
        } else {
            if y <= v1w || x < u0w {
                break;
            }
            (x - u0w, y + u1w, x + v0w, y - v1w)
        };
        // Fast-path small quotients (q = 1, 2, 3 cover ~68% of Euclidean steps without u128
        // software division __udivti3), and verify q_max == q with one multiply instead of
        // a second u128 division.
        if num_lo < den_hi {
            break;
        }
        let d2 = den_hi << 1;
        let q_min = if num_lo < d2 {
            1u128
        } else if num_lo < d2 + den_hi {
            2u128
        } else if num_lo < (den_hi << 2) {
            3u128
        } else {
            num_lo / den_hi
        };
        // Since num_lo <= num_hi and den_hi >= den_lo, q_min <= q_max = num_hi / den_lo.
        // Thus q_min == q_max iff num_hi - q_min * den_lo < den_lo.
        let Some(prod) = q_min.checked_mul(den_lo) else {
            break;
        };
        if num_hi - prod >= den_lo {
            break;
        }
        let Ok(q) = u64::try_from(q_min) else {
            break;
        };
        let Some(next_u1) = q.checked_mul(u1).and_then(|p| u0.checked_add(p)) else {
            break;
        };
        let Some(next_v1) = q.checked_mul(v1).and_then(|p| v0.checked_add(p)) else {
            break;
        };
        let next_y = x - q_min * y;
        x = y;
        y = next_y;
        u0 = u1;
        u1 = next_u1;
        v0 = v1;
        v1 = next_v1;
        even = !even;
    }
    (u0, v0, u1, v1, even)
}

fn binary_gcd_u128(mut a: u128, mut b: u128) -> u128 {
    if a == 0 {
        return b;
    }
    if b == 0 {
        return a;
    }
    let shift = (a | b).trailing_zeros();
    a >>= a.trailing_zeros();
    loop {
        b >>= b.trailing_zeros();
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        b -= a;
        if b == 0 {
            return a << shift;
        }
    }
}

fn binary_gcd_u64(mut a: u64, mut b: u64) -> u64 {
    if a == 0 {
        return b;
    }
    if b == 0 {
        return a;
    }
    let shift = (a | b).trailing_zeros();
    a >>= a.trailing_zeros();
    loop {
        b >>= b.trailing_zeros();
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        b -= a;
        if b == 0 {
            return a << shift;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic_keeps_rational_value_and_canonical_positive_denominator() {
        let third = ExactRatio::new(1.into(), 3.into());
        let half = ExactRatio::new((-2).into(), (-4).into());
        assert_eq!(third.add(&half), ExactRatio::new(5.into(), 6.into()));
        assert_eq!(half.subtract(&third), ExactRatio::new(1.into(), 6.into()));
        assert_eq!(half.multiply(&third), ExactRatio::new(1.into(), 6.into()));
        assert_eq!(half.divide(&third), ExactRatio::new(3.into(), 2.into()));
        assert_eq!(third.negated().sign(), Ordering::Less);
    }
    #[test]
    fn canonical_dyadics_match_general_ratio_reduction() {
        let low = DyadicBound::new((-8).into(), -66609);
        let high = DyadicBound::new(12.into(), 1022);
        let middle = low.midpoint(&high);
        for bound in [
            DyadicBound::from_f64(-0.).unwrap(),
            low.scale_pow2(32),
            high.difference(&middle),
            middle.difference(&high),
        ] {
            let (numerator, denominator) = bound.ratio();
            assert_eq!(
                ExactRatio::from_dyadic(&bound),
                ExactRatio::new(numerator, denominator)
            );
        }
    }
    #[test]
    fn reduced_arithmetic_matches_cross_products_and_general_gcd() {
        let samples: [(i64, i64); 7] =
            [(0, -9), (3, -5), (6, 10), (2, 5), (9, -3), (5, 7), (13, 17)];
        for (a, b) in samples {
            let left = ExactRatio::new(a.into(), b.into());
            assert_eq!(left, literal_reduction(a.into(), b.into()));
            assert_eq!(left.negated(), literal_reduction((-a).into(), b.into()));
            for (c, d) in samples {
                let right = ExactRatio::new(c.into(), d.into());
                assert_eq!(
                    left.add(&right),
                    literal_reduction((a * d + b * c).into(), (b * d).into())
                );
                assert_eq!(
                    left.subtract(&right),
                    literal_reduction((a * d - b * c).into(), (b * d).into())
                );
                let sign = (b * d).signum();
                assert_eq!(left.cmp(&right), (sign * a * d).cmp(&(sign * b * c)));
            }
        }
    }

    fn literal_reduction(mut numerator: BigInt, mut denominator: BigInt) -> ExactRatio {
        if denominator.sign() == Sign::Minus {
            numerator = -numerator;
            denominator = -denominator;
        }
        let divisor = positive_gcd_bigint(&numerator, &denominator);
        ExactRatio {
            numerator: numerator / &divisor,
            denominator: denominator / divisor,
        }
    }

    #[test]
    fn exact_binary64_conversion_preserves_subnormal_and_extreme_values() {
        for value in [0., -0., f64::from_bits(1), -f64::MAX, 0.1] {
            let dyadic = DyadicBound::from_f64(value).unwrap();
            assert_eq!(
                ExactRatio::from_finite(value),
                ExactRatio::from_dyadic(&dyadic)
            );
        }
        assert!(ExactRatio::from_finite(0.1) > ExactRatio::new(1.into(), 10.into()));
    }

    #[test]
    fn lehmer_gcd_matches_euclid_on_large_inputs() {
        let euclid = |left: &BigInt, right: &BigInt| -> BigInt {
            let mut a = left.magnitude().clone();
            let mut b = right.magnitude().clone();
            while b != num_bigint::BigUint::ZERO {
                let r = a % &b;
                a = b;
                b = r;
            }
            BigInt::from_biguint(Sign::Plus, a)
        };
        // Consecutive Fibonacci numbers (worst case for Euclidean quotients) up to ~2000 bits.
        let (mut f0, mut f1) = (BigInt::from(1), BigInt::from(1));
        for _ in 0..3000 {
            let next = &f0 + &f1;
            f0 = f1;
            f1 = next;
        }
        assert_eq!(positive_gcd_bigint(&f1, &f0), BigInt::from(1));
        let factor = (BigInt::from(1) << 300) + BigInt::from(123456789012345_u64);
        let a = &f1 * &factor;
        let b = &f0 * &factor;
        assert_eq!(positive_gcd_bigint(&a, &b), factor);
        assert_eq!(positive_gcd_bigint(&a, &b), euclid(&a, &b));
        let shifted_a = (&f1 << 127) + BigInt::from(1);
        let shifted_b = (&f0 << 64) + BigInt::from(3);
        assert_eq!(
            positive_gcd_bigint(&shifted_a, &shifted_b),
            euclid(&shifted_a, &shifted_b)
        );
    }
}
