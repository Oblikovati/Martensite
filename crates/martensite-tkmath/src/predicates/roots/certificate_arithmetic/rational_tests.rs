// SPDX-License-Identifier: GPL-2.0-only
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
    let low = DyadicBound::new(-8, -66609);
    let high = DyadicBound::new(12, 1022);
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
    let samples: [(i64, i64); 7] = [(0, -9), (3, -5), (6, 10), (2, 5), (9, -3), (5, 7), (13, 17)];
    for (a, b) in samples {
        let left = ExactRatio::new(a.into(), b.into());
        assert_eq!(left, literal_reduction(a.into(), b.into()));
        assert_eq!(left.negated(), literal_reduction((-a).into(), b.into()));
        for (c, d) in samples {
            assert_pair_reduction(&left, (a, b), (c, d));
        }
    }
}

fn assert_pair_reduction(left: &ExactRatio, (a, b): (i64, i64), (c, d): (i64, i64)) {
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
    let (mut f0, mut f1) = (BigInt::from(1), BigInt::from(1));
    for _ in 0..3000 {
        let next = &f0 + &f1;
        f0 = f1;
        f1 = next;
    }
    assert_eq!(positive_gcd_bigint(&f1, &f0), BigInt::from(1));
    let factor = (BigInt::from(1) << 300) + BigInt::from(123456789012345_u64);
    let (a, b) = (&f1 * &factor, &f0 * &factor);
    assert_eq!(positive_gcd_bigint(&a, &b), factor);
    assert_eq!(positive_gcd_bigint(&a, &b), euclid_gcd(&a, &b));
    let (shifted_a, shifted_b) = (
        (&f1 << 127) + BigInt::from(1),
        (&f0 << 64) + BigInt::from(3),
    );
    assert_eq!(
        positive_gcd_bigint(&shifted_a, &shifted_b),
        euclid_gcd(&shifted_a, &shifted_b)
    );
}

fn euclid_gcd(left: &BigInt, right: &BigInt) -> BigInt {
    let mut a = left.magnitude().clone();
    let mut b = right.magnitude().clone();
    while b != num_bigint::BigUint::ZERO {
        let r = a % &b;
        a = b;
        b = r;
    }
    BigInt::from_biguint(Sign::Plus, a)
}
