//! Uncontended, lock-free 3D surface snapshot reproducing `GeomAdaptorSurface` /
//! `GeomAdaptorTransformedSurface` / `BRepAdaptorSurface` bit-for-bit (#741).
use super::direct_surface_patch::{
    DirectBSplineSurface, build_bezier_patch, build_bspline_patches, patch_d1, patch_d2,
};
use super::direct_trsf::{d1_transformed, d2_transformed, non_identity, trsf_bits_eq};
use super::surface_span::{Snapped, snap_bounds};
use super::surface_state::{SurfaceData, SurfaceState};
use super::{GeomAdaptorSurface, GeomTransformedSurfaceSource};
use crate::adaptor3d::Adaptor3dSurface;
use crate::geom::elementary_results::surface_d2;
use crate::geom::{GeomSurface, GeomSurfaceD1, GeomSurfaceD2, SurfaceBounds};
use martensite_tkernel::ncollection::Array2;
use martensite_tkernel::standard::{Failure, Handle, project_concrete, project_interface};
use martensite_tkmath::bsplslib::PatchCache;
use martensite_tkmath::elslib;
use martensite_tkmath::gp::{
    Cone3, Cylinder3, Plane3, Point3, Sphere3, Torus3, Transform3, Vector3,
};

const ZERO_VEC: Vector3 = Vector3::new(0.0, 0.0, 0.0);

#[derive(Clone)]
enum DirectSurfaceKind {
    Plane(Plane3),
    Cylinder(Cylinder3),
    Cone(Cone3),
    Sphere(Sphere3),
    Torus(Torus3),
    Bezier(Box<PatchCache>),
    BSpline(Box<DirectBSplineSurface>),
}

/// Owned, lock-free evaluator reproducing `GeomAdaptorSurface` and transformed surface
/// adaptors at 0 ULP without lock acquisitions or virtual dispatches;
/// `let direct = DirectSurfaceEval::from_adaptor(surface);`.
#[derive(Clone)]
pub struct DirectSurfaceEval {
    surface: Handle<dyn GeomSurface>,
    bounds: SurfaceBounds,
    tols: (f64, f64),
    trsf: Option<Transform3>,
    kind: DirectSurfaceKind,
}

impl DirectSurfaceEval {
    /// Projects `GeomAdaptorSurface`, `GeomAdaptorTransformedSurface`, or `BRepAdaptorSurface`
    /// into an unshared direct evaluator when supported;
    /// `let direct = DirectSurfaceEval::from_adaptor(surface);`.
    pub fn from_adaptor(surface: &dyn Adaptor3dSurface) -> Option<Self> {
        if let Some(geom) = project_concrete::<GeomAdaptorSurface>(surface) {
            return geom.direct_evaluator(None);
        }
        if let Some(source) = project_interface::<dyn GeomTransformedSurfaceSource>(surface) {
            return source.transformed_surface().direct_evaluator();
        }
        None
    }

    /// Checks in O(1) whether `self` still matches `surface` and its live spline revision;
    /// `if !direct.matches_adaptor(surface) { ... }`.
    pub fn matches_adaptor(&self, surface: &dyn Adaptor3dSurface) -> bool {
        if let Some(geom) = project_concrete::<GeomAdaptorSurface>(surface) {
            return geom.direct_matches(self, None);
        }
        if let Some(source) = project_interface::<dyn GeomTransformedSurfaceSource>(surface) {
            return source.transformed_surface().direct_matches(self);
        }
        false
    }

    pub(super) fn from_state(state: &SurfaceState, trsf: Option<Transform3>) -> Option<Self> {
        if state.data.has_eval_rep() || state.surface.is_null() {
            return None;
        }
        let kind = build_direct_surface_kind(state)?;
        Some(Self {
            surface: state.surface.clone(),
            bounds: (state.u_first, state.u_last, state.v_first, state.v_last),
            tols: (state.tol_u, state.tol_v),
            trsf: non_identity(trsf),
            kind,
        })
    }

    pub(super) fn matches_state(&self, state: &SurfaceState, trsf: Option<Transform3>) -> bool {
        if state.data.has_eval_rep() || self.surface != state.surface {
            return false;
        }
        if !same_bounds_and_tols(self.bounds, self.tols, state) {
            return false;
        }
        if !trsf_bits_eq(self.trsf, non_identity(trsf)) {
            return false;
        }
        kind_matches_data(&self.kind, &state.data)
    }

    /// Evaluates `D0(u, v)` directly (unsnapped, matching `GeomAdaptorSurface::eval_d0`);
    /// `let p = direct.d0(0.5, 0.5)?;`.
    #[inline]
    pub fn d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        let point = self.raw_d0(u, v)?;
        Ok(match self.trsf {
            Some(trsf) => point.transformed(trsf),
            None => point,
        })
    }

    /// Evaluates `D1(u, v)` directly with adaptor boundary snapping and `IfUVBound`;
    /// `let d1 = direct.d1(0.5, 0.5)?;`.
    #[inline]
    pub fn d1(&self, u: f64, v: f64) -> Result<GeomSurfaceD1, Failure> {
        let snapped = snap_bounds(u, v, self.bounds, self.tols);
        let result = self.raw_d1(u, v, snapped)?;
        Ok(match self.trsf {
            Some(trsf) => d1_transformed(result, trsf),
            None => result,
        })
    }

    /// Evaluates `D2(u, v)` directly with adaptor boundary snapping and `IfUVBound`;
    /// `let d2 = direct.d2(0.5, 0.5)?;`.
    #[inline]
    pub fn d2(&self, u: f64, v: f64) -> Result<GeomSurfaceD2, Failure> {
        let snapped = snap_bounds(u, v, self.bounds, self.tols);
        let result = self.raw_d2(u, v, snapped)?;
        Ok(match self.trsf {
            Some(trsf) => d2_transformed(result, trsf),
            None => result,
        })
    }

    /// Evaluates a D0 parameter grid directly from prebuilt patches when 0-ULP identical
    /// to `GeomGridEvalSurface::evaluate_grid`;
    /// `let grid = direct.try_evaluate_grid_d0(&u_params, &v_params)?;`.
    pub fn try_evaluate_grid_d0(
        &self,
        u_params: &[f64],
        v_params: &[f64],
    ) -> Result<Option<Array2<'static, Point3>>, Failure> {
        direct_surface_grid::try_evaluate_grid(&self.kind, self.trsf, u_params, v_params)
    }

    #[inline]
    fn raw_d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        match &self.kind {
            DirectSurfaceKind::Plane(plane) => Ok(elslib::d0(u, v, plane)),
            DirectSurfaceKind::Cylinder(cylinder) => Ok(elslib::d0(u, v, cylinder)),
            DirectSurfaceKind::Cone(cone) => Ok(elslib::d0(u, v, cone)),
            DirectSurfaceKind::Sphere(sphere) => Ok(elslib::d0(u, v, sphere)),
            DirectSurfaceKind::Torus(torus) => Ok(elslib::d0(u, v, torus)),
            DirectSurfaceKind::Bezier(patch) => patch.d0(u, v),
            DirectSurfaceKind::BSpline(bspline) => bspline.d0(u, v),
        }
    }

    #[inline]
    fn raw_d1(&self, u: f64, v: f64, snapped: Snapped) -> Result<GeomSurfaceD1, Failure> {
        let (su, sv) = (snapped.u, snapped.v);
        let (point, d1u, d1v) = match &self.kind {
            DirectSurfaceKind::Plane(plane) => elslib::d1(su, sv, plane),
            DirectSurfaceKind::Cylinder(cylinder) => elslib::d1(su, sv, cylinder),
            DirectSurfaceKind::Cone(cone) => elslib::d1(su, sv, cone),
            DirectSurfaceKind::Sphere(sphere) => elslib::d1(su, sv, sphere),
            DirectSurfaceKind::Torus(torus) => elslib::d1(su, sv, torus),
            DirectSurfaceKind::Bezier(patch) => return patch_d1(patch, u, v),
            DirectSurfaceKind::BSpline(bspline) => return bspline.d1(u, v, snapped),
        };
        Ok(GeomSurfaceD1 { point, d1u, d1v })
    }

    #[inline]
    fn raw_d2(&self, u: f64, v: f64, snapped: Snapped) -> Result<GeomSurfaceD2, Failure> {
        let (su, sv) = (snapped.u, snapped.v);
        Ok(match &self.kind {
            DirectSurfaceKind::Plane(plane) => plane_d2(elslib::d1(su, sv, plane)),
            DirectSurfaceKind::Cylinder(cylinder) => surface_d2(elslib::d2(su, sv, cylinder)),
            DirectSurfaceKind::Cone(cone) => surface_d2(elslib::d2(su, sv, cone)),
            DirectSurfaceKind::Sphere(sphere) => surface_d2(elslib::d2(su, sv, sphere)),
            DirectSurfaceKind::Torus(torus) => surface_d2(elslib::d2(su, sv, torus)),
            DirectSurfaceKind::Bezier(patch) => patch_d2(patch, u, v)?,
            DirectSurfaceKind::BSpline(bspline) => bspline.d2(u, v, snapped)?,
        })
    }
}

/// Returns the live `GeomBSplineSurface::modification_revision()` of an adapted surface
/// without cloning or transforming geometry; `let rev = adaptor_bspline_surface_revision(surf);`.
pub fn adaptor_bspline_surface_revision(surface: &dyn Adaptor3dSurface) -> Option<u64> {
    if let Some(geom) = project_concrete::<GeomAdaptorSurface>(surface) {
        return geom.bspline_revision();
    }
    if let Some(source) = project_interface::<dyn GeomTransformedSurfaceSource>(surface) {
        return source.transformed_surface().bspline_revision();
    }
    None
}

fn plane_d2((point, d1u, d1v): (Point3, Vector3, Vector3)) -> GeomSurfaceD2 {
    GeomSurfaceD2 {
        point,
        d1u,
        d1v,
        d2u: ZERO_VEC,
        d2v: ZERO_VEC,
        d2uv: ZERO_VEC,
    }
}

fn build_direct_surface_kind(state: &SurfaceState) -> Option<DirectSurfaceKind> {
    Some(match &state.data {
        SurfaceData::Plane(plane) => DirectSurfaceKind::Plane(*plane),
        SurfaceData::Cylinder(cylinder) => DirectSurfaceKind::Cylinder(*cylinder),
        SurfaceData::Cone(cone) => DirectSurfaceKind::Cone(*cone),
        SurfaceData::Sphere(sphere) => DirectSurfaceKind::Sphere(*sphere),
        SurfaceData::Torus(torus) => DirectSurfaceKind::Torus(*torus),
        SurfaceData::Bezier(bezier) if finite_bounds(state) => {
            DirectSurfaceKind::Bezier(build_bezier_patch(bezier)?)
        }
        SurfaceData::BSpline(bspline) if finite_bounds(state) => {
            DirectSurfaceKind::BSpline(build_bspline_patches(bspline)?)
        }
        _ => return None,
    })
}

fn finite_bounds(state: &SurfaceState) -> bool {
    state.u_first.is_finite()
        && state.u_last.is_finite()
        && state.v_first.is_finite()
        && state.v_last.is_finite()
}

fn same_bounds_and_tols(bounds: SurfaceBounds, tols: (f64, f64), state: &SurfaceState) -> bool {
    bounds.0.to_bits() == state.u_first.to_bits()
        && bounds.1.to_bits() == state.u_last.to_bits()
        && bounds.2.to_bits() == state.v_first.to_bits()
        && bounds.3.to_bits() == state.v_last.to_bits()
        && tols.0.to_bits() == state.tol_u.to_bits()
        && tols.1.to_bits() == state.tol_v.to_bits()
}

fn kind_matches_data(kind: &DirectSurfaceKind, data: &SurfaceData) -> bool {
    match (kind, data) {
        (DirectSurfaceKind::BSpline(direct), SurfaceData::BSpline(bspline)) => {
            direct.surface == bspline.surface
                && direct.revision == bspline.surface.modification_revision()
        }
        (DirectSurfaceKind::Bezier(_), SurfaceData::Bezier(_))
        | (DirectSurfaceKind::Plane(_), SurfaceData::Plane(_))
        | (DirectSurfaceKind::Cylinder(_), SurfaceData::Cylinder(_))
        | (DirectSurfaceKind::Cone(_), SurfaceData::Cone(_))
        | (DirectSurfaceKind::Sphere(_), SurfaceData::Sphere(_))
        | (DirectSurfaceKind::Torus(_), SurfaceData::Torus(_)) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::DirectSurfaceEval;
    use crate::geom_adaptor::GeomTransformedSurfaceSource;

    fn check_send_sync<T: ?Sized + Send + Sync>() {}

    #[test]
    fn assert_send_sync() {
        check_send_sync::<DirectSurfaceEval>();
        check_send_sync::<dyn GeomTransformedSurfaceSource>();
    }
}

#[path = "direct_surface_grid.rs"]
mod direct_surface_grid;

#[cfg(test)]
#[path = "direct_surface_eval_tests.rs"]
mod parity_tests;
