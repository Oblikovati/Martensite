//! `BRepGProp_Face`: the face and boundary-curve tool of the surface and volume
//! integrators.
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Edge, Face};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::geom_abs::{CurveType, IsoType, SurfaceType};
use martensite_tkmath::gp::{
    Circle2, Cone3, Cylinder3, Direction2, Line2, Point2, Point3, Sphere3, Torus3, Vector2,
    Vector3, Xyz,
};
use martensite_tkmath::toploc::Location;
use martensite_tkmath::{elclib, elslib};
use std::sync::Arc;

#[derive(Clone, Copy)]
enum CachedElementary {
    Plane {
        origin: Xyz,
        x_dir: Xyz,
        y_dir: Xyz,
        /// Precomputed `D1U x D1V` with `s_reverse` already applied.
        normal: Vector3,
    },
    Cylinder(Cylinder3),
    Cone {
        cone: Cone3,
        sin_a: f64,
        cos_a: f64,
    },
    Sphere(Sphere3),
    Torus(Torus3),
}

fn cache_elementary(
    surface: &BRepAdaptorSurface,
    location: &Location,
    s_reverse: bool,
) -> Option<CachedElementary> {
    // Only cache rigid transforms (scale_factor == 1.0): scaled transforms rescale
    // surface derivatives D1U/D1V by `scale_factor`, which `elslib::*_d1` does not apply.
    if location.transformation().scale_factor() != 1.0 {
        return None;
    }
    match surface.get_type().ok()? {
        SurfaceType::Plane => surface.plane().ok().map(|plane| {
            let pos = plane.position();
            let (_, d1u, d1v) = elslib::d1(0.0, 0.0, &plane);
            let mut normal = d1u.crossed(d1v);
            if s_reverse {
                normal.reverse();
            }
            CachedElementary::Plane {
                origin: pos.location().xyz(),
                x_dir: Xyz::from(pos.x_direction()),
                y_dir: Xyz::from(pos.y_direction()),
                normal,
            }
        }),
        SurfaceType::Cylinder => surface.cylinder().ok().map(CachedElementary::Cylinder),
        SurfaceType::Cone => surface.cone().ok().map(|cone| {
            let (sin_a, cos_a) = martensite_cmath::sincos(cone.semi_angle());
            CachedElementary::Cone { cone, sin_a, cos_a }
        }),
        SurfaceType::Sphere => surface.sphere().ok().map(CachedElementary::Sphere),
        SurfaceType::Torus => surface.torus().ok().map(CachedElementary::Torus),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum CachedElementary2d {
    Line(Line2),
    Circle(Circle2),
}

fn cache_elementary_2d(adaptor: &Geom2dAdaptorCurve) -> Option<CachedElementary2d> {
    match adaptor.get_type().ok()? {
        CurveType::Line => adaptor.line().ok().map(CachedElementary2d::Line),
        CurveType::Circle => adaptor.circle().ok().map(CachedElementary2d::Circle),
        _ => None,
    }
}

/// `BRepGProp_Face`: a face (loaded FORWARD, its orientation kept for the normal) and
/// its current boundary curve, with the integration orders and knots the Gauss and
/// Gauss-Kronrod integrators read.
///
/// `Clone` is the native copy of the boundary curve; the copy shares the surface
/// adaptor.
///
/// ```
/// use martensite_tktopalgo::brep_gprop::BRepGPropFace;
/// let tool = BRepGPropFace::new(false);
/// assert!(tool.get_face().is_null());
/// ```
pub struct BRepGPropFace {
    pub(super) surface: Arc<BRepAdaptorSurface>,
    cached_surface: Option<CachedElementary>,
    pub(super) curve: Geom2dAdaptorCurve,
    cached_curve: Option<CachedElementary2d>,
    curve_range: Option<(f64, f64)>,
    face_surface: Handle<dyn GeomSurface>,
    face_location: Location,
    is_face_context_ready: bool,
    s_reverse: bool,
    pub(super) is_use_span: bool,
}

impl Clone for BRepGPropFace {
    fn clone(&self) -> Self {
        Self {
            surface: Arc::clone(&self.surface),
            cached_surface: self.cached_surface,
            curve: copy_curve(&self.curve),
            cached_curve: self.cached_curve,
            curve_range: self.curve_range,
            face_surface: self.face_surface.clone(),
            face_location: self.face_location.clone(),
            is_face_context_ready: self.is_face_context_ready,
            s_reverse: self.s_reverse,
            is_use_span: self.is_use_span,
        }
    }
}

fn copy_curve(curve: &Geom2dAdaptorCurve) -> Geom2dAdaptorCurve {
    curve.shallow_adaptor().unwrap_or_default()
}

impl BRepGPropFace {
    /// `BRepGProp_Face(IsUseSpan)`: a tool without face; `is_use_span` asks for the
    /// knot spans of B-spline faces (`get_u_knots`, `get_t_knots`);
    /// `BRepGPropFace::new(false)`.
    pub fn new(is_use_span: bool) -> Self {
        Self {
            surface: Arc::new(BRepAdaptorSurface::default()),
            cached_surface: None,
            curve: Geom2dAdaptorCurve::default(),
            cached_curve: None,
            curve_range: None,
            face_surface: Handle::default(),
            face_location: Location::default(),
            is_face_context_ready: false,
            s_reverse: false,
            is_use_span,
        }
    }

    /// `BRepGProp_Face(F, IsUseSpan)`: the tool loaded with `face`;
    /// `BRepGPropFace::with_face(&face, false)?`.
    pub fn with_face(face: &Face, is_use_span: bool) -> Result<Self, Failure> {
        let mut tool = Self::new(is_use_span);
        tool.load_face(face)?;
        Ok(tool)
    }

    /// `Load(F)`: the adaptor initialized on the FORWARD face (restricted to its UV
    /// bounds; a null face is ignored and a face without surface keeps the previous
    /// surface, as `BRepAdaptor_Surface::Initialize` does), the face surface and location
    /// for the pcurves, and the orientation of `face` for the normal;
    /// `tool.load_face(&face)?`.
    pub fn load_face(&mut self, face: &Face) -> Result<(), Failure> {
        let forward = Face::unchecked(face.oriented(Orientation::Forward));
        self.surface.initialize(&forward, true)?;
        let (surface, location) = BRepTool::surface_with_location(&self.surface.face())?;
        self.s_reverse = face.orientation() == Orientation::Reversed;
        self.cached_surface = cache_elementary(&self.surface, &location, self.s_reverse);
        self.is_face_context_ready = !surface.is_null();
        self.face_surface = surface;
        self.face_location = location;
        Ok(())
    }

    /// `NaturalRestriction()`: the natural restriction flag of the face;
    /// `tool.natural_restriction()?`.
    pub fn natural_restriction(&self) -> Result<bool, Failure> {
        BRepTool::natural_restriction(&self.surface.face())
    }

    /// `GetFace()`: the loaded face, FORWARD (the orientation of the face given to
    /// `load_face` is not kept here); `tool.get_face()`.
    pub fn get_face(&self) -> Face {
        self.surface.face()
    }

    /// `Value2d(U)`: the point of the boundary curve; `tool.value2d(0.5)?`.
    #[inline]
    pub fn value2d(&self, u: f64) -> Result<Point2, Failure> {
        match self.cached_curve {
            Some(CachedElementary2d::Line(line)) => Ok(elclib::value(u, &line)),
            Some(CachedElementary2d::Circle(circle)) => Ok(elclib::value(u, &circle)),
            None => self.curve.value(u),
        }
    }

    /// `D12d(U, P, V1)`: the point and first derivative of the boundary curve;
    /// `let (p, v) = tool.d12d(0.5)?;`.
    #[inline]
    pub fn d12d(&self, u: f64) -> Result<(Point2, Vector2), Failure> {
        match self.cached_curve {
            Some(CachedElementary2d::Line(line)) => Ok(elclib::d1(u, &line)),
            Some(CachedElementary2d::Circle(circle)) => Ok(elclib::d1(u, &circle)),
            None => self.curve.d1(u),
        }
    }

    /// Exact closed UV envelope `[umin, umax, vmin, vmax]` for cached elementary 2D curves.
    #[inline]
    pub(super) fn curve_uv_envelope(&self, native: &[f64]) -> Option<[f64; 4]> {
        match self.cached_curve? {
            CachedElementary2d::Circle(circle) => {
                let c = circle.location();
                let r = circle.radius();
                Some([c.x() - r, c.x() + r, c.y() - r, c.y() + r])
            }
            CachedElementary2d::Line(line) => {
                let (&t0, &t1) = (native.first()?, native.last()?);
                let (p0, p1) = (elclib::value(t0, &line), elclib::value(t1, &line));
                Some([
                    p0.x().min(p1.x()),
                    p0.x().max(p1.x()),
                    p0.y().min(p1.y()),
                    p0.y().max(p1.y()),
                ])
            }
        }
    }

    /// `FirstParameter()` of the boundary curve; `tool.first_parameter()?`.
    #[inline]
    pub fn first_parameter(&self) -> Result<f64, Failure> {
        if let Some((first, _)) = self.curve_range {
            return Ok(first);
        }
        self.curve.first_parameter()
    }

    /// `LastParameter()` of the boundary curve; `tool.last_parameter()?`.
    #[inline]
    pub fn last_parameter(&self) -> Result<f64, Failure> {
        if let Some((_, last)) = self.curve_range {
            return Ok(last);
        }
        self.curve.last_parameter()
    }

    /// `Bounds(U1, U2, V1, V2)`: the parametric bounds of the adaptor;
    /// `let (u1, u2, v1, v2) = tool.bounds()?;`.
    pub fn bounds(&self) -> Result<(f64, f64, f64, f64), Failure> {
        Ok((
            self.surface.first_u_parameter()?,
            self.surface.last_u_parameter()?,
            self.surface.first_v_parameter()?,
            self.surface.last_v_parameter()?,
        ))
    }

    /// `Normal(U, V, P, VNor)`: the point and `D1U ^ D1V`, reversed for a REVERSED
    /// face; `let (p, n) = tool.normal(0.5, 0.5)?;`.
    #[inline]
    pub fn normal(&self, u: f64, v: f64) -> Result<(Point3, Vector3), Failure> {
        self.normal_with_trig(u, v, None, None)
    }

    #[inline]
    pub(super) fn is_cached_plane(&self) -> bool {
        matches!(self.cached_surface, Some(CachedElementary::Plane { .. }))
    }

    #[inline]
    pub(super) fn cached_line2d(&self) -> Option<Line2> {
        match self.cached_curve {
            Some(CachedElementary2d::Line(line)) => Some(line),
            _ => None,
        }
    }

    #[inline]
    pub(super) fn needs_v_sincos(&self) -> bool {
        matches!(self.cached_surface, Some(CachedElementary::Sphere(_)))
    }

    #[inline]
    pub(super) fn uses_u_sincos(&self) -> bool {
        matches!(
            self.cached_surface,
            Some(
                CachedElementary::Cylinder(_)
                    | CachedElementary::Cone { .. }
                    | CachedElementary::Sphere(_)
            )
        )
    }

    /// Evaluates `(point, normal)` reusing caller-precomputed `(sin_v, cos_v)` and/or
    /// `(sin_u, cos_u)` on elementary quadrics (bit-identical to `normal(u, v)`).
    #[inline]
    pub(super) fn normal_with_trig(
        &self,
        u: f64,
        v: f64,
        v_sincos: Option<(f64, f64)>,
        u_sincos: Option<(f64, f64)>,
    ) -> Result<(Point3, Vector3), Failure> {
        let (point, d1u, d1v) = match self.cached_surface {
            Some(CachedElementary::Plane {
                origin,
                x_dir,
                y_dir,
                normal,
            }) => {
                let pt = Point3::from((x_dir * u + y_dir * v) + origin);
                return Ok((pt, normal));
            }
            Some(CachedElementary::Cylinder(cyl)) => eval_cylinder_d1(&cyl, u, v, u_sincos),
            Some(CachedElementary::Cone { cone, sin_a, cos_a }) => {
                eval_cone_d1(&cone, (sin_a, cos_a), u, v, u_sincos)
            }
            Some(CachedElementary::Sphere(sphere)) => {
                eval_sphere_d1(&sphere, u, v, v_sincos, u_sincos)
            }
            Some(CachedElementary::Torus(s)) => elslib::d1(u, v, &s),
            None => {
                let d1 = self.surface.d1(u, v)?;
                (d1.point, d1.d1u, d1.d1v)
            }
        };
        let mut normal = d1u.crossed(d1v);
        if self.s_reverse {
            normal.reverse();
        }
        Ok((point, normal))
    }

    #[inline]
    pub(super) fn elementary_u_order(&self) -> Option<i32> {
        match self.cached_surface? {
            CachedElementary::Plane { .. } => Some(8),
            CachedElementary::Cylinder(_)
            | CachedElementary::Cone { .. }
            | CachedElementary::Sphere(_)
            | CachedElementary::Torus(_) => Some(18),
        }
    }

    /// `Load(E)`: the pcurve of `edge` on the face surface as the boundary curve
    /// (reversed with its range for a REVERSED edge); false without face surface or
    /// pcurve; `tool.load_edge(&edge)?`.
    pub fn load_edge(&mut self, edge: &Edge) -> Result<bool, Failure> {
        if !self.is_face_context_ready {
            return Ok(false);
        }
        let found = BRepTool::curve_on_surface(edge, &self.face_surface, &self.face_location)?;
        let Some(pcurve) = found.pcurve.get() else {
            return Ok(false);
        };
        let (mut a, mut b) = (found.first, found.last);
        let mut curve: Handle<dyn Geom2dCurve> = found.pcurve.clone();
        if edge.orientation() == Orientation::Reversed {
            let x = a;
            a = pcurve.reversed_parameter(b)?;
            b = pcurve.reversed_parameter(x)?;
            curve = pcurve.reversed()?;
        }
        self.curve.load_range(&curve, a, b)?;
        self.cached_curve = cache_elementary_2d(&self.curve);
        self.curve_range = Some((a, b));
        Ok(true)
    }

    /// `Load(IsFirstParam, theIsoType)`: a side of the UV rectangle as the boundary
    /// curve, a line on `[0, length]`.
    pub fn load_iso(&mut self, is_first_param: bool, iso_type: IsoType) -> Result<(), Failure> {
        let (u1, u2, v1, v2) = self.bounds()?;
        let (length, location, direction) = match (iso_type, is_first_param) {
            (IsoType::IsoU, true) => (v2 - v1, Point2::new(u1, v2), (0., -1.)),
            (IsoType::IsoU, false) => (v2 - v1, Point2::new(u2, v1), (0., 1.)),
            (IsoType::IsoV, true) => (u2 - u1, Point2::new(u1, v1), (1., 0.)),
            (IsoType::IsoV, false) => (u2 - u1, Point2::new(u2, v2), (-1., 0.)),
            _ => return Ok(()),
        };
        let direction = Direction2::new(direction.0, direction.1)?;
        let lin2d = Line2::new(location, direction);
        let line: Handle<dyn Geom2dCurve> =
            Handle::new(Geom2dLine::from_lin2d(lin2d)).into_upcast();
        self.curve.load_range(&line, 0., length)?;
        self.cached_curve = Some(CachedElementary2d::Line(lin2d));
        self.curve_range = Some((0., length));
        Ok(())
    }
}

#[inline]
fn eval_cylinder_d1(
    cyl: &Cylinder3,
    u: f64,
    v: f64,
    u_sincos: Option<(f64, f64)>,
) -> (Point3, Vector3, Vector3) {
    let pos = cyl.position();
    let (x, y, z) = (
        Xyz::from(pos.x_direction()),
        Xyz::from(pos.y_direction()),
        Xyz::from(pos.direction()),
    );
    let (sin_u, cos_u) = u_sincos.unwrap_or_else(|| martensite_cmath::sincos(u));
    let (a1, a2) = (cyl.radius() * cos_u, cyl.radius() * sin_u);
    let point = Point3::from((x * a1 + y * a2 + z * v) + pos.location().xyz());
    let d1u = Vector3::from(x * (-a2) + y * a1);
    (point, d1u, Vector3::from(z))
}

#[inline]
fn eval_cone_d1(
    cone: &Cone3,
    (sin_a, cos_a): (f64, f64),
    u: f64,
    v: f64,
    u_sincos: Option<(f64, f64)>,
) -> (Point3, Vector3, Vector3) {
    let pos = cone.position();
    let (x, y, z) = (
        Xyz::from(pos.x_direction()),
        Xyz::from(pos.y_direction()),
        Xyz::from(pos.direction()),
    );
    let (sin_u, cos_u) = u_sincos.unwrap_or_else(|| martensite_cmath::sincos(u));
    let ring = cone.ref_radius() + v * sin_a;
    let (a1, a2, a3) = (ring * cos_u, ring * sin_u, v * cos_a);
    let point = Point3::from((x * a1 + y * a2 + z * a3) + pos.location().xyz());
    let d1u = Vector3::from(x * (-a2) + y * a1);
    let d1v = Vector3::from(x * (sin_a * cos_u) + y * (sin_a * sin_u) + z * cos_a);
    (point, d1u, d1v)
}

#[inline]
fn eval_sphere_d1(
    sphere: &Sphere3,
    u: f64,
    v: f64,
    v_sincos: Option<(f64, f64)>,
    u_sincos: Option<(f64, f64)>,
) -> (Point3, Vector3, Vector3) {
    let pos = sphere.position();
    let (x, y, z) = (
        Xyz::from(pos.x_direction()),
        Xyz::from(pos.y_direction()),
        Xyz::from(pos.direction()),
    );
    let (sin_u, cos_u) = u_sincos.unwrap_or_else(|| martensite_cmath::sincos(u));
    let (sin_v, cos_v) = v_sincos.unwrap_or_else(|| martensite_cmath::sincos(v));
    let (ring, height) = (sphere.radius() * cos_v, sphere.radius() * sin_v);
    let (a1, a2, a3, a4) = (ring * cos_u, ring * sin_u, height * cos_u, height * sin_u);
    let point = Point3::from((x * a1 + y * a2 + z * height) + pos.location().xyz());
    let d1u = Vector3::from(x * (-a2) + y * a1);
    let d1v = Vector3::from(x * (-a3) - y * a4 + z * ring);
    (point, d1u, d1v)
}
