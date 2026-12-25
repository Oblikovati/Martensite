//! The corner region of a face-face blend around a circular guide (#698): when both
//! faces are surfaces of revolution about the axis of the guide, the section is the same
//! in every meridian half-plane, so the region is the revolution of one section face.
use super::face_blend_decline;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom::{GeomCircle, GeomCurve, GeomLine};
use martensite_tkgeomalgo::geom_api::ExtremaCurveCurve;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Axis1, Axis2, Direction3, Point3, Vector3};

/// The tolerance of the coaxiality of a face with the guide; tol:angular for directions
/// and tol:modelling (the kernel confusion) for positions.
const AXIS_TOLERANCE: f64 = 1e-7;

/// Whether `p` lies on the axis line within the coaxiality tolerance.
fn on_axis(axis: &Axis1, p: Point3) -> bool {
    let d = Vector3::from(axis.direction());
    Vector3::between(axis.location(), p).crossed(d).magnitude() < AXIS_TOLERANCE
}

/// Whether the axis `other` is the line `axis`.
fn same_axis(axis: &Axis1, other: &Axis1) -> bool {
    let (d, e) = (
        Vector3::from(axis.direction()),
        Vector3::from(other.direction()),
    );
    d.crossed(e).magnitude() < AXIS_TOLERANCE && on_axis(axis, other.location())
}

/// A decline for a face that is not a surface of revolution about the guide axis.
fn not_coaxial(kind: SurfaceType) -> Failure {
    face_blend_decline(&format!(
        "face of type {kind:?} that is not a surface of revolution about the circular guide, expected a plane normal to it, or a coaxial cylinder, cone, sphere or torus"
    ))
}

/// The meridian of `face` through its point `p`, in the half-plane of the axis through
/// `p`; a decline for a face that is not a surface of revolution about the axis.
pub(super) fn meridian(
    face: &Face,
    axis: &Axis1,
    p: Point3,
) -> Result<Handle<dyn GeomCurve>, Failure> {
    let a = BRepAdaptorSurface::with_face(face, true)?;
    let kind = a.get_type()?;
    let d = axis.direction();
    let foot = axis
        .location()
        .translated(Vector3::from(d) * Vector3::between(axis.location(), p).dot(Vector3::from(d)));
    let radial = Vector3::between(foot, p);
    let curve: Handle<dyn GeomCurve> = match kind {
        SurfaceType::Plane
            if Vector3::from(a.plane()?.axis().direction())
                .crossed(Vector3::from(d))
                .magnitude()
                < AXIS_TOLERANCE =>
        {
            Handle::new(GeomLine::from_point(p, Direction3::from_vector(radial)?)).into_upcast()
        }
        SurfaceType::Cylinder if same_axis(axis, &a.cylinder()?.axis()) => {
            Handle::new(GeomLine::from_point(p, d)).into_upcast()
        }
        SurfaceType::Cone if same_axis(axis, &a.cone()?.axis()) => {
            let apex = a.cone()?.apex();
            Handle::new(GeomLine::from_point(
                p,
                Direction3::from_vector(Vector3::between(apex, p))?,
            ))
            .into_upcast()
        }
        SurfaceType::Sphere if on_axis(axis, a.sphere()?.location()) => {
            let center = a.sphere()?.location();
            meridian_circle(center, Vector3::between(center, p), Vector3::from(d))?
        }
        SurfaceType::Torus if same_axis(axis, &a.torus()?.axis()) => {
            let t = a.torus()?;
            let e_r = Vector3::from(Direction3::from_vector(radial)?);
            let tube = t.location().translated(e_r * t.major_radius());
            meridian_circle(tube, Vector3::between(tube, p), Vector3::from(d))?
        }
        other => return Err(not_coaxial(other)),
    };
    Ok(curve)
}

/// The circle of center `center` through `center + to_p`, in the plane of `to_p` and
/// the axis direction `d`.
fn meridian_circle(
    center: Point3,
    to_p: Vector3,
    d: Vector3,
) -> Result<Handle<dyn GeomCurve>, Failure> {
    let normal = Direction3::from_vector(to_p.crossed(d))?;
    let frame = Axis2::with_x_direction(center, normal, Direction3::from_vector(to_p)?)?;
    Ok(Handle::new(GeomCircle::new(frame, to_p.magnitude())?).into_upcast())
}

/// The point where the two meridians meet, nearest to `near`; a decline when they do
/// not meet (the faces leave no corner to fill in the section).
pub(super) fn meridian_corner(
    m1: &Handle<dyn GeomCurve>,
    m2: &Handle<dyn GeomCurve>,
    tolerance: f64,
) -> Result<Point3, Failure> {
    let ext = ExtremaCurveCurve::with_curves(m1, m2)?;
    let gap = if ext.nb_extrema() > 0 {
        ext.lower_distance()?
    } else {
        f64::INFINITY
    };
    if gap > tolerance {
        return Err(face_blend_decline(&format!(
            "the faces do not meet in the section plane (gap {gap}), expected a corner within {tolerance}"
        )));
    }
    Ok(ext.nearest_points()?.0)
}

/// What a face gives toward a common axis: an axis line, an axis direction (a plane),
/// or a point the axis must pass through (a sphere center).
enum AxisHint {
    Line(Axis1),
    Direction(Direction3),
    Point(Point3),
}

/// The axis hint of `face`; a decline for a surface that is not of revolution.
fn axis_hint(face: &Face) -> Result<AxisHint, Failure> {
    let a = BRepAdaptorSurface::with_face(face, true)?;
    Ok(match a.get_type()? {
        SurfaceType::Plane => AxisHint::Direction(a.plane()?.axis().direction()),
        SurfaceType::Cylinder => AxisHint::Line(a.cylinder()?.axis()),
        SurfaceType::Cone => AxisHint::Line(a.cone()?.axis()),
        SurfaceType::Torus => AxisHint::Line(a.torus()?.axis()),
        SurfaceType::Sphere => AxisHint::Point(a.sphere()?.location()),
        other => return Err(not_coaxial(other)),
    })
}

/// The common axis of revolution of the two faces, None for two planes (their guide is
/// straight); `meridian` checks that each face is of revolution about it.
pub(super) fn common_axis(faces: [&Face; 2]) -> Result<Option<Axis1>, Failure> {
    use AxisHint::{Direction, Line, Point};
    let axis = match (axis_hint(faces[0])?, axis_hint(faces[1])?) {
        (Line(a), _) | (_, Line(a)) => a,
        (Direction(_), Direction(_)) => return Ok(None),
        (Point(p), Direction(d)) | (Direction(d), Point(p)) => Axis1::new(p, d),
        (Point(p), Point(q)) => Axis1::new(p, Direction3::from_vector(Vector3::between(p, q))?),
    };
    Ok(Some(axis))
}
