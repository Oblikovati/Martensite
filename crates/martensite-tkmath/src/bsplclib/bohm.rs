//! Bohm's algorithm: the value and derivatives of one span in place.
//!
//! The dimension-1 branch divides by the knot difference, while every other
//! dimension multiplies by its reciprocal; both variants are kept because they round
//! differently (and differ in the sign of zero for coincident knots).
use crate::plib::access::{non_negative, require_length};
use martensite_tkernel::standard::Failure;

const BOHM: &str = "BSplCLib::Bohm";

/// Replaces the Degree+1 local poles by the value and the first `n` derivatives at
/// `u` (`bsplclib::bohm`); `knots` holds the 2*Degree knots around the span;
/// `bsplclib::bohm(0.5, 2, 2, &knots, 3, &mut poles)?`.
pub fn bohm(
    u: f64,
    degree: i32,
    n: i32,
    knots: &[f64],
    dimension: i32,
    poles: &mut [f64],
) -> Result<(), Failure> {
    let deg: usize = non_negative(BOHM, "Degree", degree)?;
    let dim: usize = non_negative(BOHM, "Dimension", dimension)?;
    require_length(BOHM, "Knots", knots.len(), 2 * deg)?;
    require_length(BOHM, "Poles", poles.len(), (deg + 1) * dim)?;
    derivative_poles(deg, knots, dim, poles);
    taylor_values(u, deg, knots, dim, poles);
    scale_by_degrees(degree.min(n), degree, dim, poles);
    Ok(())
}

// First phase, independent of U: divided differences of the poles.
fn derivative_poles(deg: usize, knots: &[f64], dim: usize, poles: &mut [f64]) {
    match dim {
        1 => derivative_poles_dim1(deg, knots, poles),
        2 => derivative_poles_fixed::<2>(deg, knots, poles),
        3 => derivative_poles_fixed::<3>(deg, knots, poles),
        4 => derivative_poles_fixed::<4>(deg, knots, poles),
        _ => derivative_poles_general(deg, knots, dim, poles),
    }
}

fn derivative_poles_dim1(deg: usize, knots: &[f64], poles: &mut [f64]) {
    for i in 0..deg {
        for j in (i..deg).rev() {
            let (right, left): (f64, f64) = (knots[deg - i + j], knots[j]);
            poles[j + 1] -= poles[j];
            poles[j + 1] = if right == left {
                0.0
            } else {
                poles[j + 1] / (right - left)
            };
        }
    }
}

#[inline]
fn derivative_poles_fixed<const D: usize>(deg: usize, knots: &[f64], poles: &mut [f64]) {
    for i in 0..deg {
        for j in (i..deg).rev() {
            let (right, left): (f64, f64) = (knots[deg - i + j], knots[j]);
            let coef: f64 = if right == left {
                0.0
            } else {
                1. / (right - left)
            };
            let (left_slice, right_slice) = poles.split_at_mut((j + 1) * D);
            let prev = &left_slice[j * D..];
            let curr = &mut right_slice[..D];
            for k in 0..D {
                curr[k] = (curr[k] - prev[k]) * coef;
            }
        }
    }
}

fn derivative_poles_general(deg: usize, knots: &[f64], dim: usize, poles: &mut [f64]) {
    for i in 0..deg {
        for j in (i..deg).rev() {
            let (right, left): (f64, f64) = (knots[deg - i + j], knots[j]);
            let coef: f64 = if right == left {
                0.0
            } else {
                1. / (right - left)
            };
            let (left_slice, right_slice) = poles.split_at_mut((j + 1) * dim);
            let prev = &left_slice[j * dim..];
            let curr = &mut right_slice[..dim];
            for (c, &p) in curr.iter_mut().zip(prev) {
                *c = (*c - p) * coef;
            }
        }
    }
}

// Second phase, dependent on U: nested multiplication towards the value.
fn taylor_values(u: f64, deg: usize, knots: &[f64], dim: usize, poles: &mut [f64]) {
    match dim {
        1 => taylor_values_fixed::<1>(u, deg, knots, poles),
        2 => taylor_values_fixed::<2>(u, deg, knots, poles),
        3 => taylor_values_fixed::<3>(u, deg, knots, poles),
        4 => taylor_values_fixed::<4>(u, deg, knots, poles),
        _ => {
            for (i, knot) in knots.iter().enumerate().take(deg) {
                let coef: f64 = u - knot;
                for j in (0..=i).rev() {
                    let (left_slice, right_slice) = poles.split_at_mut((j + 1) * dim);
                    let curr = &mut left_slice[j * dim..];
                    let next = &right_slice[..dim];
                    for (c, &n) in curr.iter_mut().zip(next) {
                        *c += coef * n;
                    }
                }
            }
        }
    }
}

#[inline]
fn taylor_values_fixed<const D: usize>(u: f64, deg: usize, knots: &[f64], poles: &mut [f64]) {
    for (i, knot) in knots.iter().enumerate().take(deg) {
        let coef: f64 = u - knot;
        for j in (0..=i).rev() {
            let (left_slice, right_slice) = poles.split_at_mut((j + 1) * D);
            let curr = &mut left_slice[j * D..];
            let next = &right_slice[..D];
            for k in 0..D {
                curr[k] += coef * next[k];
            }
        }
    }
}

// Multiplies derivative i by Degree!/(Degree-i)!.
fn scale_by_degrees(min: i32, degree: i32, dim: usize, poles: &mut [f64]) {
    let mut coef: f64 = f64::from(degree);
    let mut dmi: i32 = degree;
    for i in 1..=min.max(0) as usize {
        for value in &mut poles[i * dim..(i + 1) * dim] {
            *value *= coef;
        }
        dmi -= 1;
        coef *= f64::from(dmi);
    }
}
