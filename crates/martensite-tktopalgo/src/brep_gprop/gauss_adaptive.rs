//! The adaptive `Compute` of `BRepGProp_Gauss`: the outer integral along the boundary
//! curves (or the V range of a naturally bounded face) with interval bisection driven
//! by the difference of two Gauss orders; the inner U integral is in
//! `gauss_adaptive_u.rs`.
use super::domain::BRepGPropDomain;
use super::face::BRepGPropFace;
use super::gauss::{BRepGPropGauss, GaussProps, GaussType, Inertia};
use super::gauss_table::{GaussRule, gauss_points_and_weights};
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::standard::real::real_to_int;
use martensite_tkmath::gp::Point3;
use martensite_tkmath::math;

/// The minimal range of an interval (`EPS_PARAM`) for legacy OCCT adaptive calls.
pub(super) const EPS_PARAM: f64 = 1.0e-12;
/// The ratio of the orders of the error estimate (`ERROR_ALGEBR_RATIO`).
const ERROR_ALGEBR_RATIO: f64 = 2.0 / 3.0;
/// The bisection depth per knot interval (`SUBS_POWER`).
pub(super) const SUBS_POWER: usize = 32;

/// `SM`: the native size of the interval arrays, `SUBS_POWER * GaussPointsMax + 1`.
pub(super) fn sm() -> usize {
    SUBS_POWER * math::gauss_points_max() as usize + 1
}

/// `maxSubs(theN, theCoeff)`: `theN * theCoeff + 1`, IntegerLast when it overflows.
pub(super) fn max_subs(n: usize, coeff: usize) -> usize {
    let last = i32::MAX as usize;
    if last / coeff < n {
        last
    } else {
        n * coeff + 1
    }
}

/// The two Gauss rules (orders `n` and `ceil(2 n / 3)`) of one direction.
pub(super) struct GaussRules {
    pub(super) orders: [i32; 2],
    pub(super) rules: [GaussRule; 2],
}

impl GaussRules {
    pub(super) fn new(order: i32) -> Result<Self, Failure> {
        let second = real_to_int((ERROR_ALGEBR_RATIO * f64::from(order)).ceil());
        Ok(Self {
            orders: [order, second],
            rules: [
                gauss_points_and_weights(order)?,
                gauss_points_and_weights(second)?,
            ],
        })
    }
}

/// The interval arrays of one direction (`anInertiaL`, `L1`, `L2`, `ErrL` or their U
/// twins), of the native size SM, grown by `fillIntervalBounds`.
pub(super) struct Intervals {
    pub(super) inertia: Vec<Inertia>,
    pub(super) first: Vec<f64>,
    pub(super) second: Vec<f64>,
    pub(super) error: Vec<f64>,
}

impl Intervals {
    fn new() -> Self {
        Self {
            inertia: vec![Inertia::default(); sm()],
            first: vec![0.0; sm()],
            second: vec![0.0; sm()],
            error: vec![0.0; sm()],
        }
    }

    /// `fillIntervalBounds(theA, theB, theKnots, theNumSubs, ...)`: grows the arrays
    /// (the error arrays zeroed) when the knots need more room, then writes the
    /// intervals of `[a, b]` cut at the knots strictly inside (searched with libstdc++'s
    /// `upper_bound` and `lower_bound`, whatever the knot order); their count.
    pub(super) fn fill(
        &mut self,
        a: f64,
        b: f64,
        knots: &[f64],
        common: Option<&mut Vec<f64>>,
    ) -> usize {
        let size = knots
            .len()
            .max(max_subs(knots.len().wrapping_sub(1), SUBS_POWER));
        if size > self.first.len() {
            self.inertia.resize(size, Inertia::default());
            self.first.resize(size, 0.0);
            self.second.resize(size, 0.0);
            self.error = vec![0.0; size];
            if let Some(common) = common {
                *common = vec![0.0; size];
            }
        }
        let first_knot = upper_bound(knots, 0, a);
        let last_knot = lower_bound(knots, first_knot, b);
        let count = last_knot - first_knot;
        self.first[0] = a;
        self.first[1..=count].copy_from_slice(&knots[first_knot..last_knot]);
        self.second[..count].copy_from_slice(&knots[first_knot..last_knot]);
        self.second[count] = b;
        count + 1
    }

    /// The `Mass` of every interval set to 0 and the errors zeroed.
    pub(super) fn reset(&mut self) {
        self.inertia
            .iter_mut()
            .for_each(|inertia| inertia.mass = 0.0);
        self.error.iter_mut().for_each(|error| *error = 0.0);
    }

    /// The bisection step of the loop: the next interval `j` (1-based count) is the
    /// first one while `j` does not pass `end`, else the upper half of the interval of
    /// largest error; the pair of intervals to compute.
    pub(super) fn next_range(&mut self, j: usize, end: usize) -> [usize; 2] {
        if j <= end {
            return [j - 1, 0];
        }
        let worst = max_element(&self.error);
        self.first[j - 1] = (self.first[worst] + self.second[worst]) * 0.5;
        self.second[j - 1] = self.second[worst];
        self.second[worst] = self.first[j - 1];
        [worst, j - 1]
    }

    /// Refuse exhausted storage or a zero-width interval, not a short nonzero range.
    /// #407: parameter scale does not determine whether its physical area is negligible.
    pub(super) fn is_exhausted(&self, j: usize, max: usize) -> bool {
        j == max || self.second[j - 1] == self.first[j - 1]
    }

    pub(super) fn is_exhausted_legacy(&self, j: usize, max: usize) -> bool {
        j == max || (self.second[j - 1] - self.first[j - 1]).abs() < EPS_PARAM
    }
}

/// libstdc++ `std::upper_bound(first, last, value)` over `values[from..]`.
fn upper_bound(values: &[f64], from: usize, value: f64) -> usize {
    let (mut first, mut len) = (from, values.len() - from);
    while len > 0 {
        let half = len >> 1;
        if value < values[first + half] {
            len = half;
        } else {
            first += half + 1;
            len -= half + 1;
        }
    }
    first
}

/// libstdc++ `std::lower_bound(first, last, value)` over `values[from..]`.
fn lower_bound(values: &[f64], from: usize, value: f64) -> usize {
    let (mut first, mut len) = (from, values.len() - from);
    while len > 0 {
        let half = len >> 1;
        if values[first + half] < value {
            first += half + 1;
            len -= half + 1;
        } else {
            len = half;
        }
    }
    first
}

/// `std::max_element(begin, end) - begin`: the first largest value.
pub(super) fn max_element(values: &[f64]) -> usize {
    let mut largest = 0;
    for (index, value) in values.iter().enumerate().skip(1) {
        if values[largest] < *value {
            largest = index;
        }
    }
    largest
}

/// The inputs of one adaptive computation.
pub(super) struct AdaptiveInput<'a> {
    pub(super) location: Point3,
    pub(super) coeff: &'a [f64],
    pub(super) by_point: bool,
    pub(super) epsilon: f64,
    pub(super) error_passes: usize,
    pub(super) bounds: (f64, f64, f64, f64),
    pub(super) natural: bool,
    pub(super) u_rules: GaussRules,
    pub(super) u_knots: Vec<f64>,
    /// The absolute inner-mass scale of the face (0 keeps the inner budget purely
    /// relative); see `inner_mass_scale` (#700).
    pub(super) u_mass_scale: f64,
    /// The absolute area/volume scale of the face for the boundary budget (0 keeps it
    /// relative to the boundary's own mass); see `face_area_estimate` (#700, #718).
    pub(super) face_mass_scale: f64,
    /// Floating-point round-off floor for signed `Vinert` inner U integrals (#718).
    pub(super) u_roundoff_floor: f64,
    /// Floating-point round-off floor for signed `Vinert` boundary integrals (#718).
    pub(super) face_roundoff_floor: f64,
    /// Number of boundary edges sharing the face's error budget (`1` for `Sinert` and
    /// legacy calls; edge count for strict `Vinert`, #718).
    pub(super) boundary_count: usize,
}

impl<'a> AdaptiveInput<'a> {
    fn new(
        surface: &BRepGPropFace,
        context: (Point3, &'a [f64], bool),
        controls: (f64, bool),
        bounds: (f64, f64, f64, f64),
    ) -> Result<Self, Failure> {
        let natural = surface.get_face().nb_children() == 0;
        let u_rules = GaussRules::new(surface.s_int_order(controls.0)?)?;
        let u_knots = knots_of(surface.su_int_subs()?, |k| surface.u_knots(k))?;
        Ok(Self::from_parts(
            context,
            controls,
            bounds,
            (natural, u_rules, u_knots),
        ))
    }

    fn from_parts(
        (location, coeff, by_point): (Point3, &'a [f64], bool),
        (epsilon, is_error_calculation): (f64, bool),
        bounds: (f64, f64, f64, f64),
        (natural, u_rules, u_knots): (bool, GaussRules, Vec<f64>),
    ) -> Self {
        Self {
            location,
            coeff,
            by_point,
            epsilon,
            error_passes: if is_error_calculation { 2 } else { 1 },
            bounds,
            natural,
            u_rules,
            u_knots,
            u_mass_scale: 0.0,
            face_mass_scale: 0.0,
            u_roundoff_floor: 0.0,
            face_roundoff_floor: 0.0,
            boundary_count: 1,
        }
    }
}

/// The variables the native Compute keeps across the boundary curves and loops.
#[derive(Default)]
pub(super) struct AdaptiveState {
    pub(super) refinement_exhausted: bool,
    pub(super) eps: f64,
    pub(super) eps_l: f64,
    pub(super) eps_u: f64,
    pub(super) error_u: f64,
    pub(super) error_l_total: f64,
    pub(super) dul: f64,
    pub(super) v: f64,
    pub(super) u2: f64,
}

impl BRepGPropGauss {
    /// `Compute(theSurface, theDomain, theLocation, theEps, theCoeff, theIsByPoint, ...)`:
    /// adaptive integration of the integrator's type (no type check, as natively). A
    /// negative `eps` or one below 0.001 estimates the error with a second Gauss order;
    /// one in `(0, 0.001)` also refines the intervals until the error is below it. A
    /// face without wires is integrated on its natural bounds, else along each edge of
    /// the domain: an edge without pcurve returns Precision::Infinite() and leaves `out`
    /// as it was. Returns the reached relative error (`|eps|` without estimate);
    /// `gauss.compute_adaptive(&mut face, &mut domain, location, 1.0e-6, &[0.0; 3], true, &mut out)?`.
    #[allow(clippy::too_many_arguments)] // The native overload's arguments.
    pub fn compute_adaptive(
        &mut self,
        surface: &mut BRepGPropFace,
        domain: &mut BRepGPropDomain,
        location: Point3,
        eps: f64,
        coeff: &[f64],
        by_point: bool,
        out: &mut GaussProps,
    ) -> Result<f64, Failure> {
        self.compute_adaptive_mode(
            surface,
            domain,
            location,
            eps,
            (coeff, by_point),
            false,
            out,
        )
        .map(|(error, _)| error)
    }

    // Keep the arithmetic shared; the extra value records only exhausted work (#277, #407).
    pub(super) fn compute_adaptive_observed(
        &mut self,
        surface: &mut BRepGPropFace,
        domain: &mut BRepGPropDomain,
        location: Point3,
        eps: f64,
        (coeff, by_point): (&[f64], bool),
        out: &mut GaussProps,
    ) -> Result<(f64, bool), Failure> {
        self.compute_adaptive_mode(surface, domain, location, eps, (coeff, by_point), true, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_adaptive_mode(
        &mut self,
        surface: &mut BRepGPropFace,
        domain: &mut BRepGPropDomain,
        location: Point3,
        eps: f64,
        (coeff, by_point): (&[f64], bool),
        strict_refinement: bool,
        out: &mut GaussProps,
    ) -> Result<(f64, bool), Failure> {
        let estimate = error_estimate_requested(eps);
        let is_verify = 0.0 < eps && eps < 0.001;
        let epsilon = eps.abs();
        let bounds = surface.bounds()?;
        self.check_bounds(bounds);
        let context = (location, coeff, by_point);
        let mut input = AdaptiveInput::new(surface, context, (epsilon, estimate), bounds)?;
        if strict_refinement {
            super::gauss_adaptive_u::prepare_inner_integral(self.kind, surface, &mut input)?;
        }
        AdaptiveRun::new(self, input, is_verify, strict_refinement).evaluate(surface, domain, out)
    }

    /// `Compute(theSurface, theDomain, theLocation, theEps, Mass, G, I)`: the adaptive
    /// surface integration (Sinert only, Standard_ProgramError otherwise);
    /// `gauss.compute_adaptive_surface(&mut face, &mut domain, location, 1.0e-6, &mut out)?`.
    pub fn compute_adaptive_surface(
        &mut self,
        surface: &mut BRepGPropFace,
        domain: &mut BRepGPropDomain,
        location: Point3,
        eps: f64,
        out: &mut GaussProps,
    ) -> Result<f64, Failure> {
        self.assert_type(GaussType::Sinert)?;
        self.compute_adaptive(surface, domain, location, eps, &[], true, out)
    }
    pub(super) fn compute_adaptive_surface_observed(
        &mut self,
        surface: &mut BRepGPropFace,
        domain: &mut BRepGPropDomain,
        location: Point3,
        eps: f64,
        out: &mut GaussProps,
    ) -> Result<(f64, bool), Failure> {
        self.assert_type(GaussType::Sinert)?;
        self.compute_adaptive_observed(surface, domain, location, eps, (&[], true), out)
    }
}

/// A knot array of `subs + 1` values filled by one of the knot members of the face.
pub(super) fn knots_of(
    subs: i32,
    fill: impl FnOnce(&mut Array1<'static, f64>) -> Result<(), Failure>,
) -> Result<Vec<f64>, Failure> {
    let mut knots: Array1<'static, f64> = Array1::with_bounds(1, subs + 1)
        .map_err(|error| error.into_failure("BRepGProp_Gauss::Compute"))?;
    fill(&mut knots)?;
    Ok(knots.iter().copied().collect())
}

/// One adaptive computation: the integrator, its inputs, its loop state and the
/// interval arrays of both directions.
pub(super) struct AdaptiveRun<'g, 'a> {
    pub(super) gauss: &'g BRepGPropGauss,
    pub(super) input: AdaptiveInput<'a>,
    pub(super) is_verify: bool,
    pub(super) strict_refinement: bool,
    pub(super) state: AdaptiveState,
    pub(super) l: Intervals,
    pub(super) u: Intervals,
    pub(super) err_ul: Vec<f64>,
}

impl<'g, 'a> AdaptiveRun<'g, 'a> {
    fn new(
        gauss: &'g BRepGPropGauss,
        input: AdaptiveInput<'a>,
        is_verify: bool,
        strict_refinement: bool,
    ) -> Self {
        Self {
            gauss,
            input,
            is_verify,
            strict_refinement,
            state: AdaptiveState::default(),
            l: Intervals::new(),
            u: Intervals::new(),
            err_ul: vec![0.0; sm()],
        }
    }

    pub(super) fn refinement_failure(
        &self,
        direction: &str,
        intervals: usize,
        capacity: usize,
        error: f64,
    ) -> Failure {
        Failure::with_type(
            "StdFail_NotDone",
            &format!(
                "BRepGProp adaptive {direction} refinement stopped at {intervals} intervals (capacity {capacity}), absolute error estimate {error}, requested relative target {}; expected distinct subdivision bounds and remaining refinement capacity",
                self.input.epsilon
            ),
            "",
        )
    }

    fn evaluate(
        &mut self,
        surface: &mut BRepGPropFace,
        domain: &mut BRepGPropDomain,
        out: &mut GaussProps,
    ) -> Result<(f64, bool), Failure> {
        let Some(total) = self.boundaries(surface, domain)? else {
            return Ok((precision::infinite(), self.state.refinement_exhausted));
        };
        self.gauss
            .convert(&total, (self.input.coeff, self.input.by_point), out);
        Ok((
            self.reached_error(out.mass),
            self.state.refinement_exhausted,
        ))
    }

    /// Sum absolute boundary errors before dividing by mass; cancellation must not erase error (#407).
    fn reached_error(&self, mass: f64) -> f64 {
        if self.input.error_passes != 2 {
            return self.input.epsilon;
        }
        if mass != 0.0 {
            self.state.error_l_total / mass.abs()
        } else {
            0.0
        }
    }
}

// #372: every negative epsilon already satisfies this threshold; the separate
// negative test was redundant, including for infinities, signed zero and NaN.
fn error_estimate_requested(epsilon: f64) -> bool {
    epsilon < 0.001
}

#[cfg(test)]
mod estimate_policy_tests {
    use super::{Intervals, error_estimate_requested};

    #[test]
    fn interval_completion_uses_exact_parameter_width_instead_of_absolute_cutoff() {
        let mut intervals = Intervals::new();
        intervals.first[0] = 0.;
        intervals.second[0] = 1e-13;
        assert!(!intervals.is_exhausted(1, 33));
        intervals.second[0] = 0.;
        assert!(intervals.is_exhausted(1, 33));
        assert!(intervals.is_exhausted(33, 33));
    }

    #[test]
    fn estimation_policy_covers_signs_threshold_and_unordered_inputs() {
        for (epsilon, expected) in estimation_cases() {
            assert_eq!(
                error_estimate_requested(epsilon),
                expected,
                "epsilon={epsilon:?}"
            );
        }
    }
    fn estimation_cases() -> [(f64, bool); 9] {
        let below = f64::from_bits(0.001f64.to_bits() - 1);
        [
            (f64::NEG_INFINITY, true),
            (-1., true),
            (-0., true),
            (0., true),
            (below, true),
            (0.001, false),
            (1., false),
            (f64::INFINITY, false),
            (f64::NAN, false),
        ]
    }
}
