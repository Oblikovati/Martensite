use super::{Matrix, Vector};
use crate::math::{Gauss, GaussLeastSquares, Svd};

#[path = "direction_small.rs"]
mod direction_small;

#[derive(Clone, Copy)]
pub(super) struct SearchInputs<'a, 'b> {
    pub(super) jacobian: &'a Matrix<'b>,
    pub(super) gradient: &'a Vector<'b>,
    pub(super) residual: &'a Vector<'b>,
    pub(super) inverse_lengths: &'a Vector<'b>,
}

pub(super) fn search(
    jacobian: &Matrix<'_>,
    gradient: &Vector<'_>,
    residual: &Vector<'_>,
    change: bool,
    inverse_lengths: &Vector<'_>,
    direction: &mut Vector<'_>,
) -> f64 {
    let inputs = SearchInputs {
        jacobian,
        gradient,
        residual,
        inverse_lengths,
    };
    search_with_inputs(inputs, change, direction)
}

fn search_with_inputs(
    inputs: SearchInputs<'_, '_>,
    mut change: bool,
    direction: &mut Vector<'_>,
) -> f64 {
    if !change {
        change = !newton_direction(inputs.jacobian, inputs.residual, direction);
    }
    limit_direction(direction, inputs.inverse_lengths);
    let mut slope: f64 = direction.dot_unchecked(inputs.gradient);
    if slope >= -1e-32 {
        change = true;
    }
    if change {
        set_steepest_descent(direction, inputs.gradient, &mut slope);
    }
    slope
}

fn set_steepest_descent(direction: &mut Vector<'_>, gradient: &Vector<'_>, slope: &mut f64) {
    for index in 1..=direction.length() {
        direction[index] = -gradient[index];
    }
    *slope = -gradient.norm2_unchecked();
}

fn newton_direction(
    jacobian: &Matrix<'_>,
    residual: &Vector<'_>,
    direction: &mut Vector<'_>,
) -> bool {
    if direction_small::try_newton_small(jacobian, residual, direction) {
        return true;
    }
    let negative: Vector<'_> = residual.multiplied(-1.0);
    if jacobian.col_number() == jacobian.row_number()
        && solve_square_gauss(jacobian, &negative, direction)
    {
        return true;
    }
    if jacobian.col_number() >= jacobian.row_number() {
        return solve_svd(jacobian, &negative, direction);
    }
    solve_least_squares(jacobian, &negative, direction)
}

fn solve_square_gauss(
    jacobian: &Matrix<'_>,
    negative: &Vector<'_>,
    direction: &mut Vector<'_>,
) -> bool {
    if direction.initialized(negative).is_err() {
        return false;
    }
    let Ok(gaussian) = Gauss::with_min_pivot(jacobian, 1e-9) else {
        return false;
    };
    gaussian.is_done() && gaussian.solve(direction).is_ok()
}

fn solve_least_squares(
    jacobian: &Matrix<'_>,
    negative: &Vector<'_>,
    direction: &mut Vector<'_>,
) -> bool {
    let Ok(least) = GaussLeastSquares::new(jacobian) else {
        return false;
    };
    least.is_done() && least.solve_into(negative, direction).is_ok()
}

fn solve_svd(jacobian: &Matrix<'_>, negative: &Vector<'_>, direction: &mut Vector<'_>) -> bool {
    let Ok(mut singular) = Svd::new(jacobian) else {
        return false;
    };
    singular.is_done() && singular.solve(negative, direction, 1e-6).is_ok()
}

fn limit_direction(direction: &mut Vector<'_>, inverse_lengths: &Vector<'_>) {
    let mut ratio: f64 = (direction[1] * inverse_lengths[1]).abs();
    for index in 2..=direction.length() {
        let candidate: f64 = (direction[index] * inverse_lengths[index]).abs();
        if ratio < candidate {
            ratio = candidate;
        }
    }
    if ratio > 1.0 {
        let _ = direction.divide(ratio);
    }
}

pub(super) fn constrained(
    jacobian: &Matrix<'_>,
    gradient: &Vector<'_>,
    residual: &Vector<'_>,
    constraints: &[bool],
    change: bool,
    inverse_lengths: &Vector<'_>,
    direction: &mut Vector<'_>,
) -> f64 {
    let inputs = SearchInputs {
        jacobian,
        gradient,
        residual,
        inverse_lengths,
    };
    constrained_with_inputs(inputs, constraints, change, direction)
}

fn constrained_with_inputs(
    inputs: SearchInputs<'_, '_>,
    constraints: &[bool],
    change: bool,
    direction: &mut Vector<'_>,
) -> f64 {
    let len = direction.length().max(0) as usize;
    if !constraints[..len].iter().any(|&c| c) {
        return search_with_inputs(inputs, change, direction);
    }
    if let Some(slope) =
        direction_small::try_constrained_2x1(inputs, constraints, change, direction)
    {
        return slope;
    }
    constrained_general(inputs, constraints, change, direction)
}

fn constrained_general(
    inputs: SearchInputs<'_, '_>,
    constraints: &[bool],
    change: bool,
    direction: &mut Vector<'_>,
) -> f64 {
    let free: Vec<i32> = (1..=direction.length())
        .filter(|index| !constraints[(*index - 1) as usize])
        .collect();
    if free.is_empty() {
        direction.init(0.0);
        return 0.0;
    }
    solve_reduced_free(inputs, &free, change, direction)
}

struct ReducedBuffers {
    reduced: Matrix<'static>,
    g: Vector<'static>,
    d: Vector<'static>,
    lengths: Vector<'static>,
}

fn solve_reduced_free(
    inputs: SearchInputs<'_, '_>,
    free: &[i32],
    change: bool,
    direction: &mut Vector<'_>,
) -> f64 {
    let dims = (
        inputs.jacobian.row_number(),
        free.len() as i32,
        direction.length(),
    );
    let Some(mut buf) = alloc_reduced(dims, inputs, direction, free) else {
        direction.init(0.0);
        return 0.0;
    };
    let sub = SearchInputs {
        jacobian: &buf.reduced,
        gradient: &buf.g,
        residual: inputs.residual,
        inverse_lengths: &buf.lengths,
    };
    let slope: f64 = search_with_inputs(sub, change, &mut buf.d);
    apply_reduced_direction(direction, inputs.gradient, &buf.d, free, change);
    slope
}

fn alloc_reduced(
    (rows, n, dir_len): (i32, i32, i32),
    inputs: SearchInputs<'_, '_>,
    direction: &Vector<'_>,
    free: &[i32],
) -> Option<ReducedBuffers> {
    let mut buf = ReducedBuffers {
        reduced: Matrix::with_bounds(1, rows, 1, n).ok()?,
        g: Vector::with_bounds(1, n).ok()?,
        d: Vector::with_bounds(1, n).ok()?,
        lengths: Vector::with_bounds(1, dir_len).ok()?,
    };
    fill_reduced(inputs, direction, free, &mut buf);
    Some(buf)
}

fn apply_reduced_direction(
    direction: &mut Vector<'_>,
    gradient: &Vector<'_>,
    d: &Vector<'_>,
    free: &[i32],
    change: bool,
) {
    direction.init(0.0);
    for (offset, &index) in free.iter().enumerate() {
        direction[index] = if change {
            -gradient[index]
        } else {
            d[offset as i32 + 1]
        };
    }
}

fn fill_reduced(
    inputs: SearchInputs<'_, '_>,
    direction: &Vector<'_>,
    free: &[i32],
    buf: &mut ReducedBuffers,
) {
    for (offset, &index) in free.iter().enumerate() {
        let col: i32 = offset as i32 + 1;
        buf.g[col] = inputs.gradient[index];
        buf.d[col] = direction[index];
        buf.lengths[col] = inputs.inverse_lengths[index];
        for row in 1..=inputs.jacobian.row_number() {
            buf.reduced[(row, col)] = inputs.jacobian[(row, index)];
        }
    }
}
