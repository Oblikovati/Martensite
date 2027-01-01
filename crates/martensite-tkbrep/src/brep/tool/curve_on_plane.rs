//! `BRep_Tool::CurveOnPlane`: the p-curve of an edge on a plane, built by projection.
//!
//! The trimmed 3D curve is projected along the plane normal by
//! `GeomProjLib::ProjectOnPlane` (keeping its parametrization), then onto the plane
//! parameters by `ProjLib_ProjectedCurve`.
use super::BRepTool;
use crate::topods::EdgeView;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg2d::geom2d_adaptor;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::{
    GeomCurve, GeomElementarySurface, GeomLine, GeomPlane, GeomRectangularTrimmedSurface,
    GeomSurface, GeomTrimmedCurve,
};
use martensite_tkg3d::geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface};
use martensite_tkgeombase::proj_lib::ProjectedCurve;
use martensite_tkgeombase::{geom_proj_lib, proj_lib};
use martensite_tkmath::gp::{Direction3, Line2, Line3, Point3, Vector3};
use martensite_tkmath::toploc::Location;
use std::sync::atomic::{AtomicUsize, Ordering};

static CURVE_ON_PLANE_CALLS: AtomicUsize = AtomicUsize::new(0);

/// The plane of `surface`: the surface itself or the basis of a rectangular trimmed
/// surface; null otherwise (the planar test of `CurveOnPlane` and `UVPoints`).
pub(crate) fn plane_of(surface: &Handle<dyn GeomSurface>) -> Handle<GeomPlane> {
    let trimmed = surface.downcast::<GeomRectangularTrimmedSurface>();
    match trimmed.get() {
        Some(trimmed) => trimmed.basis_surface().downcast::<GeomPlane>(),
        None => surface.downcast::<GeomPlane>(),
    }
}

/// The anonymous-namespace `isValidTrimRange`: the ordered range is not empty and,
/// after unwrapping nested trimmed curves, the basis is periodic or holds the range
/// within `Precision::PConfusion()`.
fn is_valid_trim_range(curve: &Handle<dyn GeomCurve>, first: f64, last: f64) -> bool {
    let trim_first = first.min(last);
    let trim_last = first.max(last);
    // `!(first < last)` also refuses NaN bounds.
    if trim_first.partial_cmp(&trim_last) != Some(std::cmp::Ordering::Less) {
        return false;
    }
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast::<GeomTrimmedCurve>().get() {
        basis = trimmed.basis_curve();
    }
    let Some(basis) = basis.get() else {
        return false;
    };
    basis.is_periodic()
        || (basis.first_parameter() - trim_first <= precision::p_confusion()
            && trim_last - basis.last_parameter() <= precision::p_confusion())
}

/// The 3D curve of an edge expressed in the frame of the plane.
struct CurveInPlaneFrame {
    /// The curve, transformed when the relative location is not the identity.
    curve: Handle<dyn GeomCurve>,
    /// Its range, mapped by the transformation.
    range: (f64, f64),
    /// The untransformed range, which `CurveOnPlane` reports.
    reported: (f64, f64),
}

/// The 3D curve of the edge in the plane's frame and its range, transformed (with the
/// parameters mapped) when the relative location is not the identity.
fn curve_in_plane_frame(
    edge: &EdgeView<'_>,
    location: &Location,
) -> Result<Option<CurveInPlaneFrame>, Failure> {
    let found = BRepTool::curve_with_location(edge)?;
    let Some(curve) = found.curve.get() else {
        return Ok(None);
    };
    let relative = found.location.predivided(location)?;
    let reported = (found.first, found.last);
    if relative.is_identity() {
        return Ok(Some(CurveInPlaneFrame {
            curve: found.curve.clone(),
            range: reported,
            reported,
        }));
    }
    let transform = relative.transformation();
    let moved = curve.transformed(transform)?.cast::<dyn GeomCurve>();
    let Some(moved_curve) = moved.get() else {
        return Ok(None);
    };
    let first = moved_curve.transformed_parameter(found.first, transform);
    let last = moved_curve.transformed_parameter(found.last, transform);
    Ok(Some(CurveInPlaneFrame {
        curve: moved.clone(),
        range: (first, last),
        reported,
    }))
}

impl BRepTool {
    #[doc(hidden)]
    pub fn curve_on_plane_call_count() -> usize {
        CURVE_ON_PLANE_CALLS.load(Ordering::Relaxed)
    }

    /// `CurveOnPlane(E, S, L, First, Last)`: for a plane (or a rectangular trimmed
    /// plane) and an edge with a 3D curve whose range is valid, the p-curve built by
    /// projecting the trimmed 3D curve on the plane (the basis of a trimmed result). A
    /// non-planar surface, an edge without a 3D curve and an invalid range return a null
    /// curve, with the range `0, 0` in the first two cases and the edge range in the last.
    /// `let (pcurve, first, last) = BRepTool::curve_on_plane(&edge, &surface, &location)?;`.
    pub fn curve_on_plane(
        edge: &EdgeView<'_>,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
    ) -> Result<(Handle<dyn Geom2dCurve>, f64, f64), Failure> {
        CURVE_ON_PLANE_CALLS.fetch_add(1, Ordering::Relaxed);
        let plane = plane_of(surface);
        let Some(plane_ref) = plane.get() else {
            return Ok((Handle::default(), 0.0, 0.0));
        };
        let Some(framed) = curve_in_plane_frame(edge, location)? else {
            return Ok((Handle::default(), 0.0, 0.0));
        };
        let (curve, (first, last), reported) = (framed.curve, framed.range, framed.reported);
        if !is_valid_trim_range(&curve, first, last) {
            return Ok((Handle::default(), reported.0, reported.1));
        }
        if let Some(line2d) = try_project_parallel_line_on_plane(&curve, plane_ref)? {
            return Ok((line2d, reported.0, reported.1));
        }
        let trimmed: Handle<dyn GeomCurve> =
            Handle::new(GeomTrimmedCurve::new(&curve, first, last, true, false)?).into_upcast();
        let normal = plane_ref.position().direction();
        let projected = geom_proj_lib::project_on_plane(&trimmed, &plane, normal, true)?;
        let pcurve = pcurve_on_plane(&plane, &projected)?;
        Ok((pcurve, reported.0, reported.1))
    }
}

/// The p-curve of a curve lying in the plane: `ProjLib_ProjectedCurve` on the plane
/// adaptor made into a Geom2d curve (`Geom2dAdaptor::MakeCurve`), the basis of a trimmed
/// result.
fn pcurve_on_plane(
    plane: &Handle<GeomPlane>,
    projected: &Handle<dyn GeomCurve>,
) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    let surface: Handle<dyn Adaptor3dSurface> = Handle::new(GeomAdaptorSurface::with_surface(
        &plane.clone().into_upcast(),
    )?)
    .cast();
    let curve: Handle<dyn Adaptor3dCurve> =
        Handle::new(GeomAdaptorCurve::with_curve(projected)?).into_upcast();
    let projection = ProjectedCurve::with_curve(&surface, &curve)?;
    let pcurve = geom2d_adaptor::make_curve(&projection)?;
    if let Some(trimmed) = pcurve.downcast::<Geom2dTrimmedCurve>().get() {
        return Ok(trimmed.basis_curve());
    }
    Ok(pcurve)
}

fn unwrap_geom_line(curve: &Handle<dyn GeomCurve>) -> Handle<GeomLine> {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast::<GeomTrimmedCurve>().get() {
        basis = trimmed.basis_curve();
    }
    basis.downcast::<GeomLine>()
}

fn try_project_parallel_line_on_plane(
    curve: &Handle<dyn GeomCurve>,
    plane_ref: &GeomPlane,
) -> Result<Option<Handle<dyn Geom2dCurve>>, Failure> {
    let geom_line = unwrap_geom_line(curve);
    let Some(geom_line_ref) = geom_line.get() else {
        return Ok(None);
    };
    let Some(lin2d) = project_parallel_lin_on_plane(geom_line_ref.lin(), plane_ref)? else {
        return Ok(None);
    };
    Ok(Some(
        Handle::new(Geom2dLine::from_lin2d(lin2d)).into_upcast(),
    ))
}

/// Projects a 3D `Line3` parallel to `plane_ref` directly to a 2D `Line2` without heap handles.
pub(crate) fn project_parallel_lin_on_plane(
    line: Line3,
    plane_ref: &GeomPlane,
) -> Result<Option<Line2>, Failure> {
    let pos = plane_ref.position();
    let normal = pos.direction();
    let z = Vector3::from(normal);
    let vec = Vector3::from(line.direction());
    let ratio = vec.dot(z) / normal.dot(Direction3::from_vector(z)?);
    let xc = Vector3::from(*vec.xyz() - normal.xyz() * ratio);
    let mag = xc.magnitude();
    if mag < precision::confusion() || (mag - 1.0).abs() >= precision::confusion() {
        return Ok(None);
    }
    let po = Vector3::between(line.location(), pos.location());
    let alpha = po.dot(z) / normal.dot(normal);
    let origin = Point3::from(line.location().xyz() + normal.xyz() * alpha);
    let projected = Line3::new(origin, Direction3::from_vector(xc)?);
    proj_lib::project_line_on_plane(&plane_ref.pln(), &projected).map(Some)
}
