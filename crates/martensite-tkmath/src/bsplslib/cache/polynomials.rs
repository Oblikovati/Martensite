//! Evaluation of the cached bivariate polynomial and its derivatives.
use super::{eval_polynomial, no_derivative_eval_polynomial, rational_derivative};
use martensite_tkernel::standard::Failure;

impl super::CacheState {
    /// Derivatives up to (`[u, v]` orders) at normalized parameters, row by row along
    /// the max-degree direction, `(min order + 1)` points per row (rational ones
    /// converted to Cartesian derivatives); non-rational rows skip derivatives the
    /// D1/D2 layouts never read; `cache.evaluate_polynomials(0.0, 0.0, [1, 1], &mut out)?`.
    pub(super) fn evaluate_polynomials(
        &self,
        local_u: f64,
        local_v: f64,
        orders: [i32; 2],
        result: &mut [f64; 36],
    ) -> Result<(), Failure> {
        let transient_len: usize = self.transient_length(orders);
        let params = (local_u, local_v);
        if transient_len <= 48 {
            let mut small_buf: [f64; 48] = [0.0; 48];
            return self.eval_poly_transient(
                params,
                orders,
                &mut small_buf[..transient_len],
                result,
            );
        }
        self.evaluate_polynomials_wide(params, orders, transient_len, result)
    }

    fn transient_length(&self, orders: [i32; 2]) -> usize {
        let dimension: usize = if self.is_rational { 4 } else { 3 };
        let cols: usize = self.poles_weights.nb_columns();
        let (max_deriv, min_deriv) = if self.u_is_max() {
            (orders[0], orders[1])
        } else {
            (orders[1], orders[0])
        };
        ((max_deriv as usize + 1) * cols).max((min_deriv as usize + 1) * dimension)
    }

    fn evaluate_polynomials_wide(
        &self,
        params: (f64, f64),
        orders: [i32; 2],
        transient_len: usize,
        result: &mut [f64; 36],
    ) -> Result<(), Failure> {
        if transient_len <= 320 {
            let mut stack_buf: [f64; 320] = [0.0; 320];
            return self.eval_poly_transient(
                params,
                orders,
                &mut stack_buf[..transient_len],
                result,
            );
        }
        let mut heap_buf: Vec<f64> = vec![0.0; transient_len];
        self.eval_poly_transient(params, orders, &mut heap_buf, result)
    }

    fn eval_poly_transient(
        &self,
        (local_u, local_v): (f64, f64),
        orders: [i32; 2],
        transient: &mut [f64],
        result: &mut [f64; 36],
    ) -> Result<(), Failure> {
        let is_max_u: bool = self.u_is_max();
        let params = if is_max_u {
            (local_v, local_u)
        } else {
            (local_u, local_v)
        };
        let derivs = if is_max_u {
            (orders[1], orders[0])
        } else {
            (orders[0], orders[1])
        };
        self.eval_poly_rows(params, derivs, transient, result)?;
        self.finish_rational_poly(orders, is_max_u, result)
    }

    fn eval_poly_rows(
        &self,
        (min_param, max_param): (f64, f64),
        (min_deriv, max_deriv): (i32, i32),
        transient: &mut [f64],
        result: &mut [f64; 36],
    ) -> Result<(), Failure> {
        let dim: i32 = if self.is_rational { 4 } else { 3 };
        let cols: i32 = self.poles_weights.nb_columns() as i32;
        let (min_deg, max_deg) = self.degrees();
        let coeffs = self.poles_weights.as_slice();
        eval_polynomial(max_param, max_deriv, max_deg, cols, coeffs, transient)?;
        eval_polynomial(
            min_param,
            min_deriv,
            min_deg,
            dim,
            transient,
            &mut result[..],
        )?;
        if max_deriv > 0 {
            self.eval_higher_poly_rows(min_param, (min_deriv, max_deriv), transient, result)?;
        }
        Ok(())
    }

    fn eval_higher_poly_rows(
        &self,
        min_param: f64,
        (min_deriv, max_deriv): (i32, i32),
        transient: &[f64],
        result: &mut [f64; 36],
    ) -> Result<(), Failure> {
        let dim: usize = if self.is_rational { 4 } else { 3 };
        let cols: usize = self.poles_weights.nb_columns();
        let (min_deg, _) = self.degrees();
        let stride: usize = (min_deriv as usize + 1) * dim;
        let order: i32 = if self.is_rational {
            min_deriv
        } else {
            min_deriv.min(1)
        };
        let out1 = &mut result[stride..];
        eval_polynomial(
            min_param,
            order,
            min_deg,
            dim as i32,
            &transient[cols..],
            out1,
        )?;
        if max_deriv > 1 {
            let out2 = &mut result[2 * stride..];
            self.third_row(min_param, min_deriv, min_deg, &transient[2 * cols..], out2)?;
        }
        Ok(())
    }

    fn finish_rational_poly(
        &self,
        [u_deriv_max, v_deriv_max]: [i32; 2],
        is_max_u: bool,
        result: &mut [f64; 36],
    ) -> Result<(), Failure> {
        if !self.is_rational {
            return Ok(());
        }
        // Rows are laid out along the max-degree direction; RationalDerivative is told so.
        let size: usize = ((u_deriv_max + 1) * (v_deriv_max + 1) * 3) as usize;
        let mut rational: [f64; 36] = [0.0; 36];
        let (n, m) = if is_max_u {
            (u_deriv_max, v_deriv_max)
        } else {
            (v_deriv_max, u_deriv_max)
        };
        rational_derivative(n, m, n, m, &result[..], &mut rational[..size], true)?;
        result[..size].copy_from_slice(&rational[..size]);
        Ok(())
    }

    // Row 2: the value only for non-rational layouts, the full row otherwise.
    fn third_row(
        &self,
        min_param: f64,
        min_deriv: i32,
        min_degree: i32,
        coefficients: &[f64],
        row: &mut [f64],
    ) -> Result<(), Failure> {
        let dimension: i32 = if self.is_rational { 4 } else { 3 };
        let order: i32 = if self.is_rational { min_deriv } else { 0 };
        if order == 0 {
            return no_derivative_eval_polynomial(
                min_param,
                min_degree,
                dimension,
                min_degree * dimension,
                coefficients,
                row,
            );
        }
        eval_polynomial(min_param, order, min_degree, dimension, coefficients, row)
    }
}
