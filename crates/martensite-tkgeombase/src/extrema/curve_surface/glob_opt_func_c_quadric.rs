//! `GlobOptFuncCQuadric`: `F(t)`, the square distance from `C(t)` to a
//! trimmed quadric (its projection when inside the trimming, and its corners), false
//! outside the curve range or for another surface.
use crate::extrema::failures::null_object;
use crate::failure_capture::FailureCapture;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::native::std_min;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkmath::elclib;
use martensite_tkmath::elslib;
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};
use martensite_tkmath::gp::{
    Axis3, Circle3, Cone3, Cylinder3, Ellipse3, Hyperbola3, Line3, Parabola3, Plane3, Point3,
    Sphere3, Torus3, Transform3, Xyz,
};
use martensite_tkmath::math::{MultipleVarFunction, Vector};
use std::f64::consts::PI;

#[inline]
fn normalize_angle(mut angle: f64) -> f64 {
    const TWO_PI: f64 = PI + PI;
    while angle < -precision::computational() {
        angle += TWO_PI;
    }
    while angle > TWO_PI * (1.0 + f64::MIN_POSITIVE) {
        angle -= TWO_PI;
    }
    if angle < 0.0 { 0.0 } else { angle }
}

/// Precomputed local frame and trig constants for fast repeated Cone projection & evaluation
/// during global optimization (PSO).
#[derive(Clone, Copy, Debug)]
struct CachedCone {
    to_local: Transform3,
    x: Xyz,
    y: Xyz,
    z: Xyz,
    origin: Xyz,
    radius: f64,
    sin_a: f64,
    cos_a: f64,
    tan_a: f64,
}

impl CachedCone {
    fn from_cone(cone: Cone3) -> Self {
        let pos: Axis3 = cone.position();
        let semi_angle = cone.semi_angle();
        let (sin_a, cos_a) = martensite_cmath::sincos(semi_angle);
        Self {
            to_local: Transform3::transformation_to(pos),
            x: Xyz::from(pos.x_direction()),
            y: Xyz::from(pos.y_direction()),
            z: Xyz::from(pos.direction()),
            origin: pos.location().xyz(),
            radius: cone.ref_radius(),
            sin_a,
            cos_a,
            tan_a: martensite_cmath::tan(semi_angle),
        }
    }

    // Identical to `elslib::cone_parameters` + `elslib::cone_value`, skipping `proj`
    // reconstruction when `(u, v)` falls outside `[uf, ul] x [vf, vl]`.
    #[inline]
    fn point_if_inside(
        &self,
        point: Point3,
        (uf, ul): (f64, f64),
        (vf, vl): (f64, f64),
        shift_u: bool,
    ) -> Option<Point3> {
        let local = point.transformed(self.to_local);
        let (x, y, z) = (local.x(), local.y(), local.z());
        let raw_u = if x.abs() < f64::MIN_POSITIVE && y.abs() < f64::MIN_POSITIVE {
            0.0
        } else if -self.radius > z * self.tan_a {
            martensite_cmath::atan2(-y, -x)
        } else {
            martensite_cmath::atan2(y, x)
        };
        let u_norm = normalize_angle(raw_u);
        let u = if shift_u { u_norm + 2. * PI } else { u_norm };
        if !(u >= uf && u <= ul) {
            return None;
        }
        let (sin_un, cos_un) = martensite_cmath::sincos(u_norm);
        let v = self.sin_a * (x * cos_un + y * sin_un - self.radius) + self.cos_a * z;
        if !(v >= vf && v <= vl) {
            return None;
        }
        let (sin_u, cos_u) = if shift_u {
            martensite_cmath::sincos(u)
        } else {
            (sin_un, cos_un)
        };
        let ring = self.radius + v * self.sin_a;
        let height = v * self.cos_a;
        Some(Point3::from(
            self.x * (ring * cos_u) + self.y * (ring * sin_u) + self.z * height + self.origin,
        ))
    }

    #[inline]
    fn parameters(&self, point: Point3) -> (f64, f64) {
        let local = point.transformed(self.to_local);
        let (x, y, z) = (local.x(), local.y(), local.z());
        let raw_u = if x.abs() < f64::MIN_POSITIVE && y.abs() < f64::MIN_POSITIVE {
            0.0
        } else if -self.radius > z * self.tan_a {
            martensite_cmath::atan2(-y, -x)
        } else {
            martensite_cmath::atan2(y, x)
        };
        let u = normalize_angle(raw_u);
        let (sin_u, cos_u) = martensite_cmath::sincos(u);
        let v = self.sin_a * (x * cos_u + y * sin_u - self.radius) + self.cos_a * z;
        (u, v)
    }
}

/// Precomputed local frame for fast repeated Cylinder projection & evaluation during PSO.
#[derive(Clone, Copy, Debug)]
struct CachedCylinder {
    to_local: Transform3,
    x: Xyz,
    y: Xyz,
    z: Xyz,
    origin: Xyz,
    radius: f64,
}

impl CachedCylinder {
    fn from_cylinder(cyl: Cylinder3) -> Self {
        let pos: Axis3 = cyl.position();
        Self {
            to_local: Transform3::transformation_to(pos),
            x: Xyz::from(pos.x_direction()),
            y: Xyz::from(pos.y_direction()),
            z: Xyz::from(pos.direction()),
            origin: pos.location().xyz(),
            radius: cyl.radius(),
        }
    }

    #[inline]
    fn point_if_inside(
        &self,
        point: Point3,
        (uf, ul): (f64, f64),
        (vf, vl): (f64, f64),
        shift_u: bool,
    ) -> Option<Point3> {
        let local = point.transformed(self.to_local);
        let v = local.z();
        if !(v >= vf && v <= vl) {
            return None;
        }
        let u_norm = normalize_angle(martensite_cmath::atan2(local.y(), local.x()));
        let u = if shift_u { u_norm + 2. * PI } else { u_norm };
        if !(u >= uf && u <= ul) {
            return None;
        }
        let (sin_u, cos_u) = martensite_cmath::sincos(u);
        Some(Point3::from(
            self.x * (self.radius * cos_u)
                + self.y * (self.radius * sin_u)
                + self.z * v
                + self.origin,
        ))
    }

    #[inline]
    fn parameters(&self, point: Point3) -> (f64, f64) {
        let local = point.transformed(self.to_local);
        let u = normalize_angle(martensite_cmath::atan2(local.y(), local.x()));
        (u, local.z())
    }
}

/// Precomputed local frame for fast repeated Sphere projection & evaluation during PSO.
#[derive(Clone, Copy, Debug)]
struct CachedSphere {
    to_local: Transform3,
    x: Xyz,
    y: Xyz,
    z: Xyz,
    origin: Xyz,
    radius: f64,
}

impl CachedSphere {
    fn from_sphere(sphere: Sphere3) -> Self {
        let pos: Axis3 = sphere.position();
        Self {
            to_local: Transform3::transformation_to(pos),
            x: Xyz::from(pos.x_direction()),
            y: Xyz::from(pos.y_direction()),
            z: Xyz::from(pos.direction()),
            origin: pos.location().xyz(),
            radius: sphere.radius(),
        }
    }

    #[inline]
    fn point_if_inside(
        &self,
        point: Point3,
        (uf, ul): (f64, f64),
        (vf, vl): (f64, f64),
        shift_u: bool,
    ) -> Option<Point3> {
        let local = point.transformed(self.to_local);
        let (x, y, z) = (local.x(), local.y(), local.z());
        let planar = (x * x + y * y).sqrt();
        let (u_norm, v) = if planar < f64::MIN_POSITIVE {
            let v = if z > 0.0 {
                std::f64::consts::FRAC_PI_2
            } else {
                -std::f64::consts::FRAC_PI_2
            };
            (0.0, v)
        } else {
            (
                normalize_angle(martensite_cmath::atan2(y, x)),
                martensite_cmath::atan(z / planar),
            )
        };
        let u = if shift_u { u_norm + 2. * PI } else { u_norm };
        if !(u >= uf && u <= ul && v >= vf && v <= vl) {
            return None;
        }
        let (sin_v, cos_v) = martensite_cmath::sincos(v);
        let (sin_u, cos_u) = martensite_cmath::sincos(u);
        let ring = self.radius * cos_v;
        let height = self.radius * sin_v;
        Some(Point3::from(
            self.x * (ring * cos_u) + self.y * (ring * sin_u) + self.z * height + self.origin,
        ))
    }

    #[inline]
    fn parameters(&self, point: Point3) -> (f64, f64) {
        let local = point.transformed(self.to_local);
        let (x, y, z) = (local.x(), local.y(), local.z());
        let planar = (x * x + y * y).sqrt();
        if planar < f64::MIN_POSITIVE {
            let v = if z > 0.0 {
                std::f64::consts::FRAC_PI_2
            } else {
                -std::f64::consts::FRAC_PI_2
            };
            (0.0, v)
        } else {
            (
                normalize_angle(martensite_cmath::atan2(y, x)),
                martensite_cmath::atan(z / planar),
            )
        }
    }
}

/// Cached elementary 3D curve so PSO evaluations call `elclib` directly without
/// virtual dispatch or `GeomAdaptorCurve` lock acquisition (bit-for-bit identical).
#[derive(Clone, Copy, Debug)]
enum CachedCurve {
    Line(Line3),
    Circle(Circle3),
    Ellipse(Ellipse3),
    Hyperbola(Hyperbola3),
    Parabola(Parabola3),
}

impl CachedCurve {
    fn from_adaptor(curve: &dyn Adaptor3dCurve) -> Option<Self> {
        match curve.get_type().ok()? {
            CurveType::Line => curve.line().ok().map(Self::Line),
            CurveType::Circle => curve.circle().ok().map(Self::Circle),
            CurveType::Ellipse => curve.ellipse().ok().map(Self::Ellipse),
            CurveType::Hyperbola => curve.hyperbola().ok().map(Self::Hyperbola),
            CurveType::Parabola => curve.parabola().ok().map(Self::Parabola),
            _ => None,
        }
    }

    #[inline]
    fn value(self, u: f64) -> Point3 {
        match self {
            Self::Line(l) => elclib::line_value(u, l.position()),
            Self::Circle(c) => elclib::circle_value(u, c.position(), c.radius()),
            Self::Ellipse(e) => {
                elclib::ellipse_value(u, e.position(), e.major_radius(), e.minor_radius())
            }
            Self::Hyperbola(h) => {
                elclib::hyperbola_value(u, h.position(), h.major_radius(), h.minor_radius())
            }
            Self::Parabola(p) => elclib::parabola_value(u, p.position(), p.focal()),
        }
    }
}

/// The quadric of a function, `None` for another surface type (`mySType`).
#[derive(Clone, Copy, Debug)]
enum Quadric {
    Plane(Plane3),
    Cylinder(CachedCylinder),
    Cone(CachedCone),
    Sphere(CachedSphere),
    Torus(Torus3),
}

impl Quadric {
    // `ElSLib::Parameters(quadric, P, u, v)`.
    fn parameters(&self, point: Point3) -> (f64, f64) {
        match self {
            Quadric::Plane(s) => elslib::parameters(s, point),
            Quadric::Cylinder(c) => c.parameters(point),
            Quadric::Cone(c) => c.parameters(point),
            Quadric::Sphere(s) => s.parameters(point),
            Quadric::Torus(s) => elslib::parameters(s, point),
        }
    }
}

/// The trimmed quadric of LoadQuad.
struct LoadedQuadric<'a> {
    s: &'a dyn Adaptor3dSurface,
    quadric: Option<Quadric>,
    p_trim: [Point3; 4],
    uf: f64,
    ul: f64,
    vf: f64,
    vl: f64,
}

/// `GlobOptFuncCQuadric`; `GlobOptFuncCQuadric::with_surface(&curve, &surface)?`.
pub struct GlobOptFuncCQuadric<'a> {
    c: &'a dyn Adaptor3dCurve,
    cached_curve: Option<CachedCurve>,
    loaded: Option<LoadedQuadric<'a>>,
    tf: f64,
    tl: f64,
    failure: FailureCapture,
}

// The periodic range brought into `[0, 2 PI]` as LoadQuad does.
fn adjust_range(periodic: bool, (first, last): (f64, f64)) -> (f64, f64) {
    if !periodic {
        return (first, last);
    }
    let t_max: f64 = 2. * PI + precision::p_confusion();
    if first > t_max || first < -precision::p_confusion() || (last - first).abs() > t_max {
        let tolerance: f64 = std_min((last - first).abs() / 2., precision::p_confusion());
        return elclib::adjust_periodic(0., 2. * PI, tolerance, first, last);
    }
    (first, last)
}

impl<'a> GlobOptFuncCQuadric<'a> {
    /// `GlobOptFuncCQuadric(C, theTf, theTl)`: no quadric until LoadQuad
    /// (the retained members then read an unset pointer);
    /// `GlobOptFuncCQuadric::with_range(&curve, 0.0, 1.0)`.
    pub fn with_range(curve: &'a dyn Adaptor3dCurve, tf: f64, tl: f64) -> Self {
        Self {
            c: curve,
            cached_curve: CachedCurve::from_adaptor(curve),
            loaded: None,
            tf,
            tl,
            failure: FailureCapture::default(),
        }
    }
    /// `GlobOptFuncCQuadric(C)`: the curve range, no quadric;
    /// `GlobOptFuncCQuadric::new(&curve)?`.
    pub fn new(curve: &'a dyn Adaptor3dCurve) -> Result<Self, Failure> {
        Ok(Self::with_range(
            curve,
            curve.first_parameter()?,
            curve.last_parameter()?,
        ))
    }
    /// `GlobOptFuncCQuadric(C, S)`: the curve range and the whole quadric;
    /// `GlobOptFuncCQuadric::with_surface(&curve, &surface)?`.
    pub fn with_surface(
        curve: &'a dyn Adaptor3dCurve,
        surface: &'a dyn Adaptor3dSurface,
    ) -> Result<Self, Failure> {
        let mut function: Self = Self::new(curve)?;
        let u = (surface.first_u_parameter()?, surface.last_u_parameter()?);
        let v = (surface.first_v_parameter()?, surface.last_v_parameter()?);
        function.load_quad(surface, u, v)?;
        Ok(function)
    }
    /// `LoadQuad(S, theUf, theUl, theVf, theVl)`: the bounds (brought into
    /// `[0, 2 PI]` in a periodic direction), the corners and the quadric;
    /// `function.load_quad(&surface, (0., 1.), (0., 1.))?`.
    pub fn load_quad(
        &mut self,
        surface: &'a dyn Adaptor3dSurface,
        u: (f64, f64),
        v: (f64, f64),
    ) -> Result<(), Failure> {
        let (uf, ul) = adjust_range(surface.is_u_periodic()?, u);
        let (vf, vl) = adjust_range(surface.is_v_periodic()?, v);
        let p_trim: [Point3; 4] = [
            surface.value(uf, vf)?,
            surface.value(ul, vf)?,
            surface.value(ul, vl)?,
            surface.value(uf, vl)?,
        ];
        let quadric: Option<Quadric> = match surface.get_type()? {
            SurfaceType::Plane => Some(Quadric::Plane(surface.plane()?)),
            SurfaceType::Cylinder => Some(Quadric::Cylinder(CachedCylinder::from_cylinder(
                surface.cylinder()?,
            ))),
            SurfaceType::Cone => Some(Quadric::Cone(CachedCone::from_cone(surface.cone()?))),
            SurfaceType::Sphere => Some(Quadric::Sphere(CachedSphere::from_sphere(
                surface.sphere()?,
            ))),
            SurfaceType::Torus => Some(Quadric::Torus(surface.torus()?)),
            _ => None,
        };
        self.loaded = Some(LoadedQuadric {
            s: surface,
            quadric,
            p_trim,
            uf,
            ul,
            vf,
            vl,
        });
        Ok(())
    }
    /// `NbVariables()`: 1; `function.nb_variables()`.
    pub fn nb_variables(&self) -> i32 {
        1
    }
    fn loaded(&self) -> Result<&LoadedQuadric<'a>, Failure> {
        self.loaded
            .as_ref()
            .ok_or_else(|| null_object("Extrema_GlobOptFuncCQuadric - no quadric loaded"))
    }
    // The quadric parameters of `cp`, shifted by 2 PI beyond a 2 PI bound; None for
    // another surface.
    fn projection(&self, cp: Point3) -> Result<Option<(f64, f64)>, Failure> {
        let loaded = self.loaded()?;
        let Some(quadric) = loaded.quadric else {
            return Ok(None);
        };
        let (mut u, mut v) = quadric.parameters(cp);
        if !matches!(quadric, Quadric::Plane(_)) && loaded.ul > 2. * PI + precision::p_confusion() {
            u += 2. * PI;
        }
        if matches!(quadric, Quadric::Torus(_)) && loaded.vl > 2. * PI + precision::p_confusion() {
            v += 2. * PI;
        }
        Ok(Some((u, v)))
    }
    // The square distance to the projection when inside the bounds, else RealLast.
    fn inside_distance(&self, cp: Point3, (u, v): (f64, f64)) -> Result<Option<f64>, Failure> {
        let loaded = self.loaded()?;
        if u >= loaded.uf && u <= loaded.ul && v >= loaded.vf && v <= loaded.vl {
            return Ok(Some(cp.square_distance(&loaded.s.value(u, v)?)));
        }
        Ok(None)
    }
    // `value(ct, F)`.
    fn value_at(&self, ct: f64) -> Result<f64, Failure> {
        let cp: Point3 = match self.cached_curve {
            Some(cached) => cached.value(ct),
            None => self.c.value(ct)?,
        };
        let loaded = self.loaded()?;
        let mut f: f64 = f64::MAX;
        let shift_u = loaded.ul > 2. * PI + precision::p_confusion();
        match loaded.quadric {
            Some(Quadric::Plane(plane)) => {
                let (u, v) = elslib::parameters(&plane, cp);
                if u >= loaded.uf && u <= loaded.ul && v >= loaded.vf && v <= loaded.vl {
                    let proj = elslib::plane_value(u, v, plane.position());
                    f = std_min(f, cp.square_distance(&proj));
                }
            }
            Some(Quadric::Cone(cone)) => {
                if let Some(proj) = cone.point_if_inside(
                    cp,
                    (loaded.uf, loaded.ul),
                    (loaded.vf, loaded.vl),
                    shift_u,
                ) {
                    f = std_min(f, cp.square_distance(&proj));
                }
            }
            Some(Quadric::Cylinder(cyl)) => {
                if let Some(proj) =
                    cyl.point_if_inside(cp, (loaded.uf, loaded.ul), (loaded.vf, loaded.vl), shift_u)
                {
                    f = std_min(f, cp.square_distance(&proj));
                }
            }
            Some(Quadric::Sphere(sphere)) => {
                if let Some(proj) = sphere.point_if_inside(
                    cp,
                    (loaded.uf, loaded.ul),
                    (loaded.vf, loaded.vl),
                    shift_u,
                ) {
                    f = std_min(f, cp.square_distance(&proj));
                }
            }
            _ => {
                let Some(uv) = self.projection(cp)? else {
                    return Ok(precision::infinite());
                };
                if let Some(d) = self.inside_distance(cp, uv)? {
                    f = std_min(f, d);
                }
            }
        }
        for corner in &loaded.p_trim {
            f = std_min(f, cp.square_distance(corner));
        }
        Ok(f)
    }
    /// `Value(X, F)`: false outside the curve range or for an infinite value;
    /// `function.value(&x, &mut f)?`.
    pub fn value(&self, x: &Vector<'_>, f: &mut f64) -> Result<bool, Failure> {
        let ct: f64 = x[x.lower()];
        if !(ct >= self.tf && ct <= self.tl) {
            return Ok(false);
        }
        *f = self.value_at(ct)?;
        Ok(!precision::is_infinite(*f))
    }
    /// `QuadricParameters(theCT, theUV)`: the parameters of the point of the trimmed
    /// quadric nearest to `C(t)` (a corner when it is nearer); for another surface
    /// `(Uf, Ul)` as natively; `function.quadric_parameters(&t, &mut uv)?`.
    pub fn quadric_parameters(&self, ct: &Vector<'_>, uv: &mut Vector<'_>) -> Result<(), Failure> {
        let loaded = self.loaded()?;
        let uext: [f64; 4] = [loaded.uf, loaded.ul, loaded.ul, loaded.uf];
        let vext: [f64; 4] = [loaded.vf, loaded.vf, loaded.vl, loaded.vl];
        let cp: Point3 = self.c.value(ct[1])?;
        let Some((mut u, mut v)) = self.projection(cp)? else {
            (uv[1], uv[2]) = (loaded.uf, loaded.ul);
            return Ok(());
        };
        let mut f: f64 = f64::MAX;
        if let Some(d) = self.inside_distance(cp, (u, v))? {
            f = d;
        }
        for i in 0..4 {
            let fi: f64 = cp.square_distance(&loaded.p_trim[i]);
            if fi < f {
                f = fi;
                (u, v) = (uext[i], vext[i]);
            }
        }
        (uv[1], uv[2]) = (u, v);
        Ok(())
    }
    /// The first failure a math callback kept since the last call;
    /// `function.take_failure()?`.
    pub fn take_failure(&mut self) -> Result<(), Failure> {
        self.failure.take()
    }
}

impl MultipleVarFunction for GlobOptFuncCQuadric<'_> {
    fn variables(&self) -> i32 {
        1
    }
    fn value(&mut self, point: &Vector<'_>, value: &mut f64) -> bool {
        let result = GlobOptFuncCQuadric::value(self, point, value);
        self.failure.keep(result).unwrap_or(false)
    }
}
