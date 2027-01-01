//! Stack-only 0-ULP 1x1, 2x2, and 2x1 Newton/least-squares solvers for `FunctionSetRoot` (#741).
use super::super::{Matrix, Vector};
use super::SearchInputs;

const GAUSS_PIVOT_MIN: f64 = 1e-9;
const LEAST_SQUARES_PIVOT_MIN: f64 = 1e-20;

#[inline]
pub(super) fn try_newton_small(
    jacobian: &Matrix<'_>,
    residual: &Vector<'_>,
    direction: &mut Vector<'_>,
) -> bool {
    match (jacobian.row_number(), jacobian.col_number()) {
        (1, 1) => solve_1x1(jacobian, residual, direction),
        (2, 2) => solve_2x2(jacobian, residual, direction),
        _ => false,
    }
}

#[inline]
fn solve_1x1(jacobian: &Matrix<'_>, residual: &Vector<'_>, direction: &mut Vector<'_>) -> bool {
    if residual.size() != 1 || direction.size() != 1 {
        return false;
    }
    let (Some(&a11), Ok(&r0)) = (jacobian.cells().first(), residual.at(0)) else {
        return false;
    };
    if !a11.is_finite() || !r0.is_finite() || a11.abs() <= GAUSS_PIVOT_MIN {
        return false;
    }
    let Ok(slot) = direction.change_at(0) else {
        return false;
    };
    *slot = (-r0) / a11;
    true
}

#[inline]
fn solve_2x2(jacobian: &Matrix<'_>, residual: &Vector<'_>, direction: &mut Vector<'_>) -> bool {
    let Some((a, r)) = extract_2x2(jacobian, residual, direction.size()) else {
        return false;
    };
    let Some(lu) = lu_decompose_2x2(a) else {
        return false;
    };
    let [x0, x1] = lu_backsolve_2x2(lu, r);
    let Ok(d0) = direction.change_at(0) else {
        return false;
    };
    *d0 = x0;
    let Ok(d1) = direction.change_at(1) else {
        return false;
    };
    *d1 = x1;
    true
}

#[inline]
fn extract_2x2(
    jacobian: &Matrix<'_>,
    residual: &Vector<'_>,
    dir_size: usize,
) -> Option<([f64; 4], [f64; 2])> {
    if residual.size() != 2 || dir_size != 2 {
        return None;
    }
    let a = *jacobian.cells().first_chunk::<4>()?;
    let r = [*residual.at(0).ok()?, *residual.at(1).ok()?];
    (a.iter().all(|v| v.is_finite()) && r.iter().all(|v| v.is_finite())).then_some((a, r))
}

#[inline]
fn row_scale_2(x: f64, y: f64) -> Option<f64> {
    let mut big = 0.0;
    if x.abs() > big {
        big = x.abs();
    }
    if y.abs() > big {
        big = y.abs();
    }
    (big > GAUSS_PIVOT_MIN).then_some(1.0 / big)
}

#[inline]
fn lu_decompose_2x2([a11, a12, a21, a22]: [f64; 4]) -> Option<([f64; 4], bool)> {
    let (vv1, vv2) = (row_scale_2(a11, a12)?, row_scale_2(a21, a22)?);
    let swap = vv2 * a21.abs() >= vv1 * a11.abs();
    let (lu11, lu12, mut lu21, mut lu22) = if swap {
        (a21, a22, a11, a12)
    } else {
        (a11, a12, a21, a22)
    };
    if lu11.abs() <= GAUSS_PIVOT_MIN {
        return None;
    }
    lu21 *= 1.0 / lu11;
    lu22 -= lu21 * lu12;
    (lu22.abs() > GAUSS_PIVOT_MIN).then_some(([lu11, lu12, lu21, lu22], swap))
}

#[inline]
fn lu_backsolve_2x2(
    ([lu11, lu12, lu21, lu22], swap): ([f64; 4], bool),
    [r0, r1]: [f64; 2],
) -> [f64; 2] {
    let (mut b1, mut b2) = (-r0, -r1);
    if swap {
        (b1, b2) = (b2, b1);
    }
    if b1 != 0.0 {
        b2 -= lu21 * b1;
    }
    b2 /= lu22;
    b1 = (b1 - lu12 * b2) / lu11;
    [b1, b2]
}

#[inline]
pub(super) fn try_constrained_2x1(
    inputs: SearchInputs<'_, '_>,
    constraints: &[bool],
    change: bool,
    direction: &mut Vector<'_>,
) -> Option<f64> {
    if !valid_2x1_layout(inputs, constraints, direction) {
        return None;
    }
    let idx: i32 = if !constraints[0] { 1 } else { 2 };
    let a = [inputs.jacobian[(1, idx)], inputs.jacobian[(2, idx)]];
    let r = [inputs.residual[1], inputs.residual[2]];
    let scalars = (
        inputs.gradient[idx],
        inputs.inverse_lengths[idx],
        direction[idx],
    );
    let (d1, slope) = solve_2x1_step(a, r, scalars, change)?;
    direction[1] = 0.0;
    direction[2] = 0.0;
    direction[idx] = if change { -scalars.0 } else { d1 };
    Some(slope)
}

#[inline]
fn valid_2x1_layout(
    inputs: SearchInputs<'_, '_>,
    constraints: &[bool],
    direction: &Vector<'_>,
) -> bool {
    let j_ok = inputs.jacobian.row_number() == 2
        && inputs.jacobian.col_number() == 2
        && inputs.jacobian.lower_row() == 1
        && inputs.jacobian.lower_col() == 1;
    let v_ok = direction.length() == 2
        && direction.lower() == 1
        && inputs.gradient.lower() == 1
        && inputs.gradient.length() >= 2
        && inputs.residual.lower() == 1
        && inputs.residual.length() == 2
        && inputs.inverse_lengths.lower() == 1
        && inputs.inverse_lengths.length() >= 2;
    j_ok && v_ok && constraints.len() >= 2 && constraints[0] != constraints[1]
}

#[inline]
fn solve_2x1_step(
    [a1, a2]: [f64; 2],
    [r1, r2]: [f64; 2],
    (g1, inv_len, d_prev): (f64, f64, f64),
    mut local_change: bool,
) -> Option<(f64, f64)> {
    if ![a1, a2, r1, r2, g1, inv_len, d_prev]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    let mut d1 = d_prev;
    if !local_change {
        let ata = a1 * a1 + a2 * a2;
        if !ata.is_finite() {
            return None;
        }
        d1 = least_squares_1d([a1, a2], [r1, r2], ata, d_prev, &mut local_change);
    }
    Some(finish_2x1(d1, g1, inv_len, local_change))
}

#[inline]
fn least_squares_1d(
    [a1, a2]: [f64; 2],
    [r1, r2]: [f64; 2],
    ata: f64,
    d_prev: f64,
    local_change: &mut bool,
) -> f64 {
    if ata <= LEAST_SQUARES_PIVOT_MIN {
        *local_change = true;
        return d_prev;
    }
    let mut sum = 0.0;
    sum += a1 * (-r1);
    sum += a2 * (-r2);
    sum / ata
}

#[inline]
fn finish_2x1(mut d1: f64, g1: f64, inv_len: f64, mut local_change: bool) -> (f64, f64) {
    let ratio = (d1 * inv_len).abs();
    if ratio > 1.0 {
        d1 /= ratio;
    }
    let mut slope = 0.0 + d1 * g1;
    if slope >= -1e-32 {
        local_change = true;
    }
    if local_change {
        d1 = -g1;
        slope = -(0.0 + g1 * g1);
    }
    (d1, slope)
}
