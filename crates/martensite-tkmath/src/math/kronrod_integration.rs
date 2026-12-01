//! Gauss-Kronrod integration, error estimates and adaptive interval splitting.
use super::{
    Function, Vector, kronrod_points_and_weights, ordered_gauss_points_and_weights,
    quadrature_tables::fill_kronrod_half_tables,
};
mod adaptive;
mod results;
mod rule;
struct Quadrature<'a> {
    gw: &'a [f64],
    kp: &'a [f64],
    kw: &'a [f64],
    half: usize,
}
/// Integration result and error estimates; `KronrodSingleIntegration::new(&mut f,0.0,1.0,15)`.
#[derive(Default)]
pub struct KronrodSingleIntegration {
    done: bool,
    value: f64,
    error: f64,
    absolute: f64,
    order: i32,
    iterations: i32,
    absolute_floor: f64,
}
impl<'a> Quadrature<'a> {
    fn with_order<R>(order: i32, f: impl FnOnce(&Quadrature<'_>) -> R) -> Option<R> {
        let half = ((order + 1) / 2) as usize;
        let gw_len = half / 2;
        if order <= 15 {
            let mut gw_buf = [0.0_f64; 4];
            let mut kp_buf = [0.0_f64; 8];
            let mut kw_buf = [0.0_f64; 8];
            if !fill_kronrod_half_tables(
                order,
                &mut gw_buf[..gw_len],
                &mut kp_buf[..half],
                &mut kw_buf[..half],
            ) {
                return None;
            }
            let q = Quadrature {
                gw: &gw_buf[..gw_len],
                kp: &kp_buf[..half],
                kw: &kw_buf[..half],
                half,
            };
            return Some(f(&q));
        }
        if order <= 123 {
            let mut gw_buf = [0.0_f64; 31];
            let mut kp_buf = [0.0_f64; 62];
            let mut kw_buf = [0.0_f64; 62];
            if !fill_kronrod_half_tables(
                order,
                &mut gw_buf[..gw_len],
                &mut kp_buf[..half],
                &mut kw_buf[..half],
            ) {
                return None;
            }
            let q = Quadrature {
                gw: &gw_buf[..gw_len],
                kp: &kp_buf[..half],
                kw: &kw_buf[..half],
                half,
            };
            return Some(f(&q));
        }
        let g_order = order / 2;
        let n = order as usize;
        let mut gp_buf = vec![0.0_f64; g_order as usize];
        let mut gw_buf = vec![0.0_f64; g_order as usize];
        let mut kp_buf = vec![0.0_f64; n];
        let mut kw_buf = vec![0.0_f64; n];
        {
            let mut gp = Vector::from_buffer(&mut gp_buf, 1, g_order).ok()?;
            let mut gw = Vector::from_buffer(&mut gw_buf, 1, g_order).ok()?;
            let mut kp = Vector::from_buffer(&mut kp_buf, 1, order).ok()?;
            let mut kw = Vector::from_buffer(&mut kw_buf, 1, order).ok()?;
            if !kronrod_points_and_weights(order, &mut kp, &mut kw)
                || !ordered_gauss_points_and_weights(g_order, &mut gp, &mut gw)
            {
                return None;
            }
        }
        let q = Quadrature {
            gw: &gw_buf[..gw_len],
            kp: &kp_buf[..half],
            kw: &kw_buf[..half],
            half,
        };
        Some(f(&q))
    }
    fn evaluate(
        &self,
        f: &mut impl Function,
        bounds: [f64; 2],
        value: &mut f64,
        error: &mut f64,
    ) -> bool {
        KronrodSingleIntegration::gk_rule_slices(
            f, bounds[0], bounds[1], self.gw, self.kp, self.kw, self.half, value, error,
        )
    }
}
impl KronrodSingleIntegration {
    /// Performs a single rule with odd point count; `KronrodSingleIntegration::new(&mut f,0.0,1.0,15)`.
    pub fn new(f: &mut impl Function, lower: f64, upper: f64, order: i32) -> Self {
        let mut result: Self = Self::default();
        result.perform(f, lower, upper, order);
        result
    }
    /// Runs the relative-error refinement; `KronrodSingleIntegration::with_tolerance(&mut f,0.0,1.0,15,1e-8,100)`.
    pub fn with_tolerance(
        f: &mut impl Function,
        lower: f64,
        upper: f64,
        order: i32,
        tolerance: f64,
        limit: i32,
    ) -> Self {
        let mut result: Self = Self::default();
        result.perform_with_tolerance(f, lower, upper, order, tolerance, limit);
        result
    }
    /// Reuses the result and rejects reversed or too-short intervals; `integral.perform(&mut f,0.0,1.0,15)`.
    pub fn perform(&mut self, f: &mut impl Function, lower: f64, upper: f64, order: i32) {
        self.iterations = 0;
        if order < 3 || upper - lower < 1e-9 {
            self.done = false;
            return;
        }
        self.order = if order % 2 == 0 { order + 1 } else { order };
        self.error = f64::MAX;
        let Some(ok) = Quadrature::with_order(self.order, |q| {
            q.evaluate(f, [lower, upper], &mut self.value, &mut self.error)
        }) else {
            self.done = false;
            return;
        };
        self.done = ok;
        if !self.done {
            return;
        }
        self.absolute = self.error;
        self.iterations += 1;
    }
    /// Also stops refining once the absolute error is at most `floor`, for an integral that
    /// cancels to round-off and so has no reachable relative error; 0 by default, which
    /// changes nothing; `integral.set_absolute_floor(1e-9)`.
    pub fn set_absolute_floor(&mut self, floor: f64) {
        self.absolute_floor = floor;
    }
    /// Refines the largest-error interval, preserving early returns; `integral.perform_with_tolerance(&mut f,0.0,1.0,15,1e-8,100)`.
    pub fn perform_with_tolerance(
        &mut self,
        f: &mut impl Function,
        lower: f64,
        upper: f64,
        order: i32,
        tolerance: f64,
        limit: i32,
    ) {
        self.iterations = 0;
        if order < 3 || tolerance <= 0.0 {
            self.done = false;
            return;
        }
        self.order = if order % 2 == 0 { order + 1 } else { order };
        if Quadrature::with_order(self.order, |q| {
            self.done = q.evaluate(f, [lower, upper], &mut self.value, &mut self.error);
            if !self.done {
                return;
            }
            self.absolute = self.error;
            if self.value.abs() > super::real_epsilon(1.0) {
                self.error /= self.value.abs();
            }
            self.iterations += 1;
            if self.error <= tolerance
                || self.absolute <= self.absolute_floor
                || self.iterations >= limit
            {
                return;
            }
            self.refine(f, q, [lower, upper], tolerance, limit);
        })
        .is_none()
        {
            self.done = false;
        }
    }
}
