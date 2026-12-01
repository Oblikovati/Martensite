// SPDX-License-Identifier: GPL-2.0-only
use super::{DyadicBound, RootIsolationError, error::poll};
use num_bigint::{BigInt, Sign};

/// Ascending primitive integer coefficients; positive content reduction preserves signs.
#[derive(Clone, Debug)]
pub(super) struct IntegerPolynomial(pub Vec<BigInt>);
impl IntegerPolynomial {
    pub fn from_binary64(coefficients: &[f64], limit: u16) -> Result<Self, RootIsolationError> {
        let converted = integer_coefficients(coefficients)?;
        Self::from_integers(converted, limit)
    }
    pub fn from_integers(converted: Vec<BigInt>, limit: u16) -> Result<Self, RootIsolationError> {
        let supplied = converted.len();
        let mut polynomial = Self(converted);
        polynomial.reduce_content();
        if polynomial.0.is_empty() {
            return Err(RootIsolationError::ZeroPolynomial {
                coefficients: supplied,
            });
        }
        if polynomial.degree() > usize::from(limit) {
            return Err(RootIsolationError::Degree {
                actual: polynomial.degree(),
                limit,
            });
        }
        Ok(polynomial)
    }
    pub fn accept_zero(
        result: Result<Self, RootIsolationError>,
    ) -> Result<Self, RootIsolationError> {
        match result {
            Err(RootIsolationError::ZeroPolynomial { .. }) => Ok(Self(Vec::new())),
            other => other,
        }
    }
    pub fn degree(&self) -> usize {
        self.0.len().saturating_sub(1)
    }
    pub fn derivative(&self) -> Self {
        Self(
            self.0
                .iter()
                .enumerate()
                .skip(1)
                .map(|(power, coefficient)| coefficient * power)
                .collect(),
        )
    }
    pub fn sign_at(&self, point: &DyadicBound) -> Sign {
        let (numerator, denominator) = point.ratio();
        let mut value = BigInt::from(0);
        if denominator.bits() == 1 {
            for coefficient in self.0.iter().rev() {
                value *= &numerator;
                value += coefficient;
            }
            return value.sign();
        }
        if let Some(shift) = denominator.trailing_zeros()
            && denominator.bits() == shift + 1
        {
            let mut bit_shift = 0usize;
            for coefficient in self.0.iter().rev() {
                value *= &numerator;
                if coefficient.sign() != Sign::NoSign {
                    if bit_shift == 0 {
                        value += coefficient;
                    } else {
                        value += coefficient << bit_shift;
                    }
                }
                bit_shift += shift as usize;
            }
            return value.sign();
        }
        let mut power = BigInt::from(1);
        for coefficient in self.0.iter().rev() {
            value = value * &numerator + coefficient * &power;
            power *= &denominator;
        }
        value.sign()
    }
    pub fn endpoint_signs(&self, point: &DyadicBound) -> (bool, Sign) {
        let at = self.sign_at(point);
        if at == Sign::NoSign {
            return (true, self.derivative().right_sign(point));
        }
        (false, at)
    }
    pub fn right_sign(&self, point: &DyadicBound) -> Sign {
        let mut derivative = self.clone();
        while !derivative.0.is_empty() {
            let sign = derivative.sign_at(point);
            if sign != Sign::NoSign {
                return sign;
            }
            derivative = derivative.derivative();
        }
        Sign::NoSign
    }
    pub fn negative_remainder(
        &self,
        divisor: &Self,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<Self, RootIsolationError> {
        let mut remainder = self.clone();
        let mut steps = 0usize;
        while !remainder.0.is_empty() && remainder.degree() >= divisor.degree() {
            poll(cancelled)?;
            remainder.cancel_leading_term(divisor);
            while remainder
                .0
                .last()
                .is_some_and(|value| value.sign() == Sign::NoSign)
            {
                remainder.0.pop();
            }
            steps += 1;
            if steps >= 2 && !remainder.0.is_empty() && remainder.degree() >= divisor.degree() {
                remainder.reduce_content();
                steps = 0;
            }
        }
        remainder.reduce_content();
        Ok(remainder.negated())
    }
    pub fn negated(mut self) -> Self {
        for coefficient in &mut self.0 {
            let owned = std::mem::take(coefficient);
            *coefficient = -owned;
        }
        self
    }
    pub fn multiply(
        &self,
        other: &Self,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<Self, RootIsolationError> {
        if self.0.is_empty() || other.0.is_empty() {
            return Ok(Self(Vec::new()));
        }
        let mut product = vec![BigInt::from(0); self.0.len() + other.0.len() - 1];
        for (left_power, left) in self.0.iter().enumerate() {
            if left.sign() == Sign::NoSign {
                for _ in &other.0 {
                    poll(cancelled)?;
                }
                continue;
            }
            for (right_power, right) in other.0.iter().enumerate() {
                poll(cancelled)?;
                if right.sign() != Sign::NoSign {
                    product[left_power + right_power] += left * right;
                }
            }
        }
        let mut polynomial = Self(product);
        polynomial.reduce_content();
        Ok(polynomial)
    }
    fn cancel_leading_term(&mut self, divisor: &Self) {
        let deg = self.degree();
        let div_deg = divisor.degree();
        let offset = deg - div_deg;
        let leading = self.0[deg].clone();
        let divisor_leading = &divisor.0[div_deg];
        let g = super::certificate_arithmetic::positive_gcd_bigint(&leading, divisor_leading);
        let mut scale = positive(divisor_leading.clone());
        let mut factor = if divisor_leading.sign() == Sign::Minus {
            -leading
        } else {
            leading
        };
        if g.bits() > 1 {
            scale /= &g;
            factor /= &g;
        }
        self.0.pop();
        if scale.bits() > 1 {
            for coefficient in &mut self.0 {
                if coefficient.sign() != Sign::NoSign {
                    *coefficient *= &scale;
                }
            }
        }
        for (index, coefficient) in divisor.0[..div_deg].iter().enumerate() {
            if coefficient.sign() != Sign::NoSign {
                self.0[index + offset] -= &factor * coefficient;
            }
        }
    }
    fn reduce_content(&mut self) {
        while self
            .0
            .last()
            .is_some_and(|value| value.sign() == Sign::NoSign)
        {
            self.0.pop();
        }
        let content = super::certificate_arithmetic::iter_gcd_bigint(self.0.iter());
        if content.bits() <= 1 {
            return;
        }
        for coefficient in &mut self.0 {
            if coefficient.sign() != Sign::NoSign {
                *coefficient /= &content;
            }
        }
    }
}
fn positive(value: BigInt) -> BigInt {
    if value.sign() == Sign::Minus {
        return -value;
    }
    value
}

pub(super) fn integer_coefficients(
    coefficients: &[f64],
) -> Result<Vec<BigInt>, RootIsolationError> {
    coefficients
        .iter()
        .enumerate()
        .map(|(index, value)| {
            super::super::exact_coordinate(*value, index, 0).map_err(|_| {
                RootIsolationError::Coefficient {
                    index,
                    value: *value,
                }
            })
        })
        .collect()
}
