// SPDX-License-Identifier: GPL-2.0-only
//! Stack-inline signed integer up to 320 bits (5 limbs), spilling to `BigInt` only above 320 bits.
use num_bigint::{BigInt, Sign};
use std::cmp::Ordering;

#[path = "dyadic_int_ops.rs"]
pub(in crate::predicates::roots) mod ops;
#[path = "dyadic_int_traits.rs"]
mod traits;
pub(in crate::predicates::roots) use ops::WideProduct;

pub(in crate::predicates::roots) const INLINE_LIMBS: usize = 5;
const INLINE_BITS: u64 = (INLINE_LIMBS * 64) as u64;
const MAX_FINITE_F64_BITS: u64 = 0x7fef_ffff_ffff_ffff;
const NORMAL_SIGNIFICAND: u64 = 1 << 52;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::predicates::roots) enum DyadicInt {
    Inline {
        neg: bool,
        len: u8,
        limbs: [u64; INLINE_LIMBS],
    },
    Big(Box<BigInt>),
}

impl Default for DyadicInt {
    fn default() -> Self {
        Self::ZERO
    }
}

impl DyadicInt {
    pub(in crate::predicates::roots) const ZERO: Self = Self::Inline {
        neg: false,
        len: 0,
        limbs: [0; INLINE_LIMBS],
    };

    pub(in crate::predicates::roots) const ONE: Self = Self::Inline {
        neg: false,
        len: 1,
        limbs: [1, 0, 0, 0, 0],
    };

    #[inline(always)]
    const fn inline_nonzero(neg: bool, len: u8, limbs: [u64; INLINE_LIMBS]) -> Self {
        debug_assert!(len > 0 && (len as usize) <= INLINE_LIMBS);
        Self::Inline { neg, len, limbs }
    }

    #[inline]
    pub(in crate::predicates::roots) fn inline_parts(&self) -> Option<(bool, &[u64])> {
        match self {
            Self::Inline { neg, len, limbs } => Some((*neg, &limbs[..usize::from(*len)])),
            Self::Big(_) => None,
        }
    }

    #[inline]
    pub(in crate::predicates::roots) fn from_parts(neg: bool, limbs: [u64; INLINE_LIMBS]) -> Self {
        let len = normalized_len(&limbs);
        let clean = [
            if len > 0 { limbs[0] } else { 0 },
            if len > 1 { limbs[1] } else { 0 },
            if len > 2 { limbs[2] } else { 0 },
            if len > 3 { limbs[3] } else { 0 },
            if len > 4 { limbs[4] } else { 0 },
        ];
        Self::Inline {
            neg: len > 0 && neg,
            len: len as u8,
            limbs: clean,
        }
    }

    #[inline]
    pub(in crate::predicates::roots) const fn from_u128_signed(neg: bool, value: u128) -> Self {
        if value == 0 {
            return Self::ZERO;
        }
        let (lo, hi) = (value as u64, (value >> 64) as u64);
        let len = 1 + (hi != 0) as u8;
        Self::Inline {
            neg,
            len,
            limbs: [lo, hi, 0, 0, 0],
        }
    }

    #[inline]
    pub(in crate::predicates::roots) fn from_wide_limbs(neg: bool, limbs: &[u64]) -> Self {
        let len = normalized_len(limbs);
        match len {
            0 => Self::ZERO,
            1 => Self::inline_nonzero(neg, 1, [limbs[0], 0, 0, 0, 0]),
            2 => Self::inline_nonzero(neg, 2, [limbs[0], limbs[1], 0, 0, 0]),
            3 => Self::inline_nonzero(neg, 3, [limbs[0], limbs[1], limbs[2], 0, 0]),
            4 => Self::inline_nonzero(neg, 4, [limbs[0], limbs[1], limbs[2], limbs[3], 0]),
            5 => Self::inline_nonzero(neg, 5, [limbs[0], limbs[1], limbs[2], limbs[3], limbs[4]]),
            _ => Self::Big(Box::new(bigint_from_u64_slice(neg, &limbs[..len]))),
        }
    }

    pub(in crate::predicates::roots) fn from_u32_slice_plus(digits: &[u32]) -> Self {
        debug_assert!(digits.len() <= INLINE_LIMBS * 2);
        let mut limbs = [0u64; INLINE_LIMBS];
        for (idx, chunk) in digits.chunks(2).enumerate() {
            let lo = u64::from(chunk[0]);
            let hi = chunk.get(1).copied().map_or(0, u64::from);
            limbs[idx] = lo | (hi << 32);
        }
        Self::from_parts(false, limbs)
    }

    pub(in crate::predicates::roots) fn from_bigint(value: BigInt) -> Self {
        let sign = value.sign();
        if sign == Sign::NoSign {
            return Self::ZERO;
        }
        if value.bits() > INLINE_BITS {
            return Self::Big(Box::new(value));
        }
        let mut limbs = [0u64; INLINE_LIMBS];
        for (idx, word) in value.magnitude().iter_u64_digits().enumerate() {
            limbs[idx] = word;
        }
        Self::from_parts(sign == Sign::Minus, limbs)
    }

    pub(in crate::predicates::roots) fn to_bigint(&self) -> BigInt {
        match self {
            Self::Big(value) => (**value).clone(),
            Self::Inline { len: 0, .. } => BigInt::from(0),
            Self::Inline { neg, len, limbs } => {
                bigint_from_u64_slice(*neg, &limbs[..usize::from(*len)])
            }
        }
    }

    pub(in crate::predicates::roots) fn into_bigint(self) -> BigInt {
        match self {
            Self::Big(value) => *value,
            other => other.to_bigint(),
        }
    }

    #[inline]
    pub(in crate::predicates::roots) fn is_zero(&self) -> bool {
        matches!(self, Self::Inline { len: 0, .. })
    }

    #[inline]
    pub(in crate::predicates::roots) fn is_inline(&self) -> bool {
        matches!(self, Self::Inline { .. })
    }

    #[inline]
    pub(in crate::predicates::roots) fn sign(&self) -> Sign {
        match self {
            Self::Inline { len: 0, .. } => Sign::NoSign,
            Self::Inline { neg: true, .. } => Sign::Minus,
            Self::Inline { neg: false, .. } => Sign::Plus,
            Self::Big(value) => value.sign(),
        }
    }

    #[inline]
    pub(in crate::predicates::roots) fn bits(&self) -> u64 {
        match self {
            Self::Inline { len: 0, .. } => 0,
            Self::Inline { len, limbs, .. } => {
                let top = usize::from(*len) - 1;
                (top as u64) * 64 + (64 - u64::from(limbs[top].leading_zeros()))
            }
            Self::Big(value) => value.bits(),
        }
    }

    pub(in crate::predicates::roots) fn trailing_zeros(&self) -> Option<u64> {
        match self {
            Self::Inline { len: 0, .. } => None,
            Self::Inline { len, limbs, .. } => inline_trailing_zeros(&limbs[..usize::from(*len)]),
            Self::Big(value) => value.trailing_zeros(),
        }
    }

    pub(in crate::predicates::roots) fn abs(&self) -> Self {
        match self {
            Self::Inline { len: 0, .. } => Self::ZERO,
            Self::Inline { len, limbs, .. } => Self::Inline {
                neg: false,
                len: *len,
                limbs: *limbs,
            },
            Self::Big(value) if value.sign() == Sign::Minus => Self::Big(Box::new(-value.as_ref())),
            Self::Big(_) => self.clone(),
        }
    }

    pub(in crate::predicates::roots) fn outward_f64(&self, exponent: i32) -> Option<[f64; 2]> {
        let (neg, slice) = self.inline_parts()?;
        if slice.is_empty() {
            return Some([0.0, 0.0]);
        }
        let exp = (self.bits() as i32 - 1) + exponent;
        if exp > 1023 {
            return None;
        }
        if exp < -1074 {
            return Some(subnormal_underflow_bounds(neg));
        }
        inline_f64_at_exponent(neg, slice, exponent, exp)
    }
}

#[inline]
pub(in crate::predicates::roots) fn normalized_len(limbs: &[u64]) -> usize {
    let mut len = limbs.len();
    while len > 0 && limbs[len - 1] == 0 {
        len -= 1;
    }
    len
}

fn inline_trailing_zeros(limbs: &[u64]) -> Option<u64> {
    for (idx, &word) in limbs.iter().enumerate() {
        if word != 0 {
            return Some((idx as u64) * 64 + u64::from(word.trailing_zeros()));
        }
    }
    None
}

fn bigint_from_u64_slice(neg: bool, limbs: &[u64]) -> BigInt {
    let mut digits = Vec::with_capacity(limbs.len() * 2);
    for &word in limbs {
        digits.push(word as u32);
        digits.push((word >> 32) as u32);
    }
    let sign = if neg { Sign::Minus } else { Sign::Plus };
    BigInt::from_slice(sign, &digits)
}

fn subnormal_underflow_bounds(neg: bool) -> [f64; 2] {
    if neg {
        [-f64::from_bits(1), -f64::from_bits(0)]
    } else {
        [f64::from_bits(0), f64::from_bits(1)]
    }
}

fn inline_f64_at_exponent(neg: bool, limbs: &[u64], exponent: i32, exp: i32) -> Option<[f64; 2]> {
    let shift = exponent + 52 - exp.max(-1022);
    let (significand, exact) = extract_significand(limbs, shift);
    let floor = if exp < -1022 {
        significand
    } else {
        (((exp + 1023) as u64) << 52) | (significand - NORMAL_SIGNIFICAND)
    };
    let ceiling = floor + u64::from(!exact);
    if ceiling > MAX_FINITE_F64_BITS {
        return None;
    }
    if neg {
        Some([-f64::from_bits(ceiling), -f64::from_bits(floor)])
    } else {
        Some([f64::from_bits(floor), f64::from_bits(ceiling)])
    }
}

fn extract_significand(limbs: &[u64], shift: i32) -> (u64, bool) {
    if shift >= 0 {
        return (limbs[0] << (shift as u32), true);
    }
    let rshift = (-shift) as u64;
    let word_idx = (rshift / 64) as usize;
    let bit_off = (rshift % 64) as u32;
    let lo = limbs[word_idx] >> bit_off;
    let hi = if bit_off > 0 && word_idx + 1 < limbs.len() {
        limbs[word_idx + 1] << (64 - bit_off)
    } else {
        0
    };
    let exact = inline_trailing_zeros(limbs).is_some_and(|tz| tz >= rshift);
    (lo | hi, exact)
}

#[inline]
pub(in crate::predicates::roots) fn cmp_slices(a: &[u64], b: &[u64]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    Ordering::Equal
}

impl Ord for DyadicInt {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.sign(), other.sign()) {
            (Sign::NoSign, Sign::NoSign) => Ordering::Equal,
            (Sign::Minus, Sign::NoSign | Sign::Plus) | (Sign::NoSign, Sign::Plus) => Ordering::Less,
            (Sign::Plus, Sign::NoSign | Sign::Minus) | (Sign::NoSign, Sign::Minus) => {
                Ordering::Greater
            }
            (Sign::Plus, Sign::Plus) => cmp_magnitude(self, other),
            (Sign::Minus, Sign::Minus) => cmp_magnitude(other, self),
        }
    }
}

#[inline]
fn cmp_magnitude(a: &DyadicInt, b: &DyadicInt) -> Ordering {
    match (a.inline_parts(), b.inline_parts()) {
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some((_, xa)), Some((_, xb))) => cmp_slices(xa, xb),
        (None, None) => a.to_bigint().magnitude().cmp(b.to_bigint().magnitude()),
    }
}

impl PartialOrd for DyadicInt {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<i64> for DyadicInt {
    fn from(value: i64) -> Self {
        if value == 0 {
            return Self::ZERO;
        }
        Self::Inline {
            neg: value < 0,
            len: 1,
            limbs: [value.unsigned_abs(), 0, 0, 0, 0],
        }
    }
}

impl From<u64> for DyadicInt {
    fn from(value: u64) -> Self {
        if value == 0 {
            return Self::ZERO;
        }
        Self::Inline {
            neg: false,
            len: 1,
            limbs: [value, 0, 0, 0, 0],
        }
    }
}

impl From<i32> for DyadicInt {
    fn from(value: i32) -> Self {
        Self::from(i64::from(value))
    }
}

impl From<u32> for DyadicInt {
    fn from(value: u32) -> Self {
        Self::from(u64::from(value))
    }
}

impl From<isize> for DyadicInt {
    fn from(value: isize) -> Self {
        Self::from(value as i64)
    }
}

impl From<usize> for DyadicInt {
    fn from(value: usize) -> Self {
        Self::from(value as u64)
    }
}

impl From<u128> for DyadicInt {
    #[inline]
    fn from(value: u128) -> Self {
        Self::from_u128_signed(false, value)
    }
}

impl From<i128> for DyadicInt {
    #[inline]
    fn from(value: i128) -> Self {
        Self::from_u128_signed(value < 0, value.unsigned_abs())
    }
}

impl From<BigInt> for DyadicInt {
    fn from(value: BigInt) -> Self {
        Self::from_bigint(value)
    }
}

impl From<&BigInt> for DyadicInt {
    fn from(value: &BigInt) -> Self {
        Self::from_bigint(value.clone())
    }
}

impl From<DyadicInt> for BigInt {
    fn from(value: DyadicInt) -> Self {
        value.into_bigint()
    }
}

impl From<&DyadicInt> for BigInt {
    fn from(value: &DyadicInt) -> Self {
        value.to_bigint()
    }
}

impl TryFrom<DyadicInt> for u32 {
    type Error = ();

    fn try_from(value: DyadicInt) -> Result<Self, Self::Error> {
        match value.inline_parts() {
            Some((_, [])) => Ok(0),
            Some((false, [word])) => u32::try_from(*word).map_err(|_| ()),
            _ => Err(()),
        }
    }
}
