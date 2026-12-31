//! `BRepGProp_TFunction`: the integrand of the outer (T) integral of the
//! Gauss-Kronrod volume properties, itself the inner U integral.
use super::face::BRepGPropFace;
use super::ufunction::BRepGPropUFunction;
use super::vinert_gk_memo::{EdgeSampleMemo, INV_SQRT_3, MemoizedUFunction};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::standard::real::epsilon;
use martensite_tkg2d::geom2d::native::std_max;
use martensite_tkgeombase::gprop::ValueType;
use martensite_tkmath::gp::Point3;
use martensite_tkmath::math::{Function, KronrodSingleIntegration};

/// `BRepGProp_TFunction`: at a parameter of the boundary curve, the Gauss-Kronrod
/// integral of [`BRepGPropUFunction`] from `u_min` to the curve's U, times the curve's
/// V derivative (and the cone factor by point). An exception is kept and `value`
/// answers false.
///
/// ```
/// use martensite_tkmath::gp::Point3;
/// use martensite_tktopalgo::brep_gprop::{BRepGPropFace, BRepGPropTFunction};
/// let face = BRepGPropFace::new(false);
/// let f = BRepGPropTFunction::new(&face, Point3::default(), true, &[0.0; 3], 0.0, 1e-3);
/// assert_eq!(f.error_reached(), 0.0);
/// ```
pub struct BRepGPropTFunction {
    surface: BRepGPropFace,
    u_function: BRepGPropUFunction,
    cached_u_order: Option<i32>,
    u_min: f64,
    tolerance: f64,
    tol_reached: f64,
    err_reached: f64,
    abs_error: f64,
    value_type: ValueType,
    is_by_point: bool,
    // Set by SetNbKronrodPoints and read by nothing (its use is commented out natively).
    #[allow(dead_code)]
    nb_pnt_outer: i32,
    absolute_floor: f64,
    max_inner_iterations: i32,
    max_evaluations: Option<usize>,
    evaluations: usize,
    exhausted: bool,
    failure: Option<Failure>,
    memo: Option<EdgeSampleMemo>,
    active_slot: Option<usize>,
}

impl BRepGPropTFunction {
    /// `BRepGProp_TFunction(theSurface, theVertex, IsByPoint, theCoeffs, theUMin,
    /// theTolerance)`: copies of the face tool (one for the U function), value type
    /// GProp_Unknown, three outer Kronrod points;
    /// `BRepGPropTFunction::new(&face, vertex, true, &[0.0; 3], u_min, 1e-4)`.
    pub fn new(
        surface: &BRepGPropFace,
        vertex: Point3,
        is_by_point: bool,
        coeffs: &[f64],
        u_min: f64,
        tolerance: f64,
    ) -> Self {
        let surface = surface.clone();
        let cached_u_order = surface.elementary_u_order().or_else(|| {
            (!surface.is_use_span)
                .then(|| surface.u_integration_order().ok())
                .flatten()
        });
        let u_function = BRepGPropUFunction::new(&surface, vertex, is_by_point, coeffs);
        Self {
            surface,
            u_function,
            cached_u_order,
            u_min,
            tolerance,
            tol_reached: 0.,
            err_reached: 0.,
            abs_error: 0.,
            value_type: ValueType::Unknown,
            is_by_point,
            nb_pnt_outer: 3,
            absolute_floor: 0.,
            max_inner_iterations: 1000,
            max_evaluations: None,
            evaluations: 0,
            exhausted: false,
            failure: None,
            memo: None,
            active_slot: None,
        }
    }

    /// `Init()`: resets the reached errors; `f.init()`.
    pub fn init(&mut self) {
        self.tol_reached = 0.;
        self.err_reached = 0.;
        self.abs_error = 0.;
        self.evaluations = 0;
        self.exhausted = false;
        #[cfg(test)]
        self.u_function.reset_evaluations();
    }

    #[cfg(test)]
    pub(super) fn evaluation_counts(&self) -> (usize, usize) {
        (self.evaluations, self.u_function.evaluations())
    }

    /// `SetNbKronrodPoints(theNbPoints)`: the outer point count, made odd;
    /// `f.set_nb_kronrod_points(10)`.
    pub fn set_nb_kronrod_points(&mut self, nb_points: i32) {
        self.nb_pnt_outer = if nb_points % 2 == 0 {
            nb_points + 1
        } else {
            nb_points
        };
    }

    /// `SetValueType(aType)`: also the type of the U function; `f.set_value_type(t)`.
    pub fn set_value_type(&mut self, value_type: ValueType) {
        self.value_type = value_type;
        self.active_slot = None;
        self.u_function.set_value_type(value_type);
    }

    pub(super) fn set_edge_memo(&mut self, mut memo: EdgeSampleMemo) {
        memo.clear();
        self.memo = Some(memo);
    }

    pub(super) fn take_edge_memo(&mut self) -> Option<EdgeSampleMemo> {
        self.memo.take()
    }

    pub(super) fn set_indexed_value_type(&mut self, slot: usize, value_type: ValueType) {
        self.value_type = value_type;
        self.active_slot = Some(slot);
        self.u_function.set_value_type(value_type);
    }

    /// `SetTolerance(aTol)`: the tolerance of the inner integrals; `f.set_tolerance(1e-4)`.
    pub fn set_tolerance(&mut self, tolerance: f64) {
        self.tolerance = tolerance;
    }

    /// The absolute error at which an inner integral stops refining; 0 (none) by default;
    /// `f.set_absolute_floor(1e-9)`.
    pub fn set_absolute_floor(&mut self, floor: f64) {
        self.absolute_floor = floor;
    }

    /// Limits inner U-span adaptive subdivisions (#424); `f.set_max_inner_iterations(256)`.
    pub fn set_max_inner_iterations(&mut self, limit: i32) {
        self.max_inner_iterations = limit.max(1);
    }

    /// Limits total outer T-integrand evaluations since `init` (#424); `f.set_max_evaluations(Some(12_000))`.
    pub fn set_max_evaluations(&mut self, limit: Option<usize>) {
        self.max_evaluations = limit;
    }

    /// Reports whether the evaluation budget was exhausted since `init` (#424).
    pub fn is_exhausted(&self) -> bool {
        self.exhausted
    }

    /// `ErrorReached()`: the largest relative error since `init`; `f.error_reached()`.
    pub fn error_reached(&self) -> f64 {
        self.err_reached
    }

    /// `AbsolutError()`: the largest absolute error since `init`; `f.absolut_error()`.
    pub fn absolut_error(&self) -> f64 {
        self.abs_error
    }

    /// The exception a `value` call kept (and forgets it); `f.take_failure()`.
    pub fn take_failure(&mut self) -> Option<Failure> {
        self.failure.take()
    }

    /// The factor of the U integral: the V derivative of the curve, divided by 3 (mass),
    /// times 0.25 (centre) or 0.2 (inertia) by point; `None` for GProp_Unknown.
    fn coefficient(&self, dv: f64) -> Option<f64> {
        let by_point = self.is_by_point;
        Some(match self.value_type {
            ValueType::Unknown => return None,
            ValueType::Mass if by_point => dv / 3.,
            ValueType::CenterMassX | ValueType::CenterMassY | ValueType::CenterMassZ
                if by_point =>
            {
                dv * 0.25
            }
            ValueType::Mass
            | ValueType::CenterMassX
            | ValueType::CenterMassY
            | ValueType::CenterMassZ => dv,
            _ if by_point => dv * 0.2,
            _ => dv,
        })
    }

    /// The body of `Value(X, F)`: `None` where the native member returns false.
    fn integral(&mut self, x: f64) -> Result<Option<f64>, Failure> {
        self.evaluations += 1;
        if self
            .max_evaluations
            .is_some_and(|limit| self.evaluations > limit)
        {
            self.exhausted = true;
            return Ok(None);
        }
        let t_bits = x.to_bits();
        let (p2d, v2d) = match self.memo.as_mut() {
            Some(memo) => {
                let surface = &self.surface;
                memo.outer_d12d(t_bits, || surface.d12d(x))?
            }
            None => self.surface.d12d(x)?,
        };
        let u_max = p2d.x();
        // #386: a narrow trim still has measure; quadrature owns its error budget.
        if u_max <= self.u_min {
            return Ok(Some(0.));
        }
        self.u_function.set_v_param(p2d.y());
        let Some(coeff) = self.coefficient(v2d.y()) else {
            return Ok(None);
        };
        let abs_coeff = coeff.abs();
        if abs_coeff <= precision::angular() {
            return Ok(Some(0.));
        }
        if self.can_use_planar_u_exact(u_max, p2d.y()) {
            let Some(val) = self.planar_u_exact(t_bits, u_max)? else {
                return Ok(None);
            };
            return Ok(Some(self.account(val * coeff, 0.0)));
        }
        let result = self.nonplanar_u_integral(u_max, t_bits)?;
        let Some((value, local_err)) = result else {
            return Ok(None);
        };
        Ok(Some(self.account(value * coeff, local_err * abs_coeff)))
    }

    #[inline]
    fn can_use_planar_u_exact(&self, u_max: f64, v: f64) -> bool {
        self.surface.is_cached_plane()
            && self.u_min.is_finite()
            && u_max.is_finite()
            && v.is_finite()
    }

    fn planar_u_exact(&mut self, t_bits: u64, u_max: f64) -> Result<Option<f64>, Failure> {
        if let (Some(memo), Some(slot)) = (self.memo.as_mut(), self.active_slot) {
            let val =
                memo.planar_u_integral(&self.u_function, t_bits, slot, (self.u_min, u_max))?;
            return Ok(Some(val));
        }
        let (um, ur) = (0.5 * (u_max + self.u_min), 0.5 * (u_max - self.u_min));
        let du = ur * INV_SQRT_3;
        let (mut left, mut right) = (0.0, 0.0);
        let ok =
            self.u_function.value(um - du, &mut left) && self.u_function.value(um + du, &mut right);
        if let Some(failure) = self.u_function.take_failure() {
            return Err(failure);
        }
        Ok(ok.then_some(ur * (left + right)))
    }

    fn nonplanar_u_integral(
        &mut self,
        u_max: f64,
        t_bits: u64,
    ) -> Result<Option<(f64, f64)>, Failure> {
        if let Some(order) = self.cached_u_order {
            let stack_knots = [self.u_min, u_max];
            let start = std::cmp::min(15, order + 1).max(5);
            return self.u_integrals(&stack_knots, start, t_bits);
        }
        let knots = self.surface.get_u_knots(self.u_min, u_max)?;
        let knots_slice = knots.as_slice();
        let start = std::cmp::min(
            15,
            self.surface.u_integration_order()? / (knots_slice.len() as i32 - 1) + 1,
        )
        .max(5);
        self.u_integrals(knots_slice, start, t_bits)
    }

    /// The U integrals over every knot span of positive width, with `start` Kronrod points
    /// and 1000 iterations at most; `None` when one is not done.
    fn u_integrals(
        &mut self,
        knots: &[f64],
        start: i32,
        t_bits: u64,
    ) -> Result<Option<(f64, f64)>, Failure> {
        let mut integral = KronrodSingleIntegration::default();
        integral.set_absolute_floor(self.absolute_floor);
        let (mut value, mut local_err) = (0., 0.);
        for span in knots.windows(2) {
            if span[1] <= span[0] {
                continue;
            }
            if let (Some(memo), Some(slot)) = (self.memo.as_mut(), self.active_slot) {
                let mut wrapped = MemoizedUFunction {
                    u_func: &mut self.u_function,
                    memo,
                    t_bits,
                    slot,
                };
                integral.perform_with_tolerance(
                    &mut wrapped,
                    span[0],
                    span[1],
                    start,
                    self.tolerance,
                    self.max_inner_iterations,
                );
            } else {
                integral.perform_with_tolerance(
                    &mut self.u_function,
                    span[0],
                    span[1],
                    start,
                    self.tolerance,
                    self.max_inner_iterations,
                );
            }
            if let Some(failure) = self.u_function.take_failure() {
                return Err(failure);
            }
            if !integral.is_done() {
                return Ok(None);
            }
            value += integral.value()?;
            local_err += integral.absolute_error()?;
        }
        Ok(Some((value, local_err)))
    }

    /// Records the errors of one value (`myAbsError`, `myTolReached`, `myErrReached`).
    fn account(&mut self, value: f64, mut local_err: f64) -> f64 {
        self.abs_error = std_max(self.abs_error, local_err);
        self.tol_reached += local_err;
        if value.abs() > epsilon(1.) {
            local_err /= value.abs();
        }
        self.err_reached = std_max(self.err_reached, local_err);
        value
    }
}

impl Function for BRepGPropTFunction {
    /// `Value(X, F)`: the U integral at the curve parameter `x`; false for GProp_Unknown,
    /// an integral not done, or a failure (kept).
    fn value(&mut self, x: f64, result: &mut f64) -> bool {
        match self.integral(x) {
            Ok(Some(value)) => {
                *result = value;
                true
            }
            Ok(None) => false,
            Err(failure) => {
                self.failure = Some(failure);
                false
            }
        }
    }

    /// `GetStateNumber()`: 0 (the error bookkeeping it did is commented out natively).
    fn state_number(&mut self) -> i32 {
        0
    }
}
