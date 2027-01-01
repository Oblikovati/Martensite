// SPDX-License-Identifier: GPL-2.0-only
//! Outward-rounded 1D binary64 Bernstein polynomial algebra for conservative lower bounds.
use super::super::interval::{Range, positive};

const MAX_PRODUCT_DEGREE: usize = 54;
const MAX_COEFFS: usize = MAX_PRODUCT_DEGREE + 1;
const BINOMIAL_SIDE: usize = MAX_PRODUCT_DEGREE + 1;
static BINOMIALS: [[u64; BINOMIAL_SIDE]; BINOMIAL_SIDE] = binomial_table();

#[derive(Clone, Copy)]
pub(super) struct Poly1d {
    len: usize,
    coeffs: [Range; MAX_COEFFS],
}

impl Poly1d {
    #[inline]
    pub(super) fn empty() -> Self {
        Self {
            len: 0,
            coeffs: [Range::point(0.); MAX_COEFFS],
        }
    }

    #[inline]
    pub(super) fn constant(len: usize, value: Range) -> Self {
        debug_assert!(len <= MAX_COEFFS);
        Self {
            len,
            coeffs: [value; MAX_COEFFS],
        }
    }

    #[inline]
    pub(super) fn push(&mut self, value: Range) {
        self.coeffs[self.len] = value;
        self.len += 1;
    }

    #[inline]
    pub(super) fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub(super) fn as_slice(&self) -> &[Range] {
        &self.coeffs[..self.len]
    }
}

pub(super) fn bernstein_product(a: &[Range], b: &[Range]) -> Option<Poly1d> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let total = (a.len() - 1) + (b.len() - 1);
    if total > MAX_PRODUCT_DEGREE {
        return None;
    }
    let mut out = Poly1d::empty();
    for k in 0..=total {
        out.push(product_coeff(a, b, k)?);
    }
    Some(out)
}

#[inline]
fn product_coeff(a: &[Range], b: &[Range], k: usize) -> Option<Range> {
    let (m, n) = (a.len() - 1, b.len() - 1);
    let start = k.saturating_sub(n);
    let end = k.min(m);
    let mut sum = weighted_term(a[start], b[k - start], (m, start), (n, k - start));
    for i in (start + 1)..=end {
        sum = sum.sum(weighted_term(a[i], b[k - i], (m, i), (n, k - i)));
    }
    let coeff = sum.divide(Range::point(BINOMIALS[m + n][k] as f64));
    coeff.finite().then_some(coeff)
}

#[inline]
fn weighted_term(ai: Range, bj: Range, (m, i): (usize, usize), (n, j): (usize, usize)) -> Range {
    let weight = (BINOMIALS[m][i] * BINOMIALS[n][j]) as f64;
    ai.product(bj).scale_nonneg(weight)
}

pub(super) fn elevate_1d(a: &[Range], extra_degree: usize) -> Option<Poly1d> {
    if a.is_empty() {
        return None;
    }
    let total = (a.len() - 1) + extra_degree;
    if total > MAX_PRODUCT_DEGREE {
        return None;
    }
    let mut out = Poly1d::empty();
    for k in 0..=total {
        out.push(elevate_coeff(a, extra_degree, k)?);
    }
    Some(out)
}

#[inline]
fn elevate_coeff(a: &[Range], n: usize, k: usize) -> Option<Range> {
    let m = a.len() - 1;
    let start = k.saturating_sub(n);
    let end = k.min(m);
    let w0 = (BINOMIALS[m][start] * BINOMIALS[n][k - start]) as f64;
    let mut sum = a[start].scale_nonneg(w0);
    for (i, &ai) in a.iter().enumerate().take(end + 1).skip(start + 1) {
        let w = (BINOMIALS[m][i] * BINOMIALS[n][k - i]) as f64;
        sum = sum.sum(ai.scale_nonneg(w));
    }
    let coeff = sum.divide(Range::point(BINOMIALS[m + n][k] as f64));
    coeff.finite().then_some(coeff)
}

pub(super) fn derivative_1d(poles: &[Range]) -> Poly1d {
    if poles.len() <= 1 {
        return Poly1d::constant(1, Range::point(0.));
    }
    let degree = (poles.len() - 1) as f64;
    let mut out = Poly1d::empty();
    for pair in poles.windows(2) {
        out.push(pair[1].difference(pair[0]).scale_nonneg(degree));
    }
    out
}

#[inline]
pub(super) fn scale_1d(poles: &[Range], factor: Range) -> Poly1d {
    let mut out = Poly1d::empty();
    if factor.0[0] == factor.0[1] {
        let s = factor.0[0];
        for &pole in poles {
            out.push(pole.scale(s));
        }
        return out;
    }
    for &pole in poles {
        out.push(pole.product(factor));
    }
    out
}

#[inline]
pub(super) fn sum_1d(a: &[Range], b: &[Range]) -> Option<Poly1d> {
    if a.len() != b.len() {
        return None;
    }
    let mut out = Poly1d::empty();
    for (&x, &y) in a.iter().zip(b) {
        out.push(x.sum(y));
    }
    Some(out)
}

#[inline]
pub(super) fn diff_1d(a: &[Range], b: &[Range]) -> Option<Poly1d> {
    if a.len() != b.len() {
        return None;
    }
    let mut out = Poly1d::empty();
    for (&x, &y) in a.iter().zip(b) {
        out.push(x.difference(y));
    }
    Some(out)
}

pub(super) fn dot_1d(a: &[Poly1d; 2], b: &[Poly1d; 2]) -> Option<Poly1d> {
    let x = bernstein_product(a[0].as_slice(), b[0].as_slice())?;
    let y = bernstein_product(a[1].as_slice(), b[1].as_slice())?;
    sum_1d(x.as_slice(), y.as_slice())
}

pub(super) fn linear_pair(
    base: &[Poly1d; 2],
    delta: &[Poly1d; 2],
    factor: Range,
) -> Option<[Poly1d; 2]> {
    let x = scale_1d(delta[0].as_slice(), factor);
    let y = scale_1d(delta[1].as_slice(), factor);
    Some([
        sum_1d(base[0].as_slice(), x.as_slice())?,
        sum_1d(base[1].as_slice(), y.as_slice())?,
    ])
}

pub(super) fn tangent_numerator(
    position: &[Range],
    weights: &[Range],
    weight_prime: &[Range],
) -> Option<Poly1d> {
    let prime = derivative_1d(position);
    let numerator = bernstein_product(prime.as_slice(), weights)?;
    let correction = bernstein_product(position, weight_prime)?;
    diff_1d(numerator.as_slice(), correction.as_slice())
}

pub(super) fn ratio_lower(numerator: &[Range], denominator: &[Range]) -> Option<f64> {
    if numerator.is_empty() || numerator.len() != denominator.len() {
        return None;
    }
    let mut lower = f64::INFINITY;
    for (&num, &den) in numerator.iter().zip(denominator) {
        lower = lower.min(coeff_ratio_lower(num, den)?);
    }
    positive(lower).then_some(lower)
}

#[inline]
fn coeff_ratio_lower(num: Range, den: Range) -> Option<f64> {
    if !num.finite() || !den.finite() || den.0[0] <= 0. {
        return None;
    }
    let quotient = num.divide(den);
    quotient.finite().then_some(quotient.0[0])
}

const fn binomial_table() -> [[u64; BINOMIAL_SIDE]; BINOMIAL_SIDE] {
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
