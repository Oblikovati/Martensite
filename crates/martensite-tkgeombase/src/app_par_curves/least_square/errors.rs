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
        // Validate loop-invariant bounds once so inner loops index directly without Result overhead.
        if self.first_p <= self.last_p && total_curves > 0 {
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
            for i in self.first_p..=self.last_p {
                let indexdeb = self.myindex[i] + 1;
                let j_hi = indexdeb + self.deg;
                if indexdeb <= j_hi {
                    let _ = self.a.value(i, indexdeb)?;
                    let _ = self.a.value(i, j_hi)?;
                    if with_grad {
                        let _ = self.da.value(i, indexdeb)?;
                        let _ = self.da.value(i, j_hi)?;
                    }
                    let _ = self.mypoles.value(indexdeb, 1)?;
                    let _ = self.mypoles.value(j_hi, total_cols)?;
                }
            }
        }
        let mut i2: i32 = 1;
        for k in 1..=total_curves {
            let width: usize = if k <= self.nb_p { 3 } else { 2 };
            for i in self.first_p..=self.last_p {
                let (fi, gr) = self.point_error(i, i2, width, with_grad);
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

    // The squared distance of point i to curve column block i2 and its derivative:
    // `(Fi, 2 * sum(dC . (C - P)))`, summing on the non-null span of row i.
    #[inline]
    fn point_error(&self, i: i32, i2: i32, width: usize, with_gradient: bool) -> (f64, f64) {
        let indexdeb: i32 = self.myindex[i] + 1;
        let j_hi = indexdeb + self.deg;
        if width == 3 {
            let (mut v0, mut v1, mut v2) = (0.0, 0.0, 0.0);
            let (mut d0, mut d1, mut d2) = (0.0, 0.0, 0.0);
            for j in indexdeb..=j_hi {
                let aij = self.a[(i, j)];
                let p0 = self.mypoles[(j, i2)];
                let p1 = self.mypoles[(j, i2 + 1)];
                let p2 = self.mypoles[(j, i2 + 2)];
                v0 += aij * p0;
                v1 += aij * p1;
                v2 += aij * p2;
                if with_gradient {
                    let daij = self.da[(i, j)];
                    d0 += daij * p0;
                    d1 += daij * p1;
                    d2 += daij * p2;
                }
            }
            let o0 = v0 - self.mypoints[(i, i2)];
            let o1 = v1 - self.mypoints[(i, i2 + 1)];
            let o2 = v2 - self.mypoints[(i, i2 + 2)];
            let fi = o0 * o0 + o1 * o1 + o2 * o2;
            let gr = if with_gradient {
                2.0 * (d0 * o0 + d1 * o1) + 2.0 * d2 * o2
            } else {
                0.0
            };
            (fi, gr)
        } else {
            let (mut v0, mut v1) = (0.0, 0.0);
            let (mut d0, mut d1) = (0.0, 0.0);
            for j in indexdeb..=j_hi {
                let aij = self.a[(i, j)];
                let p0 = self.mypoles[(j, i2)];
                let p1 = self.mypoles[(j, i2 + 1)];
                v0 += aij * p0;
                v1 += aij * p1;
                if with_gradient {
                    let daij = self.da[(i, j)];
                    d0 += daij * p0;
                    d1 += daij * p1;
                }
            }
            let o0 = v0 - self.mypoints[(i, i2)];
            let o1 = v1 - self.mypoints[(i, i2 + 1)];
            let fi = o0 * o0 + o1 * o1;
            let gr = if with_gradient {
                2.0 * (d0 * o0 + d1 * o1)
            } else {
                0.0
            };
            (fi, gr)
        }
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
