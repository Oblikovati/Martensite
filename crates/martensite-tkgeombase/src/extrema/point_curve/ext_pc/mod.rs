//! `GGExtPC`: every extremum of the distance between a point and a curve on
//! a parameter range: the closed form for the conics, FunctionRoots on the
//! Bezier range, on selected B-spline spans and on the C2 (or deflection) intervals
//! of the other curves, and the range ends that touch the point.
mod bspline;
mod direct_3d;
mod direct_func_3d;
mod general;
mod owned;
mod spline_roots;

use super::gen_ext_pc::GGenExtPC;
use crate::extrema::curve_reference::CurveReference;
use crate::extrema::curve_tool::ExtremaCurveTool;
use crate::extrema::elementary_point_curve::ElementaryPointCurve;
use crate::extrema::failures::{extremum_index, not_done, null_object, sequence_value};
use crate::extrema::gp_space::GpPoint;
use crate::extrema::pon::POnCurve;
use crate::extrema::{PointCurveClassification, StationaryNature};
use crate::gcpnts::PoleCurve;
use direct_func_3d::CachedDirectCurve3d;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::elclib;
use martensite_tkmath::geom_abs::CurveType;

/// `GGExtPC` over one [`ExtremaCurveTool`]; `ExtPC` is
/// [`ExtPC`](crate::extrema::ExtPC), `ExtPC2d`
/// [`ExtPC2d`](crate::extrema::ExtPC2d). The object borrows the curve (the retained
/// `TheCurve*`); a Perform before any curve raises null-object failure (a null
/// dereference natively);
/// `ExtPC::with_curve(point, &adaptor, 1.0e-10)?.nb_ext()?`.
pub struct GGExtPC<'a, T: ExtremaCurveTool> {
    curve: Option<CurveReference<'a, T::Curve>>,
    pf: T::Point,
    pl: T::Point,
    ext_p_el_c: T::ExtPElC,
    points: Vec<POnCurve<T::Point>>,
    done: bool,
    dist1: f64,
    dist2: f64,
    ext_pc: GGenExtPC<'a, T>,
    tol_u: f64,
    tol_f: f64,
    sample: i32,
    int_uinf: f64,
    int_usup: f64,
    uinf: f64,
    usup: f64,
    kind: CurveType,
    classification_policy: PointCurveClassification,
    root_natures: Vec<StationaryNature>,
    sq_dist: Vec<f64>,
    direct_cache_3d: Option<CachedDirectCurve3d>,
}

// Copy algorithm values while sharing only the existing curve owner, like retained pointers.
impl<T: ExtremaCurveTool> Clone for GGExtPC<'_, T>
where
    T::ExtPElC: Clone,
{
    fn clone(&self) -> Self {
        Self {
            curve: self.curve.clone(),
            pf: self.pf,
            pl: self.pl,
            ext_p_el_c: self.ext_p_el_c.clone(),
            points: self.points.clone(),
            done: self.done,
            dist1: self.dist1,
            dist2: self.dist2,
            ext_pc: self.ext_pc.clone(),
            tol_u: self.tol_u,
            tol_f: self.tol_f,
            sample: self.sample,
            int_uinf: self.int_uinf,
            int_usup: self.int_usup,
            uinf: self.uinf,
            usup: self.usup,
            kind: self.kind,
            classification_policy: self.classification_policy,
            root_natures: self.root_natures.clone(),
            sq_dist: self.sq_dist.clone(),
            direct_cache_3d: self.direct_cache_3d.clone(),
        }
    }
}

impl<T: ExtremaCurveTool> Default for GGExtPC<'_, T> {
    fn default() -> Self {
        let infinite: f64 = precision::infinite();
        Self {
            curve: None,
            pf: T::Point::default(),
            pl: T::Point::default(),
            ext_p_el_c: T::ExtPElC::default(),
            points: Vec::new(),
            done: false,
            dist1: f64::MAX,
            dist2: f64::MAX,
            ext_pc: GGenExtPC::new(),
            tol_u: 0.0,
            tol_f: 0.0,
            sample: 17,
            int_uinf: infinite,
            int_usup: infinite,
            uinf: infinite,
            usup: infinite,
            kind: CurveType::OtherCurve,
            classification_policy: PointCurveClassification::default(),
            root_natures: Vec::new(),
            sq_dist: Vec::new(),
            direct_cache_3d: None,
        }
    }
}

impl<'a, T: ExtremaCurveTool> GGExtPC<'a, T> {
    /// `GGExtPC()`; `ExtPC::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Select the conic and spline result version before perform; `extrema.set_classification_policy(PointCurveClassification::LegacyV1)`.
    pub fn set_classification_policy(&mut self, policy: PointCurveClassification) {
        self.classification_policy = policy;
        self.ext_p_el_c.set_classification_policy(policy);
        self.done = false;
    }

    /// `GGExtPC(P, C, Uinf, Usup, TolF)` (the retained TolF default is 1e-10);
    /// `ExtPC::with_range(point, &adaptor, 0.0, 1.0, 1.0e-10)?`.
    pub fn with_range(
        point: T::Point,
        curve: &'a T::Curve,
        uinf: f64,
        usup: f64,
        tol_f: f64,
    ) -> Result<Self, Failure> {
        let mut extrema: Self = Self::new();
        extrema.initialize(curve, uinf, usup, tol_f)?;
        extrema.perform(point)?;
        Ok(extrema)
    }
    /// `GGExtPC(P, C, TolF)`: the whole curve range;
    /// `ExtPC::with_curve(point, &adaptor, 1.0e-10)?`.
    pub fn with_curve(point: T::Point, curve: &'a T::Curve, tol_f: f64) -> Result<Self, Failure> {
        let (uinf, usup) = (T::first_parameter(curve)?, T::last_parameter(curve)?);
        Self::with_range(point, curve, uinf, usup, tol_f)
    }
    /// `Initialize(C, Uinf, Usup, TolF)`: the parameter tolerance is the curve
    /// resolution of Precision::Confusion(); `extrema.initialize(&adaptor, 0.0, 1.0, 1.0e-10)?`.
    pub fn initialize(
        &mut self,
        curve: &'a T::Curve,
        uinf: f64,
        usup: f64,
        tol_f: f64,
    ) -> Result<(), Failure> {
        self.initialize_reference(CurveReference::Borrowed(curve), uinf, usup, tol_f)
    }
    pub(super) fn initialize_reference(
        &mut self,
        reference: CurveReference<'a, T::Curve>,
        uinf: f64,
        usup: f64,
        tol_f: f64,
    ) -> Result<(), Failure> {
        self.curve = Some(reference.clone());
        let curve = reference.get();
        self.uinf = uinf;
        self.int_uinf = uinf;
        self.usup = usup;
        self.int_usup = usup;
        self.tol_f = tol_f;
        self.tol_u = T::resolution(curve, precision::confusion())?;
        self.kind = T::get_type(curve)?;
        self.done = false;
        self.dist1 = f64::MAX;
        self.dist2 = f64::MAX;
        self.sample = 17;
        self.direct_cache_3d = None;
        Ok(())
    }
    /// `Perform(P)`; `extrema.perform(point)?`.
    pub fn perform(&mut self, point: T::Point) -> Result<(), Failure> {
        self.done = false;
        self.sq_dist.clear();
        self.points.clear();
        self.root_natures.clear();
        self.sample = 17;
        let reference = self
            .curve
            .clone()
            .ok_or_else(|| null_object("Extrema_GGExtPC::Perform()"))?;
        let curve = reference.get();
        self.end_distances(point, curve)?;
        let tol: f64 = precision::confusion();
        let (uinf, usup) = (self.uinf, self.usup);
        match self.kind {
            CurveType::Circle => {
                self.ext_p_el_c
                    .perform_circle(point, &T::circle(curve)?, tol, uinf, usup)?
            }
            CurveType::Ellipse => {
                self.ext_p_el_c
                    .perform_ellipse(point, &T::ellipse(curve)?, tol, uinf, usup)?
            }
            CurveType::Parabola => {
                self.ext_p_el_c
                    .perform_parabola(point, &T::parabola(curve)?, tol, uinf, usup)?
            }
            CurveType::Hyperbola => {
                self.ext_p_el_c
                    .perform_hyperbola(point, &T::hyperbola(curve)?, tol, uinf, usup)?
            }
            CurveType::Line => {
                self.ext_p_el_c
                    .perform_line(point, &T::line(curve)?, tol, uinf, usup)?
            }
            CurveType::BezierCurve => return self.perform_bezier(point, curve),
            CurveType::BSplineCurve => self.perform_bspline(point, curve)?,
            _ => self.perform_general(point, curve)?,
        }
        self.postprocess(point, curve)
    }
    // Pf, Pl and their square distances (RealLast() at an infinite end).
    fn end_distances(&mut self, point: T::Point, curve: &T::Curve) -> Result<(), Failure> {
        self.dist1 = f64::MAX;
        if !precision::is_infinite(self.uinf) {
            self.pf = T::value(curve, self.uinf)?;
            self.dist1 = point.square_distance_to(&self.pf);
        }
        self.dist2 = f64::MAX;
        if !precision::is_infinite(self.usup) {
            self.pl = T::value(curve, self.usup)?;
            self.dist2 = point.square_distance_to(&self.pl);
        }
        Ok(())
    }
    // Run native interval sampling first for exact OCCT root values, then supplement any
    // missed interior minima via certified Bernstein isolation under DifferentialV2 (#462).
    fn perform_bezier(&mut self, point: T::Point, curve: &T::Curve) -> Result<(), Failure> {
        let bezier = T::bezier(curve)?;
        let bezier_ref = bezier
            .get()
            .ok_or_else(|| null_object("Extrema_GGExtPC: Bezier()"))?;
        self.int_uinf = self.uinf;
        self.int_usup = self.usup;
        self.sample = bezier_ref.pole_count() * 2;
        self.ext_pc
            .initialize_reference(self.curve.clone().unwrap())?;
        self.interval_perform(point)?;
        if self.classification_policy == PointCurveClassification::CertifiedSplineV2 {
            let _ = spline_roots::perform_bezier_certified(self, point, curve, bezier_ref);
        }
        Ok(())
    }
}

impl<'a, T: ExtremaCurveTool> GGExtPC<'a, T> {
    // The range ends of the other curves (added when they touch the point), or the
    // closed-form extrema of the conics moved into the range.
    fn postprocess(&mut self, point: T::Point, curve: &T::Curve) -> Result<(), Failure> {
        let _ = point;
        let spline_like = matches!(
            self.kind,
            CurveType::BSplineCurve | CurveType::OffsetCurve | CurveType::OtherCurve
        );
        if spline_like {
            let sq_conf: f64 = precision::square_confusion();
            if self.dist1 < sq_conf || self.dist2 < sq_conf {
                self.add_touching_ends();
                self.done = true;
            }
            return Ok(());
        }
        let elementary = self.ext_p_el_c.point_extrema().clone();
        self.done = elementary.is_done();
        if !self.done {
            return Ok(());
        }
        for i in 1..=elementary.nb_ext()? {
            let mut pc: POnCurve<T::Point> = elementary.point(i)?;
            let u: f64 = self.periodic_parameter(curve, pc.parameter())?;
            if (u >= self.uinf - self.tol_u) && (u <= self.usup + self.tol_u) {
                pc.set_values(u, *elementary.point(i)?.value());
                self.sq_dist.push(elementary.square_distance(i)?);
                self.root_natures.push(elementary.classification(i)?);
                self.points.push(pc);
            }
        }
        Ok(())
    }
    // Prepends the first end and appends the last one when within
    // Precision::SquareConfusion() of the point and not already found.
    fn add_touching_ends(&mut self) {
        let (mut first_added, mut last_added) = (false, false);
        for point in &self.points {
            let u: f64 = point.parameter();
            if (u - self.uinf).abs() < self.tol_u {
                first_added = true;
            } else if (self.usup - u).abs() < self.tol_u {
                last_added = true;
            }
        }
        let sq_conf: f64 = precision::square_confusion();
        if !first_added && self.dist1 < sq_conf {
            self.sq_dist.insert(0, self.dist1);
            self.root_natures.insert(0, true.into());
            self.points.insert(0, POnCurve::new(self.uinf, self.pf));
        }
        if !last_added && self.dist2 < sq_conf {
            self.sq_dist.push(self.dist2);
            self.root_natures.push(true.into());
            self.points.push(POnCurve::new(self.usup, self.pl));
        }
    }
    // `ElCLib::InPeriod(U, myuinf, myuinf + Period)` on a periodic curve.
    fn periodic_parameter(&self, curve: &T::Curve, u: f64) -> Result<f64, Failure> {
        if T::is_periodic(curve)? {
            return Ok(elclib::in_period(
                u,
                self.uinf,
                self.uinf + T::period(curve)?,
            ));
        }
        Ok(u)
    }
    /// `IntervalPerform(P)` (protected): the roots on `[myintuinf, myintusup]` with
    /// `mysample` samples, each added once in the range.
    fn interval_perform(&mut self, point: T::Point) -> Result<(), Failure> {
        let range: (f64, f64) = (self.int_uinf, self.int_usup);
        self.ext_pc
            .initialize_sampling(self.sample, range, self.tol_u, self.tol_f);
        self.ext_pc.perform(point)?;
        self.done = self.ext_pc.is_done();
        if !self.done {
            return Ok(());
        }
        let reference = self
            .curve
            .clone()
            .ok_or_else(|| null_object("Extrema_GGExtPC::Perform()"))?;
        let curve = reference.get();
        for i in 1..=self.ext_pc.nb_ext()? {
            let pc: POnCurve<T::Point> = self.ext_pc.point(i)?;
            let u: f64 = self.periodic_parameter(curve, pc.parameter())?;
            if (u >= self.uinf - self.tol_u) && (u <= self.usup + self.tol_u) {
                let (sq_dist, is_min) = (self.ext_pc.square_distance(i)?, self.ext_pc.is_min(i)?);
                self.add_sol(u, *pc.value(), sq_dist, is_min);
            }
        }
        Ok(())
    }
    /// `AddSol(U, P, SqDist, IsMin)` (protected): appends unless a solution lies within
    /// the parameter tolerance.
    fn add_sol(&mut self, u: f64, point: T::Point, sq_dist: f64, is_min: bool) {
        self.add_classified_sol(u, point, sq_dist, is_min.into());
    }
    pub(super) fn add_classified_sol(
        &mut self,
        u: f64,
        point: T::Point,
        sq_dist: f64,
        nature: StationaryNature,
    ) {
        if self
            .points
            .iter()
            .any(|p| (p.parameter() - u).abs() <= self.tol_u)
        {
            return;
        }
        self.sq_dist.push(sq_dist);
        self.root_natures.push(nature);
        self.points.push(POnCurve::new(u, point));
    }
    // Appends one extremum without the duplicate test.
    fn push_extremum(&mut self, sq_dist: f64, is_min: bool, point: POnCurve<T::Point>) {
        self.sq_dist.push(sq_dist);
        self.root_natures.push(is_min.into());
        self.points.push(point);
    }
}

impl<T: ExtremaCurveTool> GGExtPC<'_, T> {
    /// Completed root search; local minimum classifications can remain unresolved.
    /// `extrema.is_done()`.
    pub fn is_done(&self) -> bool {
        self.done
    }
    /// `NbExt()`: not-done failure when not done; `extrema.nb_ext()?`.
    pub fn nb_ext(&self) -> Result<i32, Failure> {
        if !self.done {
            return Err(not_done("Extrema_GGExtPC::NbExt()"));
        }
        Ok(self.sq_dist.len() as i32)
    }
    /// `SquareDistance(N)`; index-range failure outside `[1, NbExt()]`;
    /// `extrema.square_distance(1)?`.
    pub fn square_distance(&self, n: i32) -> Result<f64, Failure> {
        let member: &str = "Extrema_GGExtPC::SquareDistance()";
        extremum_index(member, n, || self.nb_ext())?;
        sequence_value(member, &self.sq_dist, n)
    }
    /// Minimum flag; unresolved roots return their named classification error.
    /// `extrema.is_min(1)?`.
    pub fn is_min(&self, n: i32) -> Result<bool, Failure> {
        let member: &str = "Extrema_GGExtPC::IsMin()";
        extremum_index(member, n, || self.nb_ext())?;
        self.classification(n)?.minimum_flag()
    }
    /// Local evidence without discarding roots whose class is unresolved.
    /// `matches!(extrema.classification(1)?, StationaryNature::Minimum)`.
    pub fn classification(&self, n: i32) -> Result<StationaryNature, Failure> {
        let index = extremum_index("Extrema_GGExtPC::Classification()", n, || self.nb_ext())?;
        Ok(self.root_natures[index].clone())
    }
    /// `Point(N)`; `extrema.point(1)?.parameter()`.
    pub fn point(&self, n: i32) -> Result<POnCurve<T::Point>, Failure> {
        let member: &str = "Extrema_GGExtPC::Point()";
        extremum_index(member, n, || self.nb_ext())?;
        sequence_value(member, &self.points, n)
    }
    /// `TrimmedSquareDistances(dist1, dist2, P1, P2)`: the square distances to the
    /// range ends and the end points, as `(dist1, dist2, P1, P2)`;
    /// `extrema.trimmed_square_distances()`.
    pub fn trimmed_square_distances(&self) -> (f64, f64, T::Point, T::Point) {
        (self.dist1, self.dist2, self.pf, self.pl)
    }
}
