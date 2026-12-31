//! Planar pcurve validation and on-the-fly projection for `BRepCheck_Edge::InContext`.
use super::super::errors::null_object;
use super::super::result::add_status;
use super::super::status::BRepCheckStatus;
use super::{FaceCheck, hcurve_range};
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::EdgePCurve;
use martensite_tkbrep::topods::{Edge, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg2d::geom2d_adaptor::{Geom2dAdaptorCurve, make_curve};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dCurveOnSurface, Adaptor3dSurface};
use martensite_tkg3d::geom::{
    GeomCurve, GeomElementarySurface, GeomGeometry, GeomLine, GeomPlane,
    GeomRectangularTrimmedSurface, GeomSurface, GeomTrimmedCurve,
};
use martensite_tkg3d::geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeombase::geom_proj_lib;
use martensite_tkgeombase::proj_lib::ProjectedCurve;
use martensite_tkmath::gp::{self, Point2, Point3};
use martensite_tkmath::toploc::Location;

impl FaceCheck<'_> {
    /// No curve on the face surface: `NoCurveOnSurface` unless the surface is a plane,
    /// where the reference curve is projected on the fly (as BRep_Tool does) and checked.
    pub(super) fn check_projection(
        &self,
        edge: &Edge,
        context: &Face,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<(), Failure> {
        let plane = plane_of(&self.surface);
        if plane.is_null() {
            add_status(self.list, BRepCheckStatus::NoCurveOnSurface);
            return Ok(());
        }
        if !self.gctrl {
            return Ok(());
        }
        if let Some(valid) = self.try_validate_cached_projection(edge, context, &plane, pcurves)? {
            if !valid {
                add_status(self.list, BRepCheckStatus::InvalidCurveOnSurface);
            }
            return Ok(());
        }
        let moved = self.moved_plane(&plane)?;
        let acs = self.projected_curve(&moved)?;
        if !self.validate(&acs)? {
            add_status(self.list, BRepCheckStatus::InvalidCurveOnSurface);
        }
        Ok(())
    }

    /// The reference 3d curve projected on `plane`, as a curve on the plane.
    fn projected_curve(
        &self,
        plane: &Handle<GeomPlane>,
    ) -> Result<Handle<Adaptor3dCurveOnSurface>, Failure> {
        let gahs: Handle<dyn Adaptor3dSurface> =
            Handle::new(GeomAdaptorSurface::with_surface(&plane.clone().cast())?).into_upcast();
        let c3d = self
            .hcurve
            .cast::<GeomAdaptorCurve>()
            .get()
            .ok_or_else(|| {
                null_object("BRepCheck_Edge::InContext: myHCurve is not a GeomAdaptor_Curve")
            })?
            .curve();
        let (first, last) = hcurve_range(&self.hcurve)?;
        let pc = project_2d_on_plane(&c3d, (first, last), plane, &gahs)?;
        let ghpc: Handle<dyn Adaptor2dCurve2d> =
            Handle::new(Geom2dAdaptorCurve::with_range(&pc, first, last)?).into_upcast();
        Ok(Handle::new(Adaptor3dCurveOnSurface::with_curve(
            &ghpc, &gahs,
        )?))
    }

    pub(super) fn try_validate_cached_projection(
        &self,
        edge: &Edge,
        context: &Face,
        plane: &Handle<GeomPlane>,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<Option<bool>, Failure> {
        if self.hcurve.cast::<GeomAdaptorCurve>().is_null()
            || !is_unit_scale(&self.reference_location)
            || !is_unit_scale(&self.face_location)
        {
            return Ok(None);
        }
        let forward_face = Face::unchecked(context.oriented(Orientation::Forward));
        let found = FacePCurves::resolve(pcurves, edge, &forward_face)?;
        let (first, last) = hcurve_range(&self.hcurve)?;
        if found.pcurve.is_null() || (found.first, found.last) != (first, last) {
            return Ok(None);
        }
        if let Some(valid) = self.try_validate_affine_line(plane, &found)? {
            return Ok(Some(valid));
        }
        let moved = self.moved_plane(plane)?;
        let gahs: Handle<dyn Adaptor3dSurface> =
            Handle::new(GeomAdaptorSurface::with_surface(&moved.cast())?).into_upcast();
        let ghpc: Handle<dyn Adaptor2dCurve2d> =
            Handle::new(Geom2dAdaptorCurve::with_range(&found.pcurve, first, last)?).into_upcast();
        let acs = Handle::new(Adaptor3dCurveOnSurface::with_curve(&ghpc, &gahs)?);
        self.validate(&acs).map(Some)
    }

    pub(super) fn try_validate_stored_affine_line(
        &self,
        pcurve: &Handle<dyn Geom2dCurve>,
        range: (f64, f64),
    ) -> Result<Option<bool>, Failure> {
        if !self.is_unit_scale_same_parameter() {
            return Ok(None);
        }
        let plane = plane_of(&self.surface);
        if plane.is_null() {
            return Ok(None);
        }
        let (rf, rl) = hcurve_range(&self.hcurve)?;
        if !same_finite_range(range, (rf, rl))
            || !endpoints_in_surface_trim(&self.surface, pcurve, (rf, rl))?
        {
            return Ok(None);
        }
        Ok(
            (self.try_validate_affine_endpoints(&plane, pcurve, (rf, rl), true)? == Some(true))
                .then_some(true),
        )
    }

    fn is_unit_scale_same_parameter(&self) -> bool {
        self.same_parameter
            && self.tol.is_finite()
            && self.tol > 0.0
            && is_unit_scale(&self.reference_location)
            && is_unit_scale(&self.face_location)
    }

    fn try_validate_affine_line(
        &self,
        plane: &Handle<GeomPlane>,
        found: &EdgePCurve,
    ) -> Result<Option<bool>, Failure> {
        self.try_validate_affine_endpoints(plane, &found.pcurve, (found.first, found.last), false)
    }

    fn try_validate_affine_endpoints(
        &self,
        plane: &Handle<GeomPlane>,
        pcurve: &Handle<dyn Geom2dCurve>,
        (first, last): (f64, f64),
        strict_under_tol: bool,
    ) -> Result<Option<bool>, Failure> {
        let Some(gac) = self.hcurve.downcast_ref::<GeomAdaptorCurve>() else {
            return Ok(None);
        };
        if !is_geom_line(&gac.curve()) || !is_geom2d_line(pcurve) {
            return Ok(None);
        }
        let (Some(plane_ref), Some(pcurve_ref), Some(hcurve_ref)) =
            (plane.get(), pcurve.get(), self.hcurve.get())
        else {
            return Ok(None);
        };
        let tol2 = self.tol * self.tol;
        for parameter in [first, last] {
            let uv = pcurve_ref.value(parameter)?;
            let on_plane = map_plane_point(plane_ref.value(uv.x(), uv.y())?, &self.face_location);
            let d2 = hcurve_ref.value(parameter)?.square_distance(&on_plane);
            if (strict_under_tol && d2 >= tol2) || (!strict_under_tol && d2 > tol2) {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
    }

    fn moved_plane(&self, plane: &Handle<GeomPlane>) -> Result<Handle<GeomPlane>, Failure> {
        if self.face_location.is_identity() {
            return Ok(plane.clone());
        }
        let plane_ref = plane
            .get()
            .ok_or_else(|| null_object("BRepCheck_Edge::InContext: null plane"))?;
        Ok(plane_ref
            .transformed(self.face_location.transformation())?
            .cast::<GeomPlane>())
    }
}

fn project_2d_on_plane(
    c3d: &Handle<dyn GeomCurve>,
    (first, last): (f64, f64),
    plane: &Handle<GeomPlane>,
    gahs: &Handle<dyn Adaptor3dSurface>,
) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    let trimmed: Handle<dyn GeomCurve> =
        Handle::new(GeomTrimmedCurve::new(c3d, first, last, true, true)?).into_upcast();
    let plane_ref = plane
        .get()
        .ok_or_else(|| null_object("BRepCheck_Edge::InContext: null moved plane"))?;
    let direction = plane_ref.position().direction();
    let on_plane = geom_proj_lib::project_on_plane(&trimmed, plane, direction, true)?;
    let curve: Handle<dyn Adaptor3dCurve> =
        Handle::new(GeomAdaptorCurve::with_curve(&on_plane)?).into_upcast();
    let projection = ProjectedCurve::with_curve(gahs, &curve)?;
    make_curve(&projection)
}

fn plane_of(surface: &Handle<dyn GeomSurface>) -> Handle<GeomPlane> {
    match surface.cast::<GeomRectangularTrimmedSurface>().get() {
        Some(trimmed) => trimmed.basis_surface().cast::<GeomPlane>(),
        None => surface.cast::<GeomPlane>(),
    }
}

fn is_unit_scale(location: &Location) -> bool {
    if location.is_identity() {
        return true;
    }
    (location.transformation().scale_factor().abs() - 1.0).abs() <= gp::resolution()
}

fn is_geom_line(curve: &Handle<dyn GeomCurve>) -> bool {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast::<GeomTrimmedCurve>().get() {
        basis = trimmed.basis_curve();
    }
    basis.downcast::<GeomLine>().is_some()
}

fn is_geom2d_line(curve: &Handle<dyn Geom2dCurve>) -> bool {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast::<Geom2dTrimmedCurve>().get() {
        basis = trimmed.basis_curve();
    }
    basis.downcast::<Geom2dLine>().is_some()
}

fn map_plane_point(point: Point3, location: &Location) -> Point3 {
    if location.is_identity() {
        return point;
    }
    point.transformed(location.transformation())
}

fn same_finite_range((f, l): (f64, f64), (rf, rl): (f64, f64)) -> bool {
    let eps = precision::p_confusion();
    rf.is_finite()
        && rl.is_finite()
        && !precision::is_infinite(rf)
        && !precision::is_infinite(rl)
        && (f - rf).abs() <= eps
        && (l - rl).abs() <= eps
}

fn endpoints_in_surface_trim(
    surface: &Handle<dyn GeomSurface>,
    pcurve: &Handle<dyn Geom2dCurve>,
    (rf, rl): (f64, f64),
) -> Result<bool, Failure> {
    let Some(trimmed) = surface.downcast_ref::<GeomRectangularTrimmedSurface>() else {
        return Ok(true);
    };
    let Some(pc) = pcurve.get() else {
        return Ok(false);
    };
    let bounds = trimmed.bounds();
    Ok(uv_within(pc.value(rf)?, bounds) && uv_within(pc.value(rl)?, bounds))
}

fn uv_within(uv: Point2, (u1, u2, v1, v2): (f64, f64, f64, f64)) -> bool {
    uv.x() >= u1 && uv.x() <= u2 && uv.y() >= v1 && uv.y() <= v2
}
