// SPDX-License-Identifier: GPL-2.0-only
//! Operator trait implementations for `DyadicInt`.
use super::DyadicInt;
use num_bigint::Sign;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Shl, Sub, SubAssign};

impl Neg for DyadicInt {
    type Output = Self;

    fn neg(self) -> Self {
        match self {
            Self::Inline { len: 0, .. } => Self::ZERO,
            Self::Inline { neg, len, limbs } => Self::Inline {
                neg: !neg,
                len,
                limbs,
            },
            Self::Big(value) => Self::Big(Box::new(-*value)),
        }
    }
}

impl Neg for &DyadicInt {
    type Output = DyadicInt;

    fn neg(self) -> DyadicInt {
        match self {
            DyadicInt::Inline { len: 0, .. } => DyadicInt::ZERO,
            DyadicInt::Inline { neg, len, limbs } => DyadicInt::Inline {
                neg: !*neg,
                len: *len,
                limbs: *limbs,
            },
            DyadicInt::Big(value) => {
                debug_assert_ne!(value.sign(), Sign::NoSign);
                DyadicInt::Big(Box::new(-value.as_ref()))
            }
        }
    }
}

impl Add for DyadicInt {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        self.add_ref(&rhs)
    }
}

impl Add<&DyadicInt> for DyadicInt {
    type Output = Self;

    fn add(self, rhs: &DyadicInt) -> Self {
        self.add_ref(rhs)
    }
}

impl Add<DyadicInt> for &DyadicInt {
    type Output = DyadicInt;

    fn add(self, rhs: DyadicInt) -> DyadicInt {
        self.add_ref(&rhs)
    }
}

impl Add<&DyadicInt> for &DyadicInt {
    type Output = DyadicInt;

    fn add(self, rhs: &DyadicInt) -> DyadicInt {
        self.add_ref(rhs)
    }
}

impl Add<i32> for DyadicInt {
    type Output = Self;

    fn add(self, rhs: i32) -> Self {
        self.add_ref(&Self::from(rhs))
    }
}

impl Add<i32> for &DyadicInt {
    type Output = DyadicInt;

    fn add(self, rhs: i32) -> DyadicInt {
        self.add_ref(&DyadicInt::from(rhs))
    }
}

impl AddAssign for DyadicInt {
    fn add_assign(&mut self, rhs: Self) {
        *self = self.add_ref(&rhs);
    }
}

impl AddAssign<&DyadicInt> for DyadicInt {
    fn add_assign(&mut self, rhs: &DyadicInt) {
        *self = self.add_ref(rhs);
    }
}

impl AddAssign<i32> for DyadicInt {
    fn add_assign(&mut self, rhs: i32) {
        *self = self.add_ref(&Self::from(rhs));
    }
}

impl Sub for DyadicInt {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        self.sub_ref(&rhs)
    }
}

impl Sub<&DyadicInt> for DyadicInt {
    type Output = Self;

    fn sub(self, rhs: &DyadicInt) -> Self {
        self.sub_ref(rhs)
    }
}

impl Sub<DyadicInt> for &DyadicInt {
    type Output = DyadicInt;

    fn sub(self, rhs: DyadicInt) -> DyadicInt {
        self.sub_ref(&rhs)
    }
}

impl Sub<&DyadicInt> for &DyadicInt {
    type Output = DyadicInt;

    fn sub(self, rhs: &DyadicInt) -> DyadicInt {
        self.sub_ref(rhs)
    }
}

impl Sub<i32> for DyadicInt {
    type Output = Self;

    fn sub(self, rhs: i32) -> Self {
        self.sub_ref(&Self::from(rhs))
    }
}

impl Sub<i32> for &DyadicInt {
    type Output = DyadicInt;

    fn sub(self, rhs: i32) -> DyadicInt {
        self.sub_ref(&DyadicInt::from(rhs))
    }
}

impl SubAssign<i32> for DyadicInt {
    fn sub_assign(&mut self, rhs: i32) {
        *self = self.sub_ref(&Self::from(rhs));
    }
}

impl Mul for DyadicInt {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        self.mul_ref(&rhs)
    }
}

impl Mul<&DyadicInt> for DyadicInt {
    type Output = Self;

    fn mul(self, rhs: &DyadicInt) -> Self {
        self.mul_ref(rhs)
    }
}

impl Mul<DyadicInt> for &DyadicInt {
    type Output = DyadicInt;

    fn mul(self, rhs: DyadicInt) -> DyadicInt {
        self.mul_ref(&rhs)
    }
}

impl Mul<&DyadicInt> for &DyadicInt {
    type Output = DyadicInt;

    fn mul(self, rhs: &DyadicInt) -> DyadicInt {
        self.mul_ref(rhs)
    }
}

impl Mul<i32> for DyadicInt {
    type Output = Self;

    fn mul(self, rhs: i32) -> Self {
        self.mul_ref(&Self::from(rhs))
    }
}

impl Mul<i32> for &DyadicInt {
    type Output = DyadicInt;

    fn mul(self, rhs: i32) -> DyadicInt {
        self.mul_ref(&DyadicInt::from(rhs))
    }
}

impl Div<i32> for DyadicInt {
    type Output = Self;

    fn div(self, rhs: i32) -> Self {
        self.div_i32_trunc(rhs)
    }
}

impl Div<i32> for &DyadicInt {
    type Output = DyadicInt;

    fn div(self, rhs: i32) -> DyadicInt {
        self.div_i32_trunc(rhs)
    }
}

impl Shl<usize> for DyadicInt {
    type Output = Self;

    fn shl(self, rhs: usize) -> Self {
        self.shl_bits(rhs)
    }
}

impl Shl<usize> for &DyadicInt {
    type Output = DyadicInt;

    fn shl(self, rhs: usize) -> DyadicInt {
        self.shl_bits(rhs)
    }
}
