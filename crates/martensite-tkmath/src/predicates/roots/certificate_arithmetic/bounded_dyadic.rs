// SPDX-License-Identifier: GPL-2.0-only
//! Outward fixed-grid dyadic intervals; polynomial arithmetic never normalizes ratios.
#[path = "bounded_dyadic_ops.rs"]
mod ops;
use super::bounded_failure::{BoundedArithmeticFailure as Failure, Checked};
use super::dyadic_int::DyadicInt;
use crate::predicates::roots::{
    DyadicBound,
    certificate_arithmetic::{ExactRatio, rounding::outward_binary64},
};
use num_bigint::{BigInt, Sign};
#[cfg(test)]
use ops::rounded_shift_big;
use ops::{divide_ceil_big, divide_floor_big, multiply_big, multiply_inline, scaled_div_positive};

const MAX_INTEGER_BITS: u64 = 16_384;
const BINARY64_DENOMINATOR_SHIFT: usize = 1074;
// The degree-five projected cone trace combines a degree-40 trigonometric
// enclosure, a degree-five meridian and degree-nine rational weights (#419).
pub(in crate::predicates::roots) const MAX_BERNSTEIN_PRODUCT_DEGREE: usize = 54;
const BINOMIAL_SIDE: usize = MAX_BERNSTEIN_PRODUCT_DEGREE + 1;
static BINOMIALS: [[u64; BINOMIAL_SIDE]; BINOMIAL_SIDE] = binomial_table();

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::predicates::roots) struct ArithmeticPolicy {
    pub fractional_bits: u16,
    pub max_operations: u32,
}
impl Default for ArithmeticPolicy {
    fn default() -> Self {
        Self {
            fractional_bits: 128,
            max_operations: 100_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::predicates::roots) struct Interval {
    pub lower: DyadicInt,
    pub upper: DyadicInt,
}
impl Interval {
    pub fn magnitude(&self) -> DyadicInt {
        self.lower.abs().max(self.upper.abs())
    }

    pub fn is_zero(&self) -> bool {
        self.lower.is_zero() && self.upper.is_zero()
    }

    pub fn is_inline_pair(&self) -> bool {
        self.lower.is_inline() && self.upper.is_inline()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::predicates::roots) enum PositiveSqrtFailure {
    Arithmetic(Failure),
    InvalidInterval {
        lower: DyadicBound,
        upper: DyadicBound,
    },
}
impl From<Failure> for PositiveSqrtFailure {
    fn from(cause: Failure) -> Self {
        Self::Arithmetic(cause)
    }
}

pub(in crate::predicates::roots) struct Arithmetic<'a> {
    options: ArithmeticPolicy,
    operations: u32,
    cancelled: &'a mut (dyn FnMut() -> bool + Send),
}
impl<'a> Arithmetic<'a> {
    pub fn new(options: ArithmeticPolicy, cancelled: &'a mut (dyn FnMut() -> bool + Send)) -> Self {
        Self {
            options,
            operations: 0,
            cancelled,
        }
    }
    pub fn operations(&self) -> u32 {
        self.operations
    }
    pub fn policy(&self) -> ArithmeticPolicy {
        self.options
    }
    pub fn fractional_bits(&self) -> u16 {
        self.options.fractional_bits
    }
    pub fn quantum(&self) -> Interval {
        Interval {
            lower: DyadicInt::ONE,
            upper: DyadicInt::ONE,
        }
    }
    pub fn binomial(&self, n: usize, k: usize) -> u64 {
        BINOMIALS[n][k]
    }
    pub fn zero(&self) -> Interval {
        Interval {
            lower: DyadicInt::ZERO,
            upper: DyadicInt::ZERO,
        }
    }
    pub fn scalar(&mut self, value: f64) -> Checked<Interval> {
        self.charge()?;
        scalar_bounds(value, usize::from(self.options.fractional_bits))
    }
    pub fn rational(&mut self, exact: &ExactRatio) -> Checked<Interval> {
        self.charge()?;
        let scaled = exact.numerator() << usize::from(self.options.fractional_bits);
        self.rounded_big(&scaled, &scaled, exact.denominator())
    }
    pub fn add(&mut self, a: &Interval, b: &Interval) -> Checked<Interval> {
        self.charge()?;
        checked(&a.lower + &b.lower, &a.upper + &b.upper)
    }
    pub fn subtract(&mut self, a: &Interval, b: &Interval) -> Checked<Interval> {
        self.charge()?;
        checked(&a.lower - &b.upper, &a.upper - &b.lower)
    }
    pub fn multiply(&mut self, a: &Interval, b: &Interval) -> Checked<Interval> {
        self.charge()?;
        let shift = usize::from(self.options.fractional_bits);
        if a.is_inline_pair() && b.is_inline_pair() {
            return multiply_inline(a, b, shift);
        }
        multiply_big(a, b, shift)
    }
    pub fn positive_sqrt(&mut self, value: &Interval) -> Result<Interval, PositiveSqrtFailure> {
        self.charge()?;
        self.positive_sqrt_domain(value)?;
        let shift = usize::from(self.options.fractional_bits);
        let lower = value.lower.to_bigint() << shift;
        let upper = value.upper.to_bigint() << shift;
        check_bits(lower.bits().max(upper.bits()))?;
        let lower_root = lower.sqrt();
        let mut upper_root = upper.sqrt();
        if &upper_root * &upper_root < upper {
            upper_root += 1;
        }
        Ok(checked(lower_root.into(), upper_root.into())?)
    }
    fn positive_sqrt_domain(&self, value: &Interval) -> Result<(), PositiveSqrtFailure> {
        if value.lower > value.upper {
            let exponent = -i32::from(self.options.fractional_bits);
            return Err(PositiveSqrtFailure::InvalidInterval {
                lower: DyadicBound::new(value.lower.clone(), exponent),
                upper: DyadicBound::new(value.upper.clone(), exponent),
            });
        }
        self.positive_denominator(&value.lower).map_err(Into::into)
    }
    pub fn fraction(
        &mut self,
        a: &Interval,
        numerator: u64,
        denominator: u64,
    ) -> Checked<Interval> {
        self.charge()?;
        if let (Some(lower), Some(upper)) = (
            a.lower.mul_div_u64_rounded(numerator, denominator, false),
            a.upper.mul_div_u64_rounded(numerator, denominator, true),
        ) {
            return Ok(Interval { lower, upper });
        }
        self.rounded_big(
            &(a.lower.to_bigint() * numerator),
            &(a.upper.to_bigint() * numerator),
            &BigInt::from(denominator),
        )
    }
    pub fn divide(&mut self, a: &Interval, b: &Interval) -> Checked<Interval> {
        self.charge()?;
        self.positive_denominator(&b.lower)?;
        if a.lower <= a.upper && b.lower <= b.upper {
            return self.divide_ordered(a, b);
        }
        self.divide_four_corners(a, b)
    }
    fn divide_four_corners(&self, a: &Interval, b: &Interval) -> Checked<Interval> {
        let shift = usize::from(self.options.fractional_bits);
        let [al, au] = [a.lower.to_bigint() << shift, a.upper.to_bigint() << shift];
        let [bl, bu] = [b.lower.to_bigint(), b.upper.to_bigint()];
        let pairs = [(&al, &bl), (&al, &bu), (&au, &bl), (&au, &bu)];
        let [c0, c1, c2, c3] = pairs.map(|(num, den)| self.rounded_big(num, num, den));
        let bounds = [c0?, c1?, c2?, c3?];
        let lower = bounds
            .iter()
            .fold(bounds[0].lower.clone(), |acc, v| acc.min(v.lower.clone()));
        let upper = bounds
            .iter()
            .fold(bounds[0].upper.clone(), |acc, v| acc.max(v.upper.clone()));
        checked(lower, upper)
    }
    fn divide_ordered(&self, a: &Interval, b: &Interval) -> Checked<Interval> {
        let shift = usize::from(self.options.fractional_bits);
        check_bits(shifted_bits(&a.lower, shift))?;
        check_bits(shifted_bits(&a.upper, shift))?;
        // Keep the legacy lower numerator size check before the upper numerator check.
        let lo_den = if a.lower.sign() == Sign::Minus {
            &b.lower
        } else {
            &b.upper
        };
        let hi_den = if a.upper.sign() == Sign::Minus {
            &b.upper
        } else {
            &b.lower
        };
        checked(
            scaled_div_positive(&a.lower, shift, lo_den, false),
            scaled_div_positive(&a.upper, shift, hi_den, true),
        )
    }
    pub fn integer_scale(&mut self, a: &Interval, factor: &DyadicInt) -> Checked<Interval> {
        self.charge()?;
        let (lower, upper) = if factor.sign() == Sign::Minus {
            (&a.upper, &a.lower)
        } else {
            (&a.lower, &a.upper)
        };
        checked(lower * factor, upper * factor)
    }
    pub fn integer_quotient(
        &mut self,
        numerator: &DyadicInt,
        denominator: &DyadicInt,
    ) -> Checked<DyadicInt> {
        self.charge()?;
        self.positive_denominator(denominator)?;
        Ok(DyadicInt::from_bigint(
            numerator.to_bigint() / denominator.to_bigint(),
        ))
    }
    pub fn upper_quotient(
        &mut self,
        numerator: &DyadicInt,
        denominator: &DyadicInt,
    ) -> Checked<f64> {
        self.charge()?;
        self.positive_denominator(denominator)?;
        let shift = usize::from(self.options.fractional_bits);
        check_bits(shifted_bits(numerator, shift))?;
        self.upper_f64(scaled_div_positive(numerator, shift, denominator, true))
    }
    fn positive_denominator(&self, lower: &DyadicInt) -> Checked<()> {
        if lower.sign() != Sign::Plus {
            return Err(Failure::DenominatorUnresolved {
                lower: DyadicBound::new(lower.clone(), -i32::from(self.options.fractional_bits)),
            });
        }
        Ok(())
    }
    pub fn upper_f64(&self, integer: DyadicInt) -> Checked<f64> {
        let exponent = -i32::from(self.options.fractional_bits);
        if let Some(bounds) = integer.outward_f64(exponent) {
            return Ok(bounds[1]);
        }
        let bound = DyadicBound::new(integer, exponent);
        outward_binary64(&ExactRatio::from_dyadic(&bound))
            .map(|bounds| bounds[1])
            .ok_or(Failure::UnrepresentableBound { bound })
    }
    fn rounded_big(
        &self,
        lower: &BigInt,
        upper: &BigInt,
        denominator: &BigInt,
    ) -> Checked<Interval> {
        check_bits(lower.bits().max(upper.bits()))?;
        checked(
            divide_floor_big(lower, denominator).into(),
            divide_ceil_big(upper, denominator).into(),
        )
    }
    pub(in crate::predicates::roots) fn check_unit_product_bits(
        &self,
        value: &Interval,
    ) -> Checked<()> {
        let shift = usize::from(self.options.fractional_bits);
        check_bits(shifted_bits(&value.lower, shift).max(shifted_bits(&value.upper, shift)))
    }
    /// Charge one finite certificate step in the same remaining work ledger.
    pub fn certificate_step(&mut self) -> Checked<()> {
        self.charge()
    }
    pub fn check_cancelled(&mut self) -> Checked<()> {
        if (self.cancelled)() {
            return Err(Failure::Cancelled);
        }
        Ok(())
    }
    pub fn charge(&mut self) -> Checked<()> {
        self.check_cancelled()?;
        if self.operations == self.options.max_operations {
            return Err(Failure::WorkLimit {
                completed: self.operations,
                limit: self.options.max_operations,
            });
        }
        self.operations += 1;
        Ok(())
    }
}

fn scalar_bounds(value: f64, fractional_bits: usize) -> Checked<Interval> {
    let parts = crate::predicates::binary64_parts(value, 0, 0)
        .map_err(|_| Failure::NonFiniteScalar { value })?;
    let magnitude = parts.significand;
    if magnitude == 0 {
        return Ok(Interval {
            lower: DyadicInt::ZERO,
            upper: DyadicInt::ZERO,
        });
    }
    let numerator_shift = usize::from(parts.shift) + fractional_bits;
    // Keep the original fixed-grid numerator limit even though we never build that numerator.
    check_bits(u64::from(magnitude.ilog2() + 1) + numerator_shift as u64)?;
    let signed = if parts.negative {
        -(magnitude as i64)
    } else {
        magnitude as i64
    };
    scalar_shifted(signed, magnitude, numerator_shift)
}

fn scalar_shifted(signed: i64, magnitude: u64, numerator_shift: usize) -> Checked<Interval> {
    if numerator_shift >= BINARY64_DENOMINATOR_SHIFT {
        let exact = DyadicInt::from(signed).shl_bits(numerator_shift - BINARY64_DENOMINATOR_SHIFT);
        return checked(exact.clone(), exact);
    }
    let shift = BINARY64_DENOMINATOR_SHIFT - numerator_shift;
    let lower = signed >> shift.min(63);
    let upper = lower + i64::from(shift > magnitude.trailing_zeros() as usize);
    checked(lower.into(), upper.into())
}

fn shifted_bits(value: &DyadicInt, shift: usize) -> u64 {
    if value.is_zero() {
        return 0;
    }
    value.bits().saturating_add(shift as u64)
}

fn checked(lower: DyadicInt, upper: DyadicInt) -> Checked<Interval> {
    check_bits(lower.bits().max(upper.bits()))?;
    Ok(Interval { lower, upper })
}

fn check_bits(actual: u64) -> Checked<()> {
    if actual > MAX_INTEGER_BITS {
        return Err(Failure::ArithmeticBits {
            actual,
            limit: MAX_INTEGER_BITS,
        });
    }
    Ok(())
}

const fn binomial_table() -> [[u64; BINOMIAL_SIDE]; BINOMIAL_SIDE] {
    // Choose(54,27) < 2^51, and each product numerator is bounded by a single
    // coefficient of the summed degree by Vandermonde's identity.
    let mut table = [[0; BINOMIAL_SIDE]; BINOMIAL_SIDE];
    table[0][0] = 1;
    let mut n = 1;
    while n < BINOMIAL_SIDE {
        table[n] = binomial_row(&table[n - 1], n);
        n += 1;
    }
    table
}

const fn binomial_row(prev: &[u64; BINOMIAL_SIDE], n: usize) -> [u64; BINOMIAL_SIDE] {
    let mut row = [0; BINOMIAL_SIDE];
    row[0] = 1;
    row[n] = 1;
    let mut k = 1;
    while k < n {
        row[k] = prev[k - 1] + prev[k];
        k += 1;
    }
    row
}

#[cfg(test)]
#[path = "bounded_dyadic_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "bounded_dyadic_scale_tests.rs"]
mod scale_tests;

#[cfg(test)]
#[path = "bounded_dyadic_endpoint_tests.rs"]
mod endpoint_tests;
