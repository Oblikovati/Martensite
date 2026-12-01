//! Horner evaluation of vector-valued polynomials and their derivatives.
//!
//! Dimensions 1..15 could use templated register-friendly copies and
//! larger dimensions to runtime loops. Both perform identical per-component
//! operations, so a single loop per derivative order reproduces them exactly.
//! The order-0 request deliberately takes the general branch, which starts from
//! `0 * U + c` rather than copying `c` (they differ for infinite or NaN `U`).
use super::access::{non_negative, require_length};
use martensite_tkernel::standard::Failure;

const EVAL: &str = "PLib::EvalPolynomial";
const NO_DERIVATIVE: &str = "PLib::NoDerivativeEvalPolynomial";

/// Evaluates c0 + c1 U + ... + cDegree U^Degree and derivatives up to the request
/// (`plib::eval_polynomial`).
///
/// Coefficients are stored degree by degree, Dimension values each; results hold
/// (DerivativeRequest+1)*Dimension values;
/// `plib::eval_polynomial(2.0, 1, 2, 1, &[1.0, 2.0, 3.0], &mut out)?`.
#[inline]
pub fn eval_polynomial(
    u: f64,
    derivative_request: i32,
    degree: i32,
    dimension: i32,
    polynomial_coeff: &[f64],
    results: &mut [f64],
) -> Result<(), Failure> {
    let request: usize = non_negative(EVAL, "DerivativeRequest", derivative_request)?;
    let degree: usize = non_negative(EVAL, "Degree", degree)?;
    let dim: usize = non_negative(EVAL, "Dimension", dimension)?;
    require_length(
        EVAL,
        "PolynomialCoeff",
        polynomial_coeff.len(),
        (degree + 1) * dim,
    )?;
    require_length(EVAL, "Results", results.len(), (request + 1) * dim)?;
    let coefficients: &[f64] = &polynomial_coeff[..(degree + 1) * dim];
    match request {
        1 => value_and_first(u, degree, dim, coefficients, results),
        2 => value_to_second(u, degree, dim, coefficients, results),
        _ => general_derivatives(u, request, degree, dim, coefficients, results),
    }
    Ok(())
}

/// Evaluates only the value, reading the top coefficient at `DegreeDimension`
/// (`plib::no_derivative_eval_polynomial`);
/// `plib::no_derivative_eval_polynomial(2.0, 2, 1, 2, &[1.0, 2.0, 3.0], &mut out)?`.
#[inline]
pub fn no_derivative_eval_polynomial(
    u: f64,
    degree: i32,
    dimension: i32,
    degree_dimension: i32,
    polynomial_coeff: &[f64],
    results: &mut [f64],
) -> Result<(), Failure> {
    let degree: usize = non_negative(NO_DERIVATIVE, "Degree", degree)?;
    let dim: usize = non_negative(NO_DERIVATIVE, "Dimension", dimension)?;
    let top: usize = non_negative(NO_DERIVATIVE, "DegreeDimension", degree_dimension)?;
    if dim == 0 {
        return Ok(());
    }
    // The pointer walks back Degree rows of Dimension values from `top`.
    if top < degree * dim {
        return Err(Failure::out_of_range(&format!(
            "{NO_DERIVATIVE}: DegreeDimension = {top}; expected >= Degree*Dimension = {}",
            degree * dim
        )));
    }
    require_length(
        NO_DERIVATIVE,
        "PolynomialCoeff",
        polynomial_coeff.len(),
        top + dim,
    )?;
    require_length(NO_DERIVATIVE, "Results", results.len(), dim)?;
    let coefficients: &[f64] = &polynomial_coeff[top - degree * dim..top + dim];
    value_only(u, degree, dim, coefficients, results);
    Ok(())
}

#[inline]
fn value_only_fixed<const D: usize>(
    u: f64,
    degree: usize,
    coefficients: &[f64],
    results: &mut [f64],
) {
    let mut val = [0.0_f64; D];
    val.copy_from_slice(&coefficients[degree * D..(degree + 1) * D]);
    for row in (0..degree).rev() {
        let row_c = &coefficients[row * D..(row + 1) * D];
        for i in 0..D {
            val[i] = val[i] * u + row_c[i];
        }
    }
    results[..D].copy_from_slice(&val);
}

#[inline]
fn value_only(u: f64, degree: usize, dim: usize, coefficients: &[f64], results: &mut [f64]) {
    match dim {
        1 => return value_only_fixed::<1>(u, degree, coefficients, results),
        2 => return value_only_fixed::<2>(u, degree, coefficients, results),
        3 => return value_only_fixed::<3>(u, degree, coefficients, results),
        4 => return value_only_fixed::<4>(u, degree, coefficients, results),
        _ => {}
    }
    let out = &mut results[..dim];
    out.copy_from_slice(&coefficients[degree * dim..]);
    for row in (0..degree).rev() {
        let row_c = &coefficients[row * dim..(row + 1) * dim];
        for (v, &c) in out.iter_mut().zip(row_c) {
            *v = *v * u + c;
        }
    }
}

#[inline]
fn value_and_first_fixed<const D: usize>(
    u: f64,
    degree: usize,
    coefficients: &[f64],
    results: &mut [f64],
) {
    let mut val = [0.0_f64; D];
    let mut d1 = [0.0_f64; D];
    val.copy_from_slice(&coefficients[degree * D..(degree + 1) * D]);
    for row in (0..degree).rev() {
        let row_c = &coefficients[row * D..(row + 1) * D];
        for i in 0..D {
            let prev = val[i];
            d1[i] = d1[i] * u + prev;
            val[i] = prev * u + row_c[i];
        }
    }
    results[..D].copy_from_slice(&val);
    results[D..2 * D].copy_from_slice(&d1);
}

#[inline]
fn value_and_first(u: f64, degree: usize, dim: usize, coefficients: &[f64], results: &mut [f64]) {
    match dim {
        1 => return value_and_first_fixed::<1>(u, degree, coefficients, results),
        2 => return value_and_first_fixed::<2>(u, degree, coefficients, results),
        3 => return value_and_first_fixed::<3>(u, degree, coefficients, results),
        4 => return value_and_first_fixed::<4>(u, degree, coefficients, results),
        _ => {}
    }
    let (value, rest) = results.split_at_mut(dim);
    let first = &mut rest[..dim];
    value.copy_from_slice(&coefficients[degree * dim..]);
    first.fill(0.0);
    for row in (0..degree).rev() {
        let row_c = &coefficients[row * dim..(row + 1) * dim];
        for ((v, d1), &c) in value.iter_mut().zip(first.iter_mut()).zip(row_c) {
            let previous: f64 = *v;
            *d1 = *d1 * u + previous;
            *v = previous * u + c;
        }
    }
}

#[inline]
fn value_to_second_fixed<const D: usize>(
    u: f64,
    degree: usize,
    coefficients: &[f64],
    results: &mut [f64],
) {
    let mut val = [0.0_f64; D];
    let mut d1 = [0.0_f64; D];
    let mut d2 = [0.0_f64; D];
    val.copy_from_slice(&coefficients[degree * D..(degree + 1) * D]);
    for row in (0..degree).rev() {
        let row_c = &coefficients[row * D..(row + 1) * D];
        for i in 0..D {
            let slope = d1[i];
            let prev = val[i];
            d2[i] = d2[i] * u + slope * 2.0;
            d1[i] = slope * u + prev;
            val[i] = prev * u + row_c[i];
        }
    }
    results[..D].copy_from_slice(&val);
    results[D..2 * D].copy_from_slice(&d1);
    results[2 * D..3 * D].copy_from_slice(&d2);
}

#[inline]
fn value_to_second(u: f64, degree: usize, dim: usize, coefficients: &[f64], results: &mut [f64]) {
    match dim {
        1 => return value_to_second_fixed::<1>(u, degree, coefficients, results),
        2 => return value_to_second_fixed::<2>(u, degree, coefficients, results),
        3 => return value_to_second_fixed::<3>(u, degree, coefficients, results),
        4 => return value_to_second_fixed::<4>(u, degree, coefficients, results),
        _ => {}
    }
    let (value, rest) = results.split_at_mut(dim);
    let (first, rest) = rest.split_at_mut(dim);
    let second = &mut rest[..dim];
    value.copy_from_slice(&coefficients[degree * dim..]);
    first.fill(0.0);
    second.fill(0.0);
    for row in (0..degree).rev() {
        let row_c = &coefficients[row * dim..(row + 1) * dim];
        for (((v, d1), d2), &c) in value
            .iter_mut()
            .zip(first.iter_mut())
            .zip(second.iter_mut())
            .zip(row_c)
        {
            let slope: f64 = *d1;
            let previous: f64 = *v;
            *d2 = *d2 * u + slope * 2.0;
            *d1 = slope * u + previous;
            *v = previous * u + c;
        }
    }
}

fn general_derivatives(
    u: f64,
    request: usize,
    degree: usize,
    dim: usize,
    coefficients: &[f64],
    results: &mut [f64],
) {
    let out = &mut results[..(request + 1) * dim];
    out.fill(0.0);
    for row in (0..=degree).rev() {
        for order in (1..=request).rev() {
            let scale = order as f64;
            let (prev_all, cur_all) = out.split_at_mut(order * dim);
            let prev = &prev_all[(order - 1) * dim..];
            let cur = &mut cur_all[..dim];
            for (c, &p) in cur.iter_mut().zip(prev) {
                *c = *c * u + p * scale;
            }
        }
        let row_c = &coefficients[row * dim..(row + 1) * dim];
        for (v, &c) in out[..dim].iter_mut().zip(row_c) {
            *v = *v * u + c;
        }
    }
}

/// Evaluates a bivariate polynomial by two EvalPolynomial passes (`plib::eval_poly_2var`).
///
/// Coefficients are ordered U fastest, then V; the result is the requested mixed
/// derivative, Dimension values;
/// `plib::eval_poly_2var(0.5, 0.25, 1, 0, 1, 1, 1, &coeffs, &mut out)?`.
#[allow(clippy::too_many_arguments)] // Mirrors the nine-argument signature.
pub fn eval_poly_2var(
    u: f64,
    v: f64,
    u_derivative_request: i32,
    v_derivative_request: i32,
    u_degree: i32,
    v_degree: i32,
    dimension: i32,
    polynomial_coeff: &[f64],
    results: &mut [f64],
) -> Result<(), Failure> {
    let name: &str = "PLib::EvalPoly2Var";
    let u_request: usize = non_negative(name, "UDerivativeRequest", u_derivative_request)?;
    let v_request: usize = non_negative(name, "VDerivativeRequest", v_derivative_request)?;
    let dim: usize = non_negative(name, "Dimension", dimension)?;
    let u_dim: usize = (non_negative(name, "VDegree", v_degree)? + 1) * dim;
    require_length(name, "Results", results.len(), dim)?;
    let mut curve: Vec<f64> = vec![0.0; u_dim * (u_request + 1)];
    let mut point: Vec<f64> = vec![0.0; dim * (v_request + 1)];
    let u_dim_i32: i32 = i32::try_from(u_dim).map_err(|_| too_wide(name, u_dim))?;
    eval_polynomial(
        u,
        u_derivative_request,
        u_degree,
        u_dim_i32,
        polynomial_coeff,
        &mut curve,
    )?;
    let slice: &[f64] = &curve[u_dim * u_request..];
    eval_polynomial(
        v,
        v_derivative_request,
        v_degree,
        dimension,
        slice,
        &mut point,
    )?;
    results[..dim].copy_from_slice(&point[dim * v_request..]);
    Ok(())
}

fn too_wide(name: &str, width: usize) -> Failure {
    Failure::out_of_range(&format!(
        "{name}: (VDegree+1)*Dimension = {width}; expected <= i32::MAX"
    ))
}
