//! `GlobOptFuncCS`: `F(cu, su, sv) = |C(cu) - S(su, sv)|²` with its gradient
//! and Hessian (natively the half gradient and half Hessian), false outside the
//! curve and surface bounds.
use crate::failure_capture::FailureCapture;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::{GeomSurfaceD1, GeomSurfaceD2};
use martensite_tkg3d::geom_adaptor::DirectCurveEval3d;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkmath::math::{
    Matrix, MultipleVarFunction, MultipleVarFunctionWithGradient, MultipleVarFunctionWithHessian,
    Vector,
};

#[derive(Clone, Copy)]
enum SurfaceShareD0 {
    Always,
    Interior([f64; 4]),
    Separate,
}

impl SurfaceShareD0 {
    fn of(surface: &dyn Adaptor3dSurface, bounds: Option<[f64; 6]>) -> Self {
        match surface.get_type() {
            Ok(SurfaceType::Plane) => Self::Always,
            Ok(SurfaceType::BezierSurface)
                if surface.is_u_rational() == Ok(false) && surface.is_v_rational() == Ok(false) =>
            {
                Self::Always
            }
            Ok(SurfaceType::BSplineSurface)
                if surface.is_u_rational() == Ok(false) && surface.is_v_rational() == Ok(false) =>
            {
                bounds.map_or(Self::Separate, |b| Self::Interior([b[2], b[3], b[4], b[5]]))
            }
            _ => Self::Separate,
        }
    }

    #[inline]
    fn shares(self, su: f64, sv: f64) -> bool {
        match self {
            Self::Always => true,
            Self::Interior([u1, u2, v1, v2]) => su != u1 && su != u2 && sv != v1 && sv != v2,
            Self::Separate => false,
        }
    }
}

/// `GlobOptFuncCS`; `GlobOptFuncCS::new(&curve, &surface)`.
pub struct GlobOptFuncCS<'a> {
    c: &'a dyn Adaptor3dCurve,
    s: &'a dyn Adaptor3dSurface,
    bounds: Option<[f64; 6]>,
    direct_c: Option<DirectCurveEval3d>,
    s_share_d0: SurfaceShareD0,
    failure: FailureCapture,
}

impl<'a> GlobOptFuncCS<'a> {
    /// `GlobOptFuncCS(C, S)`; `GlobOptFuncCS::new(&curve, &surface)`.
    pub fn new(curve: &'a dyn Adaptor3dCurve, surface: &'a dyn Adaptor3dSurface) -> Self {
        let bounds = read_cs_bounds(curve, surface);
        Self {
            c: curve,
            s: surface,
            bounds,
            direct_c: DirectCurveEval3d::from_adaptor(curve),
            s_share_d0: SurfaceShareD0::of(surface, bounds),
            failure: FailureCapture::default(),
        }
    }

    /// `NbVariables()`: 3; `function.nb_variables()`.
    pub fn nb_variables(&self) -> i32 {
        3
    }

    #[inline]
    fn check_input_data(&self, x: &Vector<'_>) -> Result<Option<(f64, f64, f64)>, Failure> {
        let start: i32 = x.lower();
        let (cu, su, sv) = (x[start], x[start + 1], x[start + 2]);
        if let Some([cu1, cu2, su1, su2, sv1, sv2]) = self.bounds {
            let inside = cu >= cu1 && cu <= cu2 && su >= su1 && su <= su2 && sv >= sv1 && sv <= sv2;
            return Ok(inside.then_some((cu, su, sv)));
        }
        let inside: bool = cu >= self.c.first_parameter()?
            && cu <= self.c.last_parameter()?
            && su >= self.s.first_u_parameter()?
            && su <= self.s.last_u_parameter()?
            && sv >= self.s.first_v_parameter()?
            && sv <= self.s.last_v_parameter()?;
        Ok(inside.then_some((cu, su, sv)))
    }

    #[inline]
    fn curve_d0(&self, cu: f64) -> Result<Point3, Failure> {
        match &self.direct_c {
            Some(direct) => direct.d0(cu),
            None => self.c.value(cu),
        }
    }

    fn curve_d1_with_d0(&self, cu: f64) -> Result<(Point3, (Point3, Vector3)), Failure> {
        if let Some(direct) = &self.direct_c {
            let (p0, p1, v1) = direct.d1_with_d0(cu)?;
            return Ok((p0, (p1, v1)));
        }
        Ok((self.c.value(cu)?, self.c.d1(cu)?))
    }

    fn curve_d2_with_d0(&self, cu: f64) -> Result<(Point3, (Point3, Vector3, Vector3)), Failure> {
        if let Some(direct) = &self.direct_c {
            let (p0, p2, v1, v2) = direct.d2_with_d0(cu)?;
            return Ok((p0, (p2, v1, v2)));
        }
        Ok((self.c.value(cu)?, self.c.d2(cu)?))
    }

    fn surface_d0_from(&self, su: f64, sv: f64, point: Point3) -> Result<Point3, Failure> {
        if self.s_share_d0.shares(su, sv) {
            return Ok(point);
        }
        self.s.value(su, sv)
    }

    /// `Value(X, F)`; `function.value(&x, &mut f)?`.
    pub fn value(&self, x: &Vector<'_>, f: &mut f64) -> Result<bool, Failure> {
        let Some((cu, su, sv)) = self.check_input_data(x)? else {
            return Ok(false);
        };
        *f = self.curve_d0(cu)?.square_distance(&self.s.value(su, sv)?);
        Ok(true)
    }

    /// `Gradient(X, G)`; `function.gradient(&x, &mut g)?`.
    pub fn gradient(&self, x: &Vector<'_>, g: &mut Vector<'_>) -> Result<bool, Failure> {
        let Some((cu, su, sv)) = self.check_input_data(x)? else {
            return Ok(false);
        };
        let (_, cd1) = self.curve_d1_with_d0(cu)?;
        let s: GeomSurfaceD1 = self.s.d1(su, sv)?;
        write_cs_gradient(cd1, (s.point, s.d1u, s.d1v), g);
        Ok(true)
    }

    /// `Values(X, F, G)`; `function.values(&x, &mut f, &mut g)?`.
    pub fn values(&self, x: &Vector<'_>, f: &mut f64, g: &mut Vector<'_>) -> Result<bool, Failure> {
        let Some((cu, su, sv)) = self.check_input_data(x)? else {
            return Ok(false);
        };
        let (cd0, cd1) = self.curve_d1_with_d0(cu)?;
        let s: GeomSurfaceD1 = self.s.d1(su, sv)?;
        let sd0 = self.surface_d0_from(su, sv, s.point)?;
        *f = cd0.square_distance(&sd0);
        write_cs_gradient(cd1, (s.point, s.d1u, s.d1v), g);
        Ok(true)
    }

    /// `Values(X, F, G, H)`; `function.values_hessian(&x, &mut f, &mut g, &mut h)?`.
    pub fn values_hessian(
        &self,
        x: &Vector<'_>,
        f: &mut f64,
        g: &mut Vector<'_>,
        h: &mut Matrix<'_>,
    ) -> Result<bool, Failure> {
        let Some((cu, su, sv)) = self.check_input_data(x)? else {
            return Ok(false);
        };
        let (cd0, cd2) = self.curve_d2_with_d0(cu)?;
        let s: GeomSurfaceD2 = self.s.d2(su, sv)?;
        let sd0 = self.surface_d0_from(su, sv, s.point)?;
        *f = cd0.square_distance(&sd0);
        write_cs_gradient((cd2.0, cd2.1), (s.point, s.d1u, s.d1v), g);
        write_cs_hessian(cd2, &s, h);
        Ok(true)
    }

    /// The first failure a math callback kept since the last call;
    /// `function.take_failure()?`.
    pub fn take_failure(&mut self) -> Result<(), Failure> {
        self.failure.take()
    }
}

fn read_cs_bounds(c: &dyn Adaptor3dCurve, s: &dyn Adaptor3dSurface) -> Option<[f64; 6]> {
    Some([
        c.first_parameter().ok()?,
        c.last_parameter().ok()?,
        s.first_u_parameter().ok()?,
        s.last_u_parameter().ok()?,
        s.first_v_parameter().ok()?,
        s.last_v_parameter().ok()?,
    ])
}

fn write_cs_gradient(
    (cd0, cd1): (Point3, Vector3),
    (sd0, sd1u, sd1v): (Point3, Vector3, Vector3),
    g: &mut Vector<'_>,
) {
    let (dx, dy, dz) = (cd0.x() - sd0.x(), cd0.y() - sd0.y(), cd0.z() - sd0.z());
    g[1] = dx * cd1.x() + dy * cd1.y() + dz * cd1.z();
    g[2] = -dx * sd1u.x() - dy * sd1u.y() - dz * sd1u.z();
    g[3] = -dx * sd1v.x() - dy * sd1v.y() - dz * sd1v.z();
}

fn write_cs_hessian(
    (cd0, cd1, cd2): (Point3, Vector3, Vector3),
    s: &GeomSurfaceD2,
    h: &mut Matrix<'_>,
) {
    let p = s.point;
    let (dx, dy, dz) = (cd0.x() - p.x(), cd0.y() - p.y(), cd0.z() - p.z());
    h[(1, 1)] = cd1.x() * cd1.x()
        + cd1.y() * cd1.y()
        + cd1.z() * cd1.z()
        + dx * cd2.x()
        + dy * cd2.y()
        + dz * cd2.z();
    h[(1, 2)] = -cd1.x() * s.d1u.x() - cd1.y() * s.d1u.y() - cd1.z() * s.d1u.z();
    h[(1, 3)] = -cd1.x() * s.d1v.x() - cd1.y() * s.d1v.y() - cd1.z() * s.d1v.z();
    (h[(2, 1)], h[(3, 1)]) = (h[(1, 2)], h[(1, 3)]);
    write_cs_surface_hessian((dx, dy, dz), s, h);
}

fn write_cs_surface_hessian((dx, dy, dz): (f64, f64, f64), s: &GeomSurfaceD2, h: &mut Matrix<'_>) {
    let (sd1u, sd1v) = (s.d1u, s.d1v);
    h[(2, 2)] = sd1u.x() * sd1u.x() + sd1u.y() * sd1u.y() + sd1u.z() * sd1u.z()
        - dx * s.d2u.x()
        - dy * s.d2u.y()
        - dz * s.d2u.z();
    h[(2, 3)] = sd1u.x() * sd1v.x() + sd1u.y() * sd1v.y() + sd1u.z() * sd1v.z()
        - dx * s.d2uv.x()
        - dy * s.d2uv.y()
        - dz * s.d2uv.z();
    h[(3, 2)] = h[(2, 3)];
    h[(3, 3)] = sd1v.x() * sd1v.x() + sd1v.y() * sd1v.y() + sd1v.z() * sd1v.z()
        - dx * s.d2v.x()
        - dy * s.d2v.y()
        - dz * s.d2v.z();
}

impl MultipleVarFunction for GlobOptFuncCS<'_> {
    fn variables(&self) -> i32 {
        3
    }
    fn value(&mut self, point: &Vector<'_>, value: &mut f64) -> bool {
        let result = GlobOptFuncCS::value(self, point, value);
        self.failure.keep(result).unwrap_or(false)
    }
}

impl MultipleVarFunctionWithGradient for GlobOptFuncCS<'_> {
    fn gradient(&mut self, point: &Vector<'_>, gradient: &mut Vector<'_>) -> bool {
        let result = GlobOptFuncCS::gradient(self, point, gradient);
        self.failure.keep(result).unwrap_or(false)
    }
    fn values(&mut self, point: &Vector<'_>, value: &mut f64, gradient: &mut Vector<'_>) -> bool {
        let result = GlobOptFuncCS::values(self, point, value, gradient);
        self.failure.keep(result).unwrap_or(false)
    }
}

impl MultipleVarFunctionWithHessian for GlobOptFuncCS<'_> {
    fn values_hessian(
        &mut self,
        point: &Vector<'_>,
        value: &mut f64,
        gradient: &mut Vector<'_>,
        hessian: &mut Matrix<'_>,
    ) -> bool {
        let result = GlobOptFuncCS::values_hessian(self, point, value, gradient, hessian);
        self.failure.keep(result).unwrap_or(false)
    }
}
