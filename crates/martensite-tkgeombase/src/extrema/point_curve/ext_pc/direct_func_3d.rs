//! Lock-free 3D `FunctionWithDerivative` mirror of `GFuncExtPC<CurveTool>` (#741).
use crate::extrema::curve_tools::CurveTool;
use crate::extrema::gp_space::{GpPoint, GpVector};
use crate::extrema::pon::POnCurve;
use crate::extrema::singular::{
    MAX_ORDER, MIN_TOL, SingularSearch, TOL_FACTOR, singular_derivative, singular_step,
};
use crate::failure_capture::FailureCapture;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::native::std_max;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::geom_adaptor::DirectCurveEval3d;
use martensite_tkmath::geom_abs::CurveType;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkmath::math::{Function, FunctionWithDerivative};

/// Cached direct 3D curve evaluator and precomputed `SearchOfTolerance()` bound.
#[derive(Clone)]
pub(super) struct CachedDirectCurve3d {
    pub(super) direct: DirectCurveEval3d,
    pub(super) search_tol: f64,
    pub(super) max_deriv_order: i32,
}

impl CachedDirectCurve3d {
    /// Builds a direct 3D snapshot and computes its 11-sample singularity tolerance once.
    pub(super) fn from_curve(
        curve: &dyn Adaptor3dCurve,
        kind: CurveType,
    ) -> Result<Option<Self>, Failure> {
        let Some(direct) = DirectCurveEval3d::from_adaptor(curve) else {
            return Ok(None);
        };
        let (max_deriv_order, search_tol) = if has_variable_parametrization(kind) {
            let (u0, u1) = (curve.first_parameter()?, curve.last_parameter()?);
            (MAX_ORDER, search_tolerance_3d(&direct, u0, u1)?)
        } else {
            (0, MIN_TOL)
        };
        Ok(Some(Self {
            direct,
            search_tol,
            max_deriv_order,
        }))
    }
}

fn has_variable_parametrization(kind: CurveType) -> bool {
    matches!(
        kind,
        CurveType::BezierCurve
            | CurveType::BSplineCurve
            | CurveType::OffsetCurve
            | CurveType::OtherCurve
    )
}

fn search_tolerance_3d(direct: &DirectCurveEval3d, uinf: f64, usup: f64) -> Result<f64, Failure> {
    let step: f64 = (usup - uinf) / 10.0;
    let mut max: f64 = -precision::infinite();
    for num in 0..=10 {
        let mut u: f64 = uinf + f64::from(num) * step;
        if u > usup {
            u = usup;
        }
        let (_, derivative) = direct.d1(u)?;
        if !is_infinite_xy(&derivative) {
            let magnitude: f64 = derivative.norm();
            if magnitude > max {
                max = magnitude;
            }
        }
    }
    Ok(std_max(max * TOL_FACTOR, MIN_TOL))
}

#[inline]
fn is_infinite_xy(v: &Vector3) -> bool {
    precision::is_infinite(v.x()) || precision::is_infinite(v.y())
}

/// Direct 3D root-search function reproducing `GFuncExtPC<CurveTool>` at 0 ULP.
pub(super) struct DirectFuncExtPC3d<'a> {
    p: Point3,
    curve: &'a dyn Adaptor3dCurve,
    direct: &'a DirectCurveEval3d,
    u: f64,
    pc: Point3,
    d1f: f64,
    tol: f64,
    max_deriv_order: i32,
    uinfium: f64,
    usupremum: f64,
    pub(super) sq_dist: Vec<f64>,
    pub(super) is_min: Vec<bool>,
    pub(super) points: Vec<POnCurve<Point3>>,
    pub(super) failure: FailureCapture,
}

impl<'a> DirectFuncExtPC3d<'a> {
    pub(super) fn new(
        p: Point3,
        curve: &'a dyn Adaptor3dCurve,
        cached: &'a CachedDirectCurve3d,
        (uinfium, usupremum): (f64, f64),
    ) -> Self {
        let (direct, tol, max_deriv_order) =
            (&cached.direct, cached.search_tol, cached.max_deriv_order);
        let (u, pc, d1f) = (0.0, Point3::default(), 0.0);
        let (sq_dist, is_min, points) = (Vec::new(), Vec::new(), Vec::new());
        Self {
            p,
            curve,
            direct,
            u,
            pc,
            d1f,
            tol,
            max_deriv_order,
            uinfium,
            usupremum,
            sq_dist,
            is_min,
            points,
            failure: FailureCapture::default(),
        }
    }

    fn eval_value_from_d1(
        &mut self,
        u: f64,
        (pc, mut d1c): (Point3, Vector3),
        f: &mut f64,
    ) -> Result<bool, Failure> {
        self.u = u;
        self.pc = pc;
        if is_infinite_xy(&d1c) {
            *f = precision::infinite();
            return Ok(false);
        }
        let mut ndu: f64 = d1c.norm();
        if self.max_deriv_order != 0 && ndu <= self.tol {
            d1c = self.singular_derivative()?;
            ndu = d1c.norm();
        }
        if ndu <= MIN_TOL {
            return Ok(false);
        }
        *f = self.p.vector_to(&self.pc).dot_with(&d1c) / ndu;
        Ok(true)
    }

    fn eval_value(&mut self, u: f64, f: &mut f64) -> Result<bool, Failure> {
        let d1 = self.direct.d1(u)?;
        self.eval_value_from_d1(u, d1, f)
    }

    fn eval_values(&mut self, u: f64, f: &mut f64, df: &mut f64) -> Result<bool, Failure> {
        let (pc_old, p_old) = (self.pc, self.p);
        let (d1, (pc2, d1c2, d2c)) = self.direct.d1_and_d2(u)?;
        if !self.eval_value_from_d1(u, d1, f)? {
            return Ok(false);
        }
        (self.u, self.pc, self.p) = (u, pc2, p_old);
        let ndu: f64 = d1c2.norm();
        if ndu <= self.tol {
            return self.finish_singular_values(u, *f, (pc_old, p_old), df);
        }
        let ppc: Vector3 = self.p.vector_to(&self.pc);
        *df = ndu + (ppc.dot_with(&d2c) / ndu) - *f * (d1c2.dot_with(&d2c)) / (ndu * ndu);
        self.d1f = *df;
        Ok(true)
    }

    fn finish_singular_values(
        &mut self,
        u: f64,
        f_val: f64,
        (pc_old, p_old): (Point3, Point3),
        df: &mut f64,
    ) -> Result<bool, Failure> {
        let Some(derivative) = self.singular_values(u, f_val)? else {
            return Ok(false);
        };
        *df = derivative;
        (self.u, self.pc, self.p, self.d1f) = (u, pc_old, p_old, *df);
        Ok(true)
    }

    fn singular_derivative(&self) -> Result<Vector3, Failure> {
        let search = SingularSearch {
            uinf: self.uinfium,
            usup: self.usupremum,
            tol: self.tol,
            max_order: self.max_deriv_order,
        };
        singular_derivative::<CurveTool>(self.curve, self.u, &search)
    }

    fn singular_values(&mut self, u: f64, f: f64) -> Result<Option<f64>, Failure> {
        let delta: f64 = singular_step(self.uinfium, self.usupremum, 0.01);
        let (mut f1, mut f2, mut f3): (f64, f64, f64) = (f, 0.0, f);
        if u - self.uinfium < 2.0 * delta {
            if !(self.eval_value(u + delta, &mut f2)?
                && self.eval_value(u + delta * 2.0, &mut f3)?)
            {
                return Ok(None);
            }
            return Ok(Some((-3.0 * f1 + 4.0 * f2 - f3) / (2.0 * delta)));
        }
        if !(self.eval_value(u - delta, &mut f2)? && self.eval_value(u - delta * 2.0, &mut f1)?) {
            return Ok(None);
        }
        Ok(Some((f1 - 4.0 * f2 + 3.0 * f3) / (2.0 * delta)))
    }

    fn record_state(&mut self) -> Result<i32, Failure> {
        self.sq_dist.push(self.pc.square_distance_to(&self.p));
        let (mut ff, mut dd) = (0.0, 0.0);
        self.eval_values(self.u, &mut ff, &mut dd)?;
        self.is_min.push(self.d1f > 0.0);
        self.points.push(POnCurve::new(self.u, self.pc));
        Ok(0)
    }
}

impl Function for DirectFuncExtPC3d<'_> {
    fn value(&mut self, x: f64, result: &mut f64) -> bool {
        let res = self.eval_value(x, result);
        self.failure.keep(res).unwrap_or(false)
    }
    fn state_number(&mut self) -> i32 {
        let res = self.record_state();
        self.failure.keep(res).unwrap_or(0)
    }
}

impl FunctionWithDerivative for DirectFuncExtPC3d<'_> {
    fn derivative(&mut self, x: f64, derivative: &mut f64) -> bool {
        let mut f = 0.0;
        let res = self.eval_values(x, &mut f, derivative);
        self.failure.keep(res).unwrap_or(false)
    }
    fn values(&mut self, x: f64, value: &mut f64, derivative: &mut f64) -> bool {
        let res = self.eval_values(x, value, derivative);
        self.failure.keep(res).unwrap_or(false)
    }
}
