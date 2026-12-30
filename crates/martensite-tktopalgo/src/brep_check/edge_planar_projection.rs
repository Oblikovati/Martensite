//! Cached planar pcurve validation for `BRepCheck_Edge::InContext`.
use super::{FaceCheck, hcurve_range};
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::EdgePCurve;
use martensite_tkbrep::topods::{Edge, Face};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurveOnSurface, Adaptor3dSurface};
use martensite_tkg3d::geom::{
    GeomCurve, GeomGeometry, GeomLine, GeomPlane, GeomSurface, GeomTrimmedCurve,
};
use martensite_tkg3d::geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::gp::{self, Point3};
use martensite_tkmath::toploc::Location;

impl FaceCheck<'_> {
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

    fn try_validate_affine_line(
        &self,
        plane: &Handle<GeomPlane>,
        found: &EdgePCurve,
    ) -> Result<Option<bool>, Failure> {
        let Some(gac) = self.hcurve.downcast_ref::<GeomAdaptorCurve>() else {
            return Ok(None);
        };
        if !is_geom_line(&gac.curve()) || !is_geom2d_line(&found.pcurve) {
            return Ok(None);
        }
        let (Some(plane_ref), Some(pcurve_ref), Some(hcurve_ref)) =
            (plane.get(), found.pcurve.get(), self.hcurve.get())
        else {
            return Ok(None);
        };
        let tol2 = self.tol * self.tol;
        for parameter in [found.first, found.last] {
            let uv = pcurve_ref.value(parameter)?;
            let on_plane = map_plane_point(plane_ref.value(uv.x(), uv.y())?, &self.face_location);
            if hcurve_ref.value(parameter)?.square_distance(&on_plane) > tol2 {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
    }

    fn moved_plane(&self, plane: &Handle<GeomPlane>) -> Result<Handle<GeomPlane>, Failure> {
        if self.face_location.is_identity() {
            return Ok(plane.clone());
        }
        let Some(plane_ref) = plane.get() else {
            return Ok(Handle::default());
        };
        Ok(plane_ref
            .transformed(self.face_location.transformation())?
            .cast::<GeomPlane>())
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
