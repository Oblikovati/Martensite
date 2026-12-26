//! Asymmetric two-setback fillet function between two surfaces along a guide (#699):
//! contact points at distances `(d1, d2)` in the normal plane of the guide, connected by
//! a section curve (elliptic quadratic for `Circular`, conic, G2 quartic, or custom planar
//! rational Bezier profile) in the corner tangent triangle `(P1, T, P2)`.
use super::Corde;
use super::gen_chamfer::{
    ChamferEquations, GenChamferCore, chamfer_tangent, put_tangents_2d, uv_of,
    value_then_derivatives,
};
use super::law_poles::{
    elliptic_apex_weight, from_origin, law_degree, law_poles_from_triangle, law_weights, write_d0,
    write_d1,
};
use super::linalg::{matrix, mset, vector, vget, vset};
use super::package::live_surface;
use super::section_jet::VectorJet;
use super::section_law::{SectionLaw, section_law_decline};
use super::two_surfaces::point_parameters;
use crate::blend::{
    BlendAppFunction, BlendFunction, BlendPoint, SectionEndFrames, SectionPoles,
    function_nb_variables, function_pnt1, function_pnt2, function_section_d2,
};
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::arrays::put;
use martensite_tkg2d::geom2d::native::std_min;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkgeomalgo::geom_fill::ArcPolesD1;
use martensite_tkgeombase::approx::{SweepD1, SweepD2};
use martensite_tkgeombase::failure_capture::FailureCapture;
use martensite_tkmath::geom_abs::{Shape, SurfaceType};
use martensite_tkmath::gp::{Point2, Point3, Vector2, Vector3};
use martensite_tkmath::math::{FunctionSet, FunctionSetWithDerivatives, Matrix, Vector};

/// Fallback minimal apex weight when no elliptic section has been recorded yet.
const FALLBACK_MIN_APEX_WEIGHT: f64 = 0.1;

/// Corner tangent triangle `(P1, T, P2)` in the normal section plane.
struct SectionTriangle {
    p1: Vector3,
    t: Vector3,
    p2: Vector3,
    t1: Vector3,
    t2: Vector3,
    nplan: Vector3,
    denom: f64,
}

/// Asymmetric two-setback fillet function between two surfaces along a guide (#699).
///
/// The contact points sit at distances `d1` on surface 1 and `d2` on surface 2 from the
/// guide point in its normal plane (solved by the same 4x4 chord system as [`super::Chamfer`]),
/// and the section spans the corner tangent triangle `(P1, T, P2)` according to the configured
/// [`SectionLaw`].
///
/// ```ignore
/// let mut func = AsymFillet::new(&s1, &s2, &guide);
/// func.set_distances(1.0, 3.0, 1);
/// func.set_section_law(SectionLaw::Circular);
/// ```
pub struct AsymFillet {
    core: GenChamferCore,
    corde1: Corde,
    corde2: Corde,
    d1: f64,
    d2: f64,
    law: SectionLaw,
    max_section_size: f64,
    min_apex_weight: f64,
    capture: FailureCapture,
}

impl AsymFillet {
    /// Creates an asymmetric fillet function on `s1`, `s2` along guide `cg`;
    /// `AsymFillet::new(&s1, &s2, &guide)`.
    pub fn new(
        s1: &Handle<dyn Adaptor3dSurface>,
        s2: &Handle<dyn Adaptor3dSurface>,
        cg: &Handle<dyn Adaptor3dCurve>,
    ) -> Self {
        Self {
            core: GenChamferCore::new(s1, s2, cg),
            corde1: Corde::new(s1, cg),
            corde2: Corde::new(s2, cg),
            d1: 0.0,
            d2: 0.0,
            law: SectionLaw::Circular,
            max_section_size: 0.0,
            min_apex_weight: f64::MAX,
            capture: FailureCapture::default(),
        }
    }

    /// Sets the setback distances `(dist1, dist2)` on surfaces `(1, 2)` and the side `choix`;
    /// `func.set_distances(1.0, 3.0, 1)`.
    pub fn set_distances(&mut self, dist1: f64, dist2: f64, choix: i32) {
        self.d1 = dist1;
        self.d2 = dist2;
        self.corde1.set_dist(dist1);
        self.corde2.set_dist(dist2);
        self.core.choix = choix;
        self.max_section_size = self.max_section_size.max(dist1.abs() + dist2.abs());
    }

    /// Sets the section law evaluated inside the corner tangent triangle `(P1, T, P2)`;
    /// `func.set_section_law(SectionLaw::CustomPlanar(profile))`.
    pub fn set_section_law(&mut self, law: SectionLaw) {
        self.law = law;
    }

    /// Computes the corner tangent triangle `(P1, T, P2)` in the normal plane at `uv`.
    fn section_triangle(&self, uv: [f64; 4]) -> Result<SectionTriangle, Failure> {
        let d1 = live_surface(&self.core.surf1)?.d1(uv[0], uv[1])?;
        let d2 = live_surface(&self.core.surf2)?.d1(uv[2], uv[3])?;
        let n1 = d1.d1u.crossed(d1.d1v);
        let n2 = d2.d1u.crossed(d2.d1v);
        let nplan = self.corde1.n_plan();
        let (t1, t2) = (n1.crossed(nplan), n2.crossed(nplan));
        let denom = t1.crossed(t2).dot(nplan);
        let scale = t1.magnitude() * t2.magnitude();
        if scale <= f64::EPSILON || denom.abs() <= f64::EPSILON * scale {
            return Err(section_law_decline(&format!(
                "parallel section tangents in AsymFillet: |t1 x t2 . nplan| = {}, scale = {}, expected non-tangent faces",
                denom.abs(),
                scale
            )));
        }
        let s = Vector3::between(d1.point, d2.point).crossed(t2).dot(nplan) / denom;
        let (p1, p2) = (from_origin(d1.point), from_origin(d2.point));
        Ok(SectionTriangle {
            p1,
            t: p1 + t1 * s,
            p2,
            t1,
            t2,
            nplan,
            denom,
        })
    }

    /// Records the observed section polygon length and minimal elliptic apex weight.
    fn record_section_bounds(&mut self, sol: &Vector<'_>) {
        let Ok(uv) = uv_of(sol) else {
            return;
        };
        let Ok(tri) = self.section_triangle(uv) else {
            return;
        };
        let poly_len = (tri.t - tri.p1).magnitude() + (tri.p2 - tri.t).magnitude();
        if poly_len > self.max_section_size {
            self.max_section_size = poly_len;
        }
        if self.law.is_circular()
            && let Ok(w) = elliptic_apex_weight(tri.p1, tri.t, tri.p2)
            && w < self.min_apex_weight
        {
            self.min_apex_weight = w;
        }
    }

    /// Whether both faces are planar and the guide plane normal is constant here.
    fn is_planar_straight(&self) -> Result<bool, Failure> {
        let (s1, s2) = (
            live_surface(&self.core.surf1)?,
            live_surface(&self.core.surf2)?,
        );
        Ok(s1.get_type()? == SurfaceType::Plane
            && s2.get_type()? == SurfaceType::Plane
            && self.corde1.dn_plan().magnitude() <= precision::confusion())
    }
}

/// Splits a 4-vector `(u1, v1, u2, v2)` into two 2-vectors `[1, 2]`.
fn split(x: &Vector<'_>) -> Result<(Vector<'static>, Vector<'static>), Failure> {
    let (mut x1, mut x2) = (vector(2)?, vector(2)?);
    vset(&mut x1, 1, vget(x, 1)?)?;
    vset(&mut x1, 2, vget(x, 2)?)?;
    vset(&mut x2, 1, vget(x, 3)?)?;
    vset(&mut x2, 2, vget(x, 4)?)?;
    Ok((x1, x2))
}

/// Copies a 2x2 Jacobian block into the diagonal half of a 4x4 matrix, zeroing the off-block.
fn put_block(
    d: &mut Matrix<'_>,
    block: &Matrix<'_>,
    (offset, zero): (i32, i32),
) -> Result<(), Failure> {
    for i in 1..3 {
        for j in 1..3 {
            let value = *block.value(i, j)?;
            mset(d, i + offset, j + offset, value)?;
            mset(d, i + offset, j + zero, 0.)?;
        }
    }
    Ok(())
}

/// Writes the two surface UV points into `poles2d`.
fn put_2d(poles2d: &mut Array1<'_, Point2>, uv: [f64; 4]) -> Result<(), Failure> {
    let (low, upp) = (poles2d.lower(), poles2d.upper());
    put(poles2d, low, Point2::new(uv[0], uv[1]))?;
    put(poles2d, upp, Point2::new(uv[2], uv[3]))
}

impl ChamferEquations for AsymFillet {
    fn chamfer_core(&self) -> &GenChamferCore {
        &self.core
    }

    fn try_value(&mut self, x: &Vector<'_>, f: &mut Vector<'_>) -> Result<bool, Failure> {
        let (x1, x2) = split(x)?;
        let mut part = vector(2)?;
        self.corde1.value(&x1, &mut part)?;
        vset(f, 1, vget(&part, 1)?)?;
        vset(f, 2, vget(&part, 2)?)?;
        self.corde2.value(&x2, &mut part)?;
        vset(f, 3, vget(&part, 1)?)?;
        vset(f, 4, vget(&part, 2)?)?;
        Ok(true)
    }

    fn try_derivatives(&mut self, x: &Vector<'_>, d: &mut Matrix<'_>) -> Result<bool, Failure> {
        let (x1, x2) = split(x)?;
        let mut block = matrix(2, 2)?;
        self.corde1.derivatives(&x1, &mut block)?;
        put_block(d, &block, (0, 2))?;
        self.corde2.derivatives(&x2, &mut block)?;
        put_block(d, &block, (2, 0))?;
        Ok(true)
    }

    fn try_values(
        &mut self,
        x: &Vector<'_>,
        f: &mut Vector<'_>,
        d: &mut Matrix<'_>,
    ) -> Result<bool, Failure> {
        value_then_derivatives(self, x, f, d)
    }
}

impl FunctionSet for AsymFillet {
    fn variables(&self) -> i32 {
        function_nb_variables()
    }
    fn equations(&self) -> i32 {
        4
    }
    fn value(&mut self, point: &Vector<'_>, residual: &mut Vector<'_>) -> bool {
        let result = self.try_value(point, residual);
        self.capture.keep(result).unwrap_or(false)
    }
}

impl FunctionSetWithDerivatives for AsymFillet {
    fn derivatives(&mut self, point: &Vector<'_>, jacobian: &mut Matrix<'_>) -> bool {
        let result = self.try_derivatives(point, jacobian);
        self.capture.keep(result).unwrap_or(false)
    }
    fn values(
        &mut self,
        point: &Vector<'_>,
        residual: &mut Vector<'_>,
        jacobian: &mut Matrix<'_>,
    ) -> bool {
        let result = self.try_values(point, residual, jacobian);
        self.capture.keep(result).unwrap_or(false)
    }
}

impl BlendFunction for AsymFillet {
    fn point_on_s1(&self) -> Point3 {
        self.corde1.point_on_s()
    }
    fn point_on_s2(&self) -> Point3 {
        self.corde2.point_on_s()
    }
    fn is_tangency_point(&self) -> bool {
        self.corde1.is_tangency_point() && self.corde2.is_tangency_point()
    }
    fn tangent_on_s1(&self) -> Result<Vector3, Failure> {
        self.corde1.tangent_on_s()
    }
    fn tangent2d_on_s1(&self) -> Result<Vector2, Failure> {
        self.corde1.tangent2d_on_s()
    }
    fn tangent_on_s2(&self) -> Result<Vector3, Failure> {
        self.corde2.tangent_on_s()
    }
    fn tangent2d_on_s2(&self) -> Result<Vector2, Failure> {
        self.corde2.tangent2d_on_s()
    }
    fn tangent(&self, u1: f64, v1: f64, u2: f64, v2: f64) -> Result<SectionEndFrames, Failure> {
        chamfer_tangent(&self.core, self.corde1.n_plan(), [u1, v1, u2, v2])
    }
}

impl BlendAppFunction for AsymFillet {
    fn take_failure(&mut self) -> Result<(), Failure> {
        self.capture.take()
    }
    fn set_param(&mut self, param: f64) -> Result<(), Failure> {
        self.corde1.set_param(param)?;
        self.corde2.set_param(param)
    }
    fn set_interval(&mut self, _first: f64, _last: f64) -> Result<(), Failure> {
        Ok(())
    }
    fn get_tolerance(&self, tolerance: &mut Vector<'_>, tol: f64) -> Result<(), Failure> {
        self.core.get_tolerance(tolerance, tol)
    }
    fn get_bounds(&self, inf: &mut Vector<'_>, sup: &mut Vector<'_>) -> Result<(), Failure> {
        self.core.get_bounds(inf, sup)
    }
    fn is_solution(&mut self, sol: &Vector<'_>, tol: f64) -> Result<bool, Failure> {
        let (sol1, sol2) = split(sol)?;
        let issol = self.corde1.is_solution(&sol1, tol)? && self.corde2.is_solution(&sol2, tol)?;
        self.core.tol = tol;
        if issol {
            let distance = self.corde1.point_on_s().distance(&self.corde2.point_on_s());
            self.core.distmin = std_min(self.core.distmin, distance);
            self.record_section_bounds(sol);
        }
        Ok(issol)
    }
    fn get_minimal_distance(&self) -> Result<f64, Failure> {
        Ok(self.core.distmin)
    }
    fn pnt1(&self) -> Point3 {
        function_pnt1(self)
    }
    fn pnt2(&self) -> Point3 {
        function_pnt2(self)
    }
    fn is_rational(&self) -> Result<bool, Failure> {
        Ok(match &self.law {
            SectionLaw::Circular | SectionLaw::Conic(_) => true,
            SectionLaw::CurvatureContinuous => false,
            SectionLaw::CustomPlanar(profile) => profile.is_rational(),
        })
    }
    fn get_section_size(&self) -> Result<f64, Failure> {
        Ok(self.max_section_size.max(self.d1.abs() + self.d2.abs()))
    }
    fn get_minimal_weight(&self, weights: &mut Array1<'_, f64>) -> Result<(), Failure> {
        if self.law.is_circular() {
            let w_min = if self.min_apex_weight < f64::MAX {
                self.min_apex_weight
            } else {
                FALLBACK_MIN_APEX_WEIGHT
            };
            for (i, w) in (weights.lower()..).zip([1.0, w_min, 1.0]) {
                put(weights, i, w)?;
            }
            return Ok(());
        }
        for (i, w) in (weights.lower()..).zip(law_weights(&self.law)) {
            put(weights, i, w)?;
        }
        Ok(())
    }
    fn nb_intervals(&self, shape: Shape) -> Result<i32, Failure> {
        self.core.nb_intervals(shape)
    }
    fn intervals(&self, bounds: &mut Array1<'_, f64>, shape: Shape) -> Result<(), Failure> {
        self.core.intervals(bounds, shape)
    }
    fn get_shape(&mut self) -> Result<(i32, i32, i32, i32), Failure> {
        let degree = law_degree(&self.law).unwrap_or(2);
        Ok((degree + 1, 2, degree, 2))
    }
    fn get_tolerance_3d(
        &self,
        bound_tol: f64,
        surf_tol: f64,
        _angle_tol: f64,
        tol3d: &mut Vector<'_>,
        tol1d: &mut Vector<'_>,
    ) -> Result<(), Failure> {
        tol1d.init(surf_tol);
        tol3d.init(surf_tol);
        vset(tol3d, tol3d.lower(), std_min(surf_tol, bound_tol))?;
        vset(tol3d, tol3d.upper(), std_min(surf_tol, bound_tol))
    }
    fn knots(&mut self, knots: &mut Array1<'_, f64>) -> Result<(), Failure> {
        put(knots, knots.lower(), 0.)?;
        put(knots, knots.upper(), 1.)
    }
    fn mults(&mut self, mults: &mut Array1<'_, i32>) -> Result<(), Failure> {
        let degree = law_degree(&self.law).unwrap_or(2);
        put(mults, mults.lower(), degree + 1)?;
        put(mults, mults.upper(), degree + 1)
    }
    fn section_d1(&mut self, point: &BlendPoint, values: SweepD1<'_, '_>) -> Result<bool, Failure> {
        let sol = point_parameters(point)?;
        self.set_param(point.parameter())?;
        let (mut valsol, mut gradsol) = (vector(4)?, matrix(4, 4)?);
        self.try_values(&sol, &mut valsol, &mut gradsol)?;
        self.is_solution(&sol, self.core.tol)?;
        let uv = uv_of(&sol)?;
        put_2d(values.poles2d, uv)?;
        let istgt = self.is_tangency_point();
        if !istgt {
            put_tangents_2d(
                self,
                values.d_poles2d,
                values.poles2d.lower(),
                values.poles2d.upper(),
            )?;
        }
        let tri = self.section_triangle(uv)?;
        if !istgt && self.is_planar_straight()? {
            let (dp1, dp2) = (self.tangent_on_s1()?, self.tangent_on_s2()?);
            let ds = (dp2 - dp1).crossed(tri.t2).dot(tri.nplan) / tri.denom;
            let dt = dp1 + tri.t1 * ds;
            let jet = |v, d1| VectorJet {
                v,
                d1,
                d2: Vector3::default(),
            };
            let lp = law_poles_from_triangle(
                &self.law,
                jet(tri.p1, dp1),
                jet(tri.t, dt),
                jet(tri.p2, dp2),
            )?;
            return write_d1(
                &lp,
                ArcPolesD1 {
                    poles: values.poles,
                    d_poles: values.d_poles,
                    weights: values.weights,
                    d_weights: values.d_weights,
                },
            );
        }
        let lp = law_poles_from_triangle(
            &self.law,
            VectorJet::constant(tri.p1),
            VectorJet::constant(tri.t),
            VectorJet::constant(tri.p2),
        )?;
        write_d0(&lp, values.poles, values.weights)?;
        Ok(false)
    }
    fn section(
        &mut self,
        point: &BlendPoint,
        values: SectionPoles<'_, '_, '_, '_>,
    ) -> Result<(), Failure> {
        let x = point_parameters(point)?;
        let uv = uv_of(&x)?;
        put_2d(values.poles2d, uv)?;
        self.set_param(point.parameter())?;
        let mut f = vector(4)?;
        self.try_value(&x, &mut f)?;
        let tri = self.section_triangle(uv)?;
        let lp = law_poles_from_triangle(
            &self.law,
            VectorJet::constant(tri.p1),
            VectorJet::constant(tri.t),
            VectorJet::constant(tri.p2),
        )?;
        write_d0(&lp, values.poles, values.weights)
    }
    fn section_d2(
        &mut self,
        _point: &BlendPoint,
        _values: SweepD2<'_, '_>,
    ) -> Result<bool, Failure> {
        Ok(function_section_d2())
    }
    fn resolution(&self, index: i32, tol: f64) -> Result<(f64, f64), Failure> {
        self.core.resolution(index, tol)
    }
}
