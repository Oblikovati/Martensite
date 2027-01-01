// SPDX-License-Identifier: GPL-2.0-only
//! Fast inline limb arithmetic, 10-limb wide products, and single-pass `u64` fraction rounding.
use super::{DyadicInt, INLINE_LIMBS, cmp_slices, normalized_len};
use std::cmp::Ordering;

const WIDE_LIMBS: usize = INLINE_LIMBS * 2;
const INLINE_BITS: u64 = (INLINE_LIMBS * 64) as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::predicates::roots) struct WideProduct {
    neg: bool,
    len: u8,
    limbs: [u64; WIDE_LIMBS],
}

impl WideProduct {
    const ZERO: Self = Self {
        neg: false,
        len: 0,
        limbs: [0; WIDE_LIMBS],
    };

    #[inline]
    pub(in crate::predicates::roots) fn mul(a: &DyadicInt, b: &DyadicInt) -> Option<Self> {
        let ((na, xa), (nb, xb)) = (a.inline_parts()?, b.inline_parts()?);
        if xa.is_empty() || xb.is_empty() {
            return Some(Self::ZERO);
        }
        let max_len = xa.len() + xb.len();
        let limbs = schoolbook_dispatch(xa, xb);
        let len = normalized_len(&limbs[..max_len]);
        Some(Self {
            neg: len > 0 && (na ^ nb),
            len: len as u8,
            limbs,
        })
    }

    #[inline]
    pub(in crate::predicates::roots) fn from_inline(value: &DyadicInt) -> Option<Self> {
        let DyadicInt::Inline { neg, len, limbs: l } = *value else {
            return None;
        };
        let limbs = [l[0], l[1], l[2], l[3], l[4], 0, 0, 0, 0, 0];
        Some(Self { neg, len, limbs })
    }

    #[inline]
    pub(in crate::predicates::roots) fn shr_floor(&self, shift: usize) -> DyadicInt {
        self.shr_rounded(shift, self.neg)
    }

    #[inline]
    pub(in crate::predicates::roots) fn shr_ceil(&self, shift: usize) -> DyadicInt {
        self.shr_rounded(shift, !self.neg)
    }

    #[inline]
    fn shr_rounded(&self, shift: usize, round_away: bool) -> DyadicInt {
        let slen = usize::from(self.len);
        if slen == 0 {
            return DyadicInt::ZERO;
        }
        if (shift & 63) == 0 {
            return self.shr_exact_words(slen, shift >> 6, round_away);
        }
        let (quot, qlen, rem) = shr_wide_unaligned(&self.limbs[..slen], shift);
        finish_rounded_quotient(self.neg, &quot[..qlen], round_away && rem)
    }

    #[inline]
    fn shr_exact_words(&self, slen: usize, words: usize, round_away: bool) -> DyadicInt {
        if words >= slen {
            return DyadicInt::from_u128_signed(self.neg, u128::from(round_away));
        }
        let rem = round_away && any_nonzero_prefix(&self.limbs, words);
        finish_rounded_quotient(self.neg, &self.limbs[words..slen], rem)
    }

    #[inline]
    fn signed_rank(&self) -> i8 {
        match (self.len == 0, self.neg) {
            (true, _) => 0,
            (false, true) => -1,
            (false, false) => 1,
        }
    }
}

#[inline(always)]
fn any_nonzero_prefix(limbs: &[u64; WIDE_LIMBS], words: usize) -> bool {
    match words {
        0 => false,
        1 => limbs[0] != 0,
        2 => (limbs[0] | limbs[1]) != 0,
        3 => (limbs[0] | limbs[1] | limbs[2]) != 0,
        _ => limbs[..words].iter().any(|&w| w != 0),
    }
}

#[inline]
fn increment_wide_slice(neg: bool, src: &[u64]) -> DyadicInt {
    let mut buf = [0u64; WIDE_LIMBS + 1];
    let mut carry = 1u64;
    for (i, &word) in src.iter().enumerate() {
        let (next, over) = word.overflowing_add(carry);
        buf[i] = next;
        carry = u64::from(over);
    }
    buf[src.len()] = carry;
    DyadicInt::from_wide_limbs(neg, &buf[..src.len() + usize::from(carry != 0)])
}

impl Ord for WideProduct {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        let (ra, rb) = (self.signed_rank(), other.signed_rank());
        if ra != rb || ra == 0 {
            return ra.cmp(&rb);
        }
        let (sa, sb) = (
            &self.limbs[..usize::from(self.len)],
            &other.limbs[..usize::from(other.len)],
        );
        if self.neg {
            cmp_slices(sb, sa)
        } else {
            cmp_slices(sa, sb)
        }
    }
}

impl PartialOrd for WideProduct {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline(always)]
fn limb_at(s: &[u64], idx: usize) -> u64 {
    if idx < s.len() { s[idx] } else { 0 }
}

#[inline]
fn schoolbook_dispatch(a: &[u64], b: &[u64]) -> [u64; WIDE_LIMBS] {
    match (a, b) {
        (&[a0], &[b0]) => {
            let p = u128::from(a0) * u128::from(b0);
            [p as u64, (p >> 64) as u64, 0, 0, 0, 0, 0, 0, 0, 0]
        }
        _ if a.len() <= 2 && b.len() <= 2 => mul_2x2([a[0], limb_at(a, 1)], [b[0], limb_at(b, 1)]),
        _ if a.len() <= 3 && b.len() <= 3 => mul_3x3(
            [a[0], limb_at(a, 1), limb_at(a, 2)],
            [b[0], limb_at(b, 1), limb_at(b, 2)],
        ),
        _ => schoolbook_mul(a, b),
    }
}

#[inline]
fn mul_2x2(a: [u64; 2], b: [u64; 2]) -> [u64; WIDE_LIMBS] {
    let p00 = u128::from(a[0]) * u128::from(b[0]);
    let r1 = (p00 >> 64) + u128::from(a[0]) * u128::from(b[1]);
    let s1 = u128::from(r1 as u64) + u128::from(a[1]) * u128::from(b[0]);
    let s2 = (r1 >> 64) + (s1 >> 64) + u128::from(a[1]) * u128::from(b[1]);
    let mut out = [0u64; WIDE_LIMBS];
    [out[0], out[1], out[2], out[3]] = [p00 as u64, s1 as u64, s2 as u64, (s2 >> 64) as u64];
    out
}

#[inline(always)]
fn mul_add_3(prev: [u64; 3], av: u64, b: [u64; 3]) -> (u64, [u64; 3]) {
    let t0 = u128::from(prev[0]) + u128::from(av) * u128::from(b[0]);
    let t1 = u128::from(prev[1]) + (t0 >> 64) + u128::from(av) * u128::from(b[1]);
    let t2 = u128::from(prev[2]) + (t1 >> 64) + u128::from(av) * u128::from(b[2]);
    (t0 as u64, [t1 as u64, t2 as u64, (t2 >> 64) as u64])
}

#[inline]
fn mul_3x3(a: [u64; 3], b: [u64; 3]) -> [u64; WIDE_LIMBS] {
    let (c0, r) = mul_add_3([0, 0, 0], a[0], b);
    let (c1, r) = mul_add_3(r, a[1], b);
    let (c2, [c3, c4, c5]) = mul_add_3(r, a[2], b);
    [c0, c1, c2, c3, c4, c5, 0, 0, 0, 0]
}

fn schoolbook_mul(a: &[u64], b: &[u64]) -> [u64; WIDE_LIMBS] {
    let mut out = [0u64; WIDE_LIMBS];
    for (i, &av) in a.iter().enumerate() {
        accumulate_mul_row(&mut out[i..], av, b);
    }
    out
}

#[inline]
fn accumulate_mul_row(dst: &mut [u64], av: u64, b: &[u64]) {
    let mut carry = 0u64;
    for (j, &bv) in b.iter().enumerate() {
        let acc = u128::from(dst[j]) + u128::from(av) * u128::from(bv) + u128::from(carry);
        dst[j] = acc as u64;
        carry = (acc >> 64) as u64;
    }
    dst[b.len()] = carry;
}

fn shr_wide_unaligned(limbs: &[u64], shift: usize) -> ([u64; WIDE_LIMBS], usize, bool) {
    let mut out = [0u64; WIDE_LIMBS];
    let words = shift >> 6;
    if words >= limbs.len() {
        return (out, 0, true);
    }
    let bits = (shift & 63) as u32;
    let rem = limbs[..words].iter().any(|&w| w != 0) || (limbs[words] & ((1u64 << bits) - 1)) != 0;
    let qlen = shift_words_right(limbs, words, bits, &mut out);
    (out, qlen, rem)
}

#[inline]
fn shift_words_right(limbs: &[u64], words: usize, bits: u32, out: &mut [u64]) -> usize {
    debug_assert!(bits > 0 && bits < 64);
    let count = limbs.len() - words;
    for i in 0..count {
        let lo = limbs[words + i] >> bits;
        let hi = limbs.get(words + i + 1).map_or(0, |&w| w << (64 - bits));
        out[i] = lo | hi;
    }
    normalized_len(&out[..count])
}

impl DyadicInt {
    #[inline]
    pub(in crate::predicates::roots) fn add_ref(&self, rhs: &Self) -> Self {
        self.add_signed(rhs, false)
    }

    #[inline]
    pub(in crate::predicates::roots) fn sub_ref(&self, rhs: &Self) -> Self {
        self.add_signed(rhs, true)
    }

    #[inline]
    fn add_signed(&self, rhs: &Self, flip_rhs: bool) -> Self {
        let (Some((na, a_slice)), Some((nb, b_slice))) = (self.inline_parts(), rhs.inline_parts())
        else {
            return self.add_signed_big(rhs, flip_rhs);
        };
        if a_slice.is_empty() {
            return if flip_rhs { -rhs } else { rhs.clone() };
        }
        if b_slice.is_empty() {
            return self.clone();
        }
        let nb_eff = nb ^ flip_rhs;
        if na == nb_eff {
            return add_magnitudes(na, a_slice, b_slice);
        }
        sub_magnitudes(na, a_slice, nb_eff, b_slice)
    }

    #[cold]
    fn add_signed_big(&self, rhs: &Self, flip_rhs: bool) -> Self {
        let (a, b) = (self.to_bigint(), rhs.to_bigint());
        Self::from_bigint(if flip_rhs { a - b } else { a + b })
    }

    #[inline]
    pub(in crate::predicates::roots) fn mul_ref(&self, rhs: &Self) -> Self {
        if let Some(wide) = WideProduct::mul(self, rhs) {
            return Self::from_wide_limbs(wide.neg, &wide.limbs[..usize::from(wide.len)]);
        }
        Self::from_bigint(self.to_bigint() * rhs.to_bigint())
    }

    #[inline]
    pub(in crate::predicates::roots) fn mul_div_u64_rounded(
        &self,
        num: u64,
        den: u64,
        ceil: bool,
    ) -> Option<Self> {
        let (neg, slice) = self.inline_parts().filter(|_| den != 0)?;
        if slice.is_empty() || num == 0 {
            return Some(Self::ZERO);
        }
        if num == den {
            return Some(self.clone());
        }
        Some(mul_div_slice_rounded(neg, slice, num, den, ceil))
    }

    #[inline]
    pub(in crate::predicates::roots) fn shl_bits(&self, shift: usize) -> Self {
        if self.is_zero() || shift == 0 {
            return self.clone();
        }
        if self.bits().saturating_add(shift as u64) <= INLINE_BITS
            && let Some((neg, slice)) = self.inline_parts()
        {
            return Self::from_parts(neg, shl_inline(slice, shift));
        }
        Self::from_bigint(self.to_bigint() << shift)
    }

    #[inline]
    pub(in crate::predicates::roots) fn shr_floor(&self, shift: usize) -> Self {
        if let Some(wide) = WideProduct::from_inline(self) {
            return wide.shr_floor(shift);
        }
        Self::from_bigint(self.to_bigint() >> shift)
    }

    #[inline]
    pub(in crate::predicates::roots) fn shr_ceil(&self, shift: usize) -> Self {
        if let Some(wide) = WideProduct::from_inline(self) {
            return wide.shr_ceil(shift);
        }
        let big = self.to_bigint();
        let mut ceil = &big >> shift;
        if big.trailing_zeros().is_some_and(|z| z < shift as u64) {
            ceil += 1;
        }
        Self::from_bigint(ceil)
    }

    pub(in crate::predicates::roots) fn div_i32_trunc(&self, divisor: i32) -> Self {
        if self.is_zero() {
            return Self::ZERO;
        }
        let Some((neg, slice)) = self.inline_parts().filter(|_| divisor != 0) else {
            return Self::from_bigint(self.to_bigint() / divisor);
        };
        let (quot, qlen, _) = div_slice_u64(slice, u64::from(divisor.unsigned_abs()));
        Self::from_wide_limbs(neg ^ (divisor < 0), &quot[..qlen])
    }
}

#[inline]
fn add_magnitudes(neg: bool, a: &[u64], b: &[u64]) -> DyadicInt {
    let max_len = a.len().max(b.len());
    let mut out = [0u64; INLINE_LIMBS + 1];
    let mut carry = 0u64;
    for (i, slot) in out.iter_mut().enumerate().take(max_len) {
        let sum = u128::from(limb_at(a, i)) + u128::from(limb_at(b, i)) + u128::from(carry);
        *slot = sum as u64;
        carry = (sum >> 64) as u64;
    }
    out[max_len] = carry;
    DyadicInt::from_wide_limbs(neg, &out[..max_len + usize::from(carry != 0)])
}

#[inline]
fn sub_magnitudes(na: bool, a: &[u64], nb: bool, b: &[u64]) -> DyadicInt {
    match cmp_slices(a, b) {
        Ordering::Equal => DyadicInt::ZERO,
        Ordering::Greater => DyadicInt::from_parts(na, sub_larger(a, b)),
        Ordering::Less => DyadicInt::from_parts(nb, sub_larger(b, a)),
    }
}

#[inline]
fn sub_larger(larger: &[u64], smaller: &[u64]) -> [u64; INLINE_LIMBS] {
    let mut out = [0u64; INLINE_LIMBS];
    let mut borrow = 0u64;
    for i in 0..larger.len() {
        let av = u128::from(larger[i]);
        let bv = u128::from(limb_at(smaller, i)) + u128::from(borrow);
        out[i] = av.wrapping_sub(bv) as u64;
        borrow = u64::from(av < bv);
    }
    out
}

#[inline]
fn mul_div_slice_rounded(neg: bool, slice: &[u64], num: u64, den: u64, ceil: bool) -> DyadicInt {
    let round_up = ceil != neg;
    if slice.len() <= 2
        && let Some(fast) = try_mul_div_u128(neg, slice, num, den, round_up)
    {
        return fast;
    }
    let (prod, plen) = mul_slice_u64(slice, num);
    if plen == 3 {
        let (q, rem) = div_3_limbs([prod[0], prod[1], prod[2]], den);
        return finish_rounded_quotient(neg, &q, rem && round_up);
    }
    let (quot, qlen, rem) = div_slice_u64(&prod[..plen], den);
    finish_rounded_quotient(neg, &quot[..qlen], rem && round_up)
}

#[inline]
fn finish_rounded_quotient(neg: bool, quot: &[u64], increment: bool) -> DyadicInt {
    if increment {
        return increment_wide_slice(neg, quot);
    }
    DyadicInt::from_wide_limbs(neg, quot)
}

#[inline]
fn try_mul_div_u128(neg: bool, s: &[u64], num: u64, den: u64, round_up: bool) -> Option<DyadicInt> {
    let val = u128::from(s[0]) | (u128::from(limb_at(s, 1)) << 64);
    let (prod, d) = (val.checked_mul(u128::from(num))?, u128::from(den));
    let (q, rem) = (prod / d, (prod % d) != 0);
    let rounded = q.checked_add(u128::from(rem && round_up))?;
    Some(DyadicInt::from_u128_signed(neg, rounded))
}

#[inline]
fn div_3_limbs(p: [u64; 3], den: u64) -> ([u64; 3], bool) {
    if den == 1 {
        return (p, false);
    }
    let d = u128::from(den);
    let (q2, r2) = (p[2] / den, u128::from(p[2] % den));
    let cur1 = (r2 << 64) | u128::from(p[1]);
    let (q1, r1) = ((cur1 / d) as u64, cur1 % d);
    let cur0 = (r1 << 64) | u128::from(p[0]);
    ([(cur0 / d) as u64, q1, q2], (cur0 % d) != 0)
}

#[inline(always)]
fn copy_inline_limbs(dst: &mut [u64], src: &[u64]) {
    for i in 0..(INLINE_LIMBS + 1) {
        if i < src.len() {
            dst[i] = src[i];
        }
    }
}

#[inline]
fn mul_slice_u64(limbs: &[u64], factor: u64) -> ([u64; INLINE_LIMBS + 1], usize) {
    let mut out = [0u64; INLINE_LIMBS + 1];
    if factor == 1 {
        copy_inline_limbs(&mut out, limbs);
        return (out, limbs.len());
    }
    let mut carry = 0u64;
    for (i, &word) in limbs.iter().enumerate() {
        let acc = u128::from(word) * u128::from(factor) + u128::from(carry);
        out[i] = acc as u64;
        carry = (acc >> 64) as u64;
    }
    out[limbs.len()] = carry;
    (out, limbs.len() + usize::from(carry != 0))
}

fn div_slice_u64(limbs: &[u64], denominator: u64) -> ([u64; INLINE_LIMBS + 1], usize, bool) {
    let mut quot = [0u64; INLINE_LIMBS + 1];
    if denominator == 1 {
        copy_inline_limbs(&mut quot, limbs);
        return (quot, limbs.len(), false);
    }
    if denominator.is_power_of_two() {
        let bits = denominator.trailing_zeros();
        let rem = (limbs[0] & (denominator - 1)) != 0;
        let qlen = shift_words_right(limbs, 0, bits, &mut quot);
        return (quot, qlen, rem);
    }
    let rem = div_slice_general(limbs, denominator, &mut quot);
    (quot, normalized_len(&quot[..limbs.len()]), rem != 0)
}

fn div_slice_general(limbs: &[u64], denominator: u64, quot: &mut [u64]) -> u128 {
    let (den, mut rem) = (u128::from(denominator), 0u128);
    for i in (0..limbs.len()).rev() {
        let cur = (rem << 64) | u128::from(limbs[i]);
        (quot[i], rem) = ((cur / den) as u64, cur % den);
    }
    rem
}

#[inline]
fn shl_inline(limbs: &[u64], shift: usize) -> [u64; INLINE_LIMBS] {
    let mut out = [0u64; INLINE_LIMBS];
    let (words, bits) = (shift >> 6, (shift & 63) as u32);
    if bits == 0 {
        copy_inline_limbs(&mut out[words..], limbs);
        return out;
    }
    let mut carry = 0u64;
    for (i, &word) in limbs.iter().enumerate() {
        out[words + i] = (word << bits) | carry;
        carry = word >> (64 - bits);
    }
    if carry != 0 {
        out[words + limbs.len()] = carry;
    }
    out
}
