//! Divided-difference interpolation evaluated in Newton form.
use super::access::{non_negative, require_length};
use martensite_tkernel::standard::Failure;

const LAGRANGE: &str = "PLib::EvalLagrange";
const HERMITE: &str = "PLib::EvalCubicHermite";
const CUBIC: usize = 3;

/// Evaluates the Lagrange interpolant of Degree+1 points and its derivatives
/// (`plib::eval_lagrange`).
///
/// Returns 1 without touching `results` when two parameters are closer than
/// `RealSmall()`, otherwise 0. A negative request evaluates only the value;
/// `plib::eval_lagrange(0.5, 1, 1, 1, &[0.0, 1.0], &[0.0, 1.0], &mut out)?`.
pub fn eval_lagrange(
    parameter: f64,
    derivative_request: i32,
    degree: i32,
    dimension: i32,
    values: &[f64],
    parameters: &[f64],
    results: &mut [f64],
) -> Result<i32, Failure> {
    let order: usize = non_negative(LAGRANGE, "Degree", degree)?;
    let dim: usize = non_negative(LAGRANGE, "Dimension", dimension)?;
    let request: i32 = derivative_request.min(degree);
    require_length(LAGRANGE, "Values", values.len(), (order + 1) * dim)?;
    require_length(LAGRANGE, "Parameters", parameters.len(), order + 1)?;
    require_length(
        LAGRANGE,
        "Results",
        results.len(),
        result_length(request, dim),
    )?;
    let needed = (order + 1) * dim;
    let mut stack = [0.0_f64; 128];
    let mut heap = Vec::new();
    let divided: &mut [f64] = if needed <= stack.len() {
        stack[..needed].copy_from_slice(&values[..needed]);
        &mut stack[..needed]
    } else {
        heap.extend_from_slice(&values[..needed]);
        &mut heap
    };
    if !lagrange_differences(order, dim, parameters, divided) {
        return Ok(1);
    }
    newton_form(parameter, request, order, dim, divided, parameters, results);
    Ok(0)
}

// The value row is always written, so a negative request still needs Dimension slots.
fn result_length(request: i32, dim: usize) -> usize {
    (request.max(0) as usize + 1) * dim
}

fn lagrange_differences(order: usize, dim: usize, parameters: &[f64], divided: &mut [f64]) -> bool {
    for ii in (0..=order).rev() {
        for jj in (order - ii + 1..=order).rev() {
            let difference: f64 = parameters[jj] - parameters[jj + ii - order - 1];
            if difference.abs() < f64::MIN_POSITIVE {
                return false;
            }
            let inverse: f64 = 1.0e0 / difference;
            let index: usize = jj * dim;
            let (head, tail) = divided.split_at_mut(index);
            let prev = &head[index - dim..index];
            let curr = &mut tail[..dim];
            for (c, &p) in curr.iter_mut().zip(prev.iter()) {
                *c = (*c - p) * inverse;
            }
        }
    }
    true
}

/// Evaluates the cubic Hermite interpolant of two end values and end derivatives
/// (`plib::eval_cubic_hermite`); always returns 0.
///
/// Equal end parameters divide by zero;
/// `plib::eval_cubic_hermite(0.5, 1, 1, &[0.0, 1.0], &[1.0, 0.0], &[0.0, 1.0], &mut out)?`.
pub fn eval_cubic_hermite(
    parameter: f64,
    derivative_request: i32,
    dimension: i32,
    values: &[f64],
    derivatives: &[f64],
    parameters: &[f64],
    results: &mut [f64],
) -> Result<i32, Failure> {
    let dim: usize = non_negative(HERMITE, "Dimension", dimension)?;
    let request: i32 = derivative_request.min(CUBIC as i32);
    require_length(HERMITE, "Values", values.len(), 2 * dim)?;
    require_length(HERMITE, "Derivatives", derivatives.len(), 2 * dim)?;
    require_length(HERMITE, "Parameters", parameters.len(), 2)?;
    require_length(
        HERMITE,
        "Results",
        results.len(),
        result_length(request, dim),
    )?;
    let nodes: [f64; 4] = [parameters[0], parameters[0], parameters[1], parameters[1]];
    let inverse: f64 = 1.0e0 / (parameters[1] - parameters[0]);
    let needed = (CUBIC + 1) * dim;
    let mut stack = [0.0_f64; 128];
    let mut heap = Vec::new();
    let divided: &mut [f64] = if needed <= stack.len() {
        &mut stack[..needed]
    } else {
        heap.resize(needed, 0.0);
        &mut heap
    };
    for ii in 0..dim {
        divided[ii] = values[ii];
        divided[2 * dim + ii] = inverse * (values[dim + ii] - values[ii]);
        divided[dim + ii] = derivatives[ii];
        divided[3 * dim + ii] = derivatives[dim + ii];
    }
    hermite_differences(dim, inverse, divided);
    newton_form(parameter, request, CUBIC, dim, divided, &nodes, results);
    Ok(0)
}

// Stage 2 of the divided-difference table is seeded above; finish stages 2 and 3.
fn hermite_differences(dim: usize, inverse: f64, divided: &mut [f64]) {
    for ii in 1..=CUBIC {
        for jj in (ii + 1..=CUBIC).rev() {
            let index: usize = jj * dim;
            let (head, tail) = divided.split_at_mut(index);
            let prev = &head[index - dim..index];
            let curr = &mut tail[..dim];
            for (c, &p) in curr.iter_mut().zip(prev.iter()) {
                *c = (*c - p) * inverse;
            }
        }
    }
}

// P(t) = [t1]P + (t-t1)[t1,t2]P + ... evaluated with derivative rows by synthetic division.
fn newton_form(
    parameter: f64,
    request: i32,
    order: usize,
    dim: usize,
    divided: &[f64],
    nodes: &[f64],
    results: &mut [f64],
) {
    let request: usize = request.max(0) as usize;
    results[..dim].copy_from_slice(&divided[order * dim..(order + 1) * dim]);
    if request == 0 {
        let out = &mut results[..dim];
        for ii in (1..=order).rev() {
            let difference: f64 = parameter - nodes[ii - 1];
            let src = &divided[(ii - 1) * dim..ii * dim];
            for (r, &d) in out.iter_mut().zip(src.iter()) {
                *r = *r * difference + d;
            }
        }
        return;
    }
    results[dim..(request + 1) * dim].fill(0.0e0);
    for ii in (1..=order).rev() {
        let difference: f64 = parameter - nodes[ii - 1];
        for jj in (1..=request).rev() {
            let scale = jj as f64;
            let (head, tail) = results.split_at_mut(jj * dim);
            let prev = &head[(jj - 1) * dim..jj * dim];
            let curr = &mut tail[..dim];
            for (r, &p) in curr.iter_mut().zip(prev.iter()) {
                *r = *r * difference + p * scale;
            }
        }
        let src = &divided[(ii - 1) * dim..ii * dim];
        for (r, &d) in results[..dim].iter_mut().zip(src.iter()) {
            *r = *r * difference + d;
        }
    }
}
