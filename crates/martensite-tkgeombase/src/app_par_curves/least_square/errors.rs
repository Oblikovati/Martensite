//! `LeastSquare::Error` and `ErrorGradient`: the squared distances of
//! the fitted points to the curves and their derivative along the parameters.
use super::LeastSquare;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::math::Vector;

/// `(F, MaxE3d, MaxE2d)`: the sum of the squared distances and the largest 3D and
/// 2D distances.
pub type FitErrors = (f64, f64, f64);

impl LeastSquare {
    /// `Error(F, MaxE3d, MaxE2d)`: stores each squared distance for Distance();
    /// not-done failure before a successful Perform; `fit.error()?`.
    pub fn error(&mut self) -> Result<FitErrors, Failure> {
        self.errors(None)
    }

    /// `ErrorGradient(Grad, F, MaxE3d, MaxE2d)`: also writes into `grad(i)` the
    /// derivative of the squared distances of point i along its parameter (zeroing
    /// `grad` first); `fit.error_gradient(&mut grad)?`.
    pub fn error_gradient(&mut self, grad: &mut Vector<'_>) -> Result<FitErrors, Failure> {
        grad.init(0.);
        self.errors(Some(grad))
    }

    fn errors(&mut self, mut grad: Option<&mut Vector<'_>>) -> Result<FitErrors, Failure> {
        self.check_done(if grad.is_some() {
            "ErrorGradient"
        } else {
            "Error"
        })?;
        let (mut f, mut max3d, mut max2d): (f64, f64, f64) = (0., 0., 0.);
        let total_curves = self.nb_p + self.nb_p2d;
        let total_cols = self.nb_p * 3 + self.nb_p2d * 2;
        let with_grad = grad.is_some();
        if self.first_p > self.last_p || total_curves <= 0 {
            return Ok((0., 0., 0.));
        }
        let _ = self.myindex.value(self.first_p)?;
        let _ = self.myindex.value(self.last_p)?;
        let _ = self.mypoints.value(self.first_p, 1)?;
        let _ = self.mypoints.value(self.last_p, total_cols)?;
        let _ = self.the_error.value(self.first_p, 1)?;
        let _ = self.the_error.value(self.last_p, total_curves)?;
        if let Some(grad) = grad.as_deref() {
            let _ = grad.value(self.first_p)?;
            let _ = grad.value(self.last_p)?;
        }
        let (a_row_lo, a_col_lo, a_stride) =
            (self.a.lower_row(), self.a.lower_col(), self.a.col_size());
        let (da_row_lo, da_col_lo, da_stride) =
            (self.da.lower_row(), self.da.lower_col(), self.da.col_size());
        let (p_row_lo, p_col_lo, p_stride) = (
            self.mypoles.lower_row(),
            self.mypoles.lower_col(),
            self.mypoles.col_size(),
        );
        let (pt_row_lo, pt_col_lo, pt_stride) = (
            self.mypoints.lower_row(),
            self.mypoints.lower_col(),
            self.mypoints.col_size(),
        );
        let a_cells = self.a.cells();
        let da_cells = self.da.cells();
        let poles_cells = self.mypoles.cells();
        let points_cells = self.mypoints.cells();
        let idx_lo = self.myindex.lower();
        let idx_slice = self.myindex.as_slice();
        let span_len = (self.deg + 1) as usize;
        let mut i2: i32 = 1;
        for k in 1..=total_curves {
            let width: usize = if k <= self.nb_p { 3 } else { 2 };
            let col_p = (i2 - p_col_lo) as usize;
            let col_pt = (i2 - pt_col_lo) as usize;
            for i in self.first_p..=self.last_p {
                let indexdeb: i32 = idx_slice[(i - idx_lo) as usize] + 1;
                let a_off = ((i - a_row_lo) as usize) * a_stride + (indexdeb - a_col_lo) as usize;
                let a_span = &a_cells[a_off..a_off + span_len];
                let p_base = ((indexdeb - p_row_lo) as usize) * p_stride + col_p;
                let pt_off = ((i - pt_row_lo) as usize) * pt_stride + col_pt;
                let (fi, gr) = if width == 3 {
                    let (mut v0, mut v1, mut v2) = (0.0, 0.0, 0.0);
                    let (mut d0, mut d1, mut d2) = (0.0, 0.0, 0.0);
                    if with_grad {
                        let da_off = ((i - da_row_lo) as usize) * da_stride
                            + (indexdeb - da_col_lo) as usize;
                        let da_span = &da_cells[da_off..da_off + span_len];
                        for s in 0..span_len {
                            let aij = a_span[s];
                            let daij = da_span[s];
                            let row = p_base + s * p_stride;
                            let p0 = poles_cells[row];
                            let p1 = poles_cells[row + 1];
                            let p2 = poles_cells[row + 2];
                            v0 += aij * p0;
                            v1 += aij * p1;
                            v2 += aij * p2;
                            d0 += daij * p0;
                            d1 += daij * p1;
                            d2 += daij * p2;
                        }
                    } else {
                        for s in 0..span_len {
                            let aij = a_span[s];
                            let row = p_base + s * p_stride;
                            v0 += aij * poles_cells[row];
                            v1 += aij * poles_cells[row + 1];
                            v2 += aij * poles_cells[row + 2];
                        }
                    }
                    let o0 = v0 - points_cells[pt_off];
                    let o1 = v1 - points_cells[pt_off + 1];
                    let o2 = v2 - points_cells[pt_off + 2];
                    let fi = o0 * o0 + o1 * o1 + o2 * o2;
                    let gr = if with_grad {
                        2.0 * (d0 * o0 + d1 * o1) + 2.0 * d2 * o2
                    } else {
                        0.0
                    };
                    (fi, gr)
                } else {
                    let (mut v0, mut v1) = (0.0, 0.0);
                    let (mut d0, mut d1) = (0.0, 0.0);
                    if with_grad {
                        let da_off = ((i - da_row_lo) as usize) * da_stride
                            + (indexdeb - da_col_lo) as usize;
                        let da_span = &da_cells[da_off..da_off + span_len];
                        for s in 0..span_len {
                            let aij = a_span[s];
                            let daij = da_span[s];
                            let row = p_base + s * p_stride;
                            let p0 = poles_cells[row];
                            let p1 = poles_cells[row + 1];
                            v0 += aij * p0;
                            v1 += aij * p1;
                            d0 += daij * p0;
                            d1 += daij * p1;
                        }
                    } else {
                        for s in 0..span_len {
                            let aij = a_span[s];
                            let row = p_base + s * p_stride;
                            v0 += aij * poles_cells[row];
                            v1 += aij * poles_cells[row + 1];
                        }
                    }
                    let o0 = v0 - points_cells[pt_off];
                    let o1 = v1 - points_cells[pt_off + 1];
                    let fi = o0 * o0 + o1 * o1;
                    let gr = if with_grad {
                        2.0 * (d0 * o0 + d1 * o1)
                    } else {
                        0.0
                    };
                    (fi, gr)
                };
                if width == 3 {
                    max3d = max3d.max_native(fi);
                } else {
                    max2d = max2d.max_native(fi);
                }
                self.the_error[(i, k)] = fi;
                if let Some(grad) = grad.as_deref_mut() {
                    grad[i] += gr;
                }
                f += fi;
            }
            i2 += width as i32;
        }
        Ok((f, max3d.sqrt(), max2d.sqrt()))
    }
}

/// `if (Fi > MaxE) MaxE = Fi` (NaN never replaces the maximum).
trait NativeMax {
    fn max_native(self, value: f64) -> f64;
}

impl NativeMax for f64 {
    fn max_native(self, value: f64) -> f64 {
        if value > self { value } else { self }
    }
}
