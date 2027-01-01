//! The sampling loop of `BRepLib::ContinuityOfFaces`: G1/C1 from the derivatives
//! orthogonal to the edge, G2/C2 from the principal curvatures.
use super::properties::SurfaceProperties;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topods::{Edge, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg3d::geom::{GeomPlane, GeomSurface};
use martensite_tkgeombase::extrema::LocateExtPC;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::gp::{self, Direction3, Point2, Vector3};
use martensite_tkmath::toploc::Location;

pub(super) type TrimBounds = (f64, f64, f64, f64);

type PlaneInput<'a> = (
    (
        &'a Handle<dyn GeomSurface>,
        &'a Location,
        Option<TrimBounds>,
    ),
    &'a Handle<dyn Geom2dCurve>,
);

/// Whether both faces are unit-scale `GeomPlane`s with `Geom2dLine` pcurves inside any
/// trim bounds, so derivatives, normals, and zero curvatures are constant over `[f, l]`.
pub(super) fn is_constant_linear_plane_pair(
    edge: &Edge,
    first: PlaneInput<'_>,
    second: PlaneInput<'_>,
) -> Result<bool, Failure> {
    let range = shrunk_range(edge)?;
    if !range.0.is_finite()
        || !range.1.is_finite()
        || precision::is_infinite(range.0)
        || precision::is_infinite(range.1)
    {
        return Ok(false);
    }
    Ok(is_constant_linear_plane(first, range)? && is_constant_linear_plane(second, range)?)
}

fn is_constant_linear_plane(
    ((surface, location, trim), pcurve): PlaneInput<'_>,
    (f, l): (f64, f64),
) -> Result<bool, Failure> {
    if !is_rigid_scale(location)
        || surface.downcast_ref::<GeomPlane>().is_none()
        || !is_geom2d_line(pcurve)
    {
        return Ok(false);
    }
    let Some(bounds) = trim else {
        return Ok(true);
    };
    let Some(pc) = pcurve.get() else {
        return Ok(false);
    };
    Ok(uv_in_trim(pc.value(f)?, bounds) && uv_in_trim(pc.value(l)?, bounds))
}

fn is_rigid_scale(location: &Location) -> bool {
    location.is_identity()
        || (location.transformation().scale_factor().abs() - 1.0).abs() <= gp::resolution()
}

fn is_geom2d_line(curve: &Handle<dyn Geom2dCurve>) -> bool {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast_ref::<Geom2dTrimmedCurve>() {
        basis = trimmed.basis_curve();
    }
    basis.downcast_ref::<Geom2dLine>().is_some()
}

fn uv_in_trim(uv: Point2, (u1, u2, v1, v2): TrimBounds) -> bool {
    uv.x() >= u1 && uv.x() <= u2 && uv.y() >= v1 && uv.y() <= v2
}

fn shrunk_range(edge: &Edge) -> Result<(f64, f64), Failure> {
    let (f, l) = BRepTool::range(edge)?;
    let eps: f64 = (l - f) / 100.;
    Ok((f + eps, l - eps))
}

/// The inputs of the sampling loop.
pub(super) struct Sampler<'a> {
    pub(super) edge: &'a Edge,
    pub(super) face2: &'a Face,
    pub(super) in_face2: &'a Edge,
    pub(super) angle_tol: f64,
    pub(super) faces_reversed: (bool, bool),
    pub(super) single_sample: bool,
}

/// The derivatives of the two surfaces orthogonal to the edge and their square lengths.
struct Derivatives {
    der1: Vector3,
    len1: f64,
    der2: Vector3,
    len2: f64,
}

impl Derivatives {
    fn from_pair(
        sp1: &mut SurfaceProperties,
        sp2: &mut SurfaceProperties,
    ) -> Result<Self, Failure> {
        let (der1, der2) = (sp1.derivative()?, sp2.derivative()?);
        Ok(Self {
            der1,
            len1: der1.square_magnitude(),
            der2,
            len2: der2.square_magnitude(),
        })
    }

    fn is_smooth_suspect(&self, angle_tol2: f64) -> bool {
        self.der1.cross_square_magnitude(self.der2) <= angle_tol2 * self.len1 * self.len2
    }

    fn first_order_continuity(&self) -> Continuity {
        if (self.len1.sqrt() - self.len2.sqrt()).abs() < precision::confusion()
            && self.der1.dot(self.der2) > precision::square_confusion()
        {
            return Continuity::C1;
        }
        Continuity::G1
    }
}

impl Sampler<'_> {
    /// The lowest continuity over the 21 samples (1 sample on constant-derivative
    /// linear planar pairs), starting from C2 (CN for elementary surfaces), or C0.
    pub(super) fn run(
        &self,
        mut sp1: SurfaceProperties,
        mut sp2: SurfaceProperties,
        is_elementary: bool,
    ) -> Result<Continuity, Failure> {
        let (f, l) = shrunk_range(self.edge)?;
        let mut adaptor2: Option<BRepAdaptorCurve> = None;
        let mut cont = if is_elementary {
            Continuity::CN
        } else {
            Continuity::C2
        };
        let last_sample = if self.single_sample { 0 } else { 20 };
        for i in 0..=last_sample {
            if cont <= Continuity::C0 {
                break;
            }
            let u: f64 = f + (l - f) * f64::from(i) / 20.;
            cont = self.eval_sample(u, (f, l), &mut sp1, &mut sp2, &mut adaptor2, cont)?;
        }
        Ok(cont)
    }

    fn eval_sample(
        &self,
        u: f64,
        range: (f64, f64),
        sp1: &mut SurfaceProperties,
        sp2: &mut SurfaceProperties,
        adaptor2: &mut Option<BRepAdaptorCurve>,
        cont: Continuity,
    ) -> Result<Continuity, Failure> {
        sp1.calculate(u)?;
        sp2.calculate(u)?;
        let mut der = Derivatives::from_pair(sp1, sp2)?;
        let smooth = der.is_smooth_suspect(self.angle_tol * self.angle_tol);
        if smooth && self.folded(sp1, sp2)? {
            return Ok(Continuity::C0);
        }
        if !smooth && !self.refine_by_projection(u, range, sp1, sp2, &mut der, adaptor2)? {
            return Ok(Continuity::C0);
        }
        let mut cur_cont = der.first_order_continuity();
        if cont >= Continuity::G2 {
            cur_cont = curvature_continuity(sp1, sp2, cur_cont)?;
        }
        Ok(cur_cont.min(cont))
    }

    fn refine_by_projection(
        &self,
        u: f64,
        range: (f64, f64),
        sp1: &SurfaceProperties,
        sp2: &mut SurfaceProperties,
        der: &mut Derivatives,
        adaptor2: &mut Option<BRepAdaptorCurve>,
    ) -> Result<bool, Failure> {
        let curve = match adaptor2 {
            Some(c) => c,
            None => adaptor2.insert(BRepAdaptorCurve::with_edge_on_face(
                self.in_face2,
                self.face2,
            )?),
        };
        let mut locate = LocateExtPC::new();
        locate.initialize(curve, range, precision::p_confusion())?;
        locate.perform(sp1.value(), u)?;
        if locate.is_done() && locate.is_min().unwrap_or(false) {
            sp2.calculate(locate.point()?.parameter())?;
            der.der2 = sp2.derivative()?;
            der.len2 = der.der2.square_magnitude();
        }
        Ok(der.is_smooth_suspect(self.angle_tol * self.angle_tol))
    }

    /// Whether the normals (oriented by the faces) point to opposite sides.
    fn folded(
        &self,
        sp1: &mut SurfaceProperties,
        sp2: &mut SurfaceProperties,
    ) -> Result<bool, Failure> {
        let mut normal1: Direction3 = sp1.normal()?;
        if self.faces_reversed.0 {
            normal1.reverse();
        }
        let mut normal2: Direction3 = sp2.normal()?;
        if self.faces_reversed.1 {
            normal2.reverse();
        }
        Ok(normal1.dot(normal2) < 0.)
    }
}

/// G2 when the principal directions are parallel and the curvatures equal (in either
/// pairing), C2 when moreover `cur_cont` is C1 and the directions codirectional; else
/// `cur_cont`.
fn curvature_continuity(
    sp1: &mut SurfaceProperties,
    sp2: &mut SurfaceProperties,
    cur_cont: Continuity,
) -> Result<Continuity, Failure> {
    let (dir1, len1) = sp1.curvature()?;
    let (dir2, len2) = sp2.curvature()?;
    for step in 0..=1usize {
        if let Some(found) = match_curvature_pair((&dir1, &len1), (&dir2, &len2), step, cur_cont) {
            return Ok(found);
        }
    }
    Ok(cur_cont)
}

fn match_curvature_pair(
    (dir1, len1): (&[Direction3; 2], &[f64; 2]),
    (dir2, len2): (&[Direction3; 2], &[f64; 2]),
    step: usize,
    cur_cont: Continuity,
) -> Option<Continuity> {
    let sq_conf = precision::square_confusion();
    let conf = precision::confusion();
    let other = 1 - step;
    let matches = dir1[0].xyz().cross_square_magnitude(dir2[step].xyz()) <= sq_conf
        && (len1[0] - len2[step]).abs() < conf
        && dir1[1].xyz().cross_square_magnitude(dir2[other].xyz()) <= sq_conf
        && (len1[1] - len2[other]).abs() < conf;
    if !matches {
        return None;
    }
    if cur_cont == Continuity::C1
        && dir1[0].dot(dir2[step]) > conf
        && dir1[1].dot(dir2[other]) > conf
    {
        return Some(Continuity::C2);
    }
    Some(Continuity::G2)
}
