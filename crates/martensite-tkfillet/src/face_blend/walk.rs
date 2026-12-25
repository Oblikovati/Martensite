//! The walking of a face-face blend along its guide and its approximation, with the
//! fillet function of the edge blend.
use super::{FaceBlend, FaceBlendGuide, FaceBlendOptions, face_blend_decline};
use crate::blend_func::{ConstRad, ConstRadInv};
use crate::brep_blend::{
    AppSurfaceOptions, BRepBlendAppFunc, BRepBlendAppSurface, BRepBlendLineHandle,
    BRepBlendWalking, SharedAppFunction, WalkingDomain, WalkingTolerances,
};
use crate::chfi_ds::{ElSpine, lock, shared};
use crate::chfi3d::builder::{approx_surface, face_pcurve};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkgeomalgo::app_blend::AppBlendApprox;
use martensite_tkgeomalgo::geom_api::ProjectPointOnSurf;
use martensite_tkgeombase::approx::SweepFunction;
use martensite_tkgeombase::extrema::ExtAlgo;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::math::Vector;
use martensite_tktopalgo::brep_top_adaptor::BRepTopAdaptorTopolTool;
use std::rc::Rc;

/// The parts of the walking: the bounded guide, the faces and their domains.
struct WalkSetup {
    spine: Handle<ElSpine>,
    surfaces: [Handle<dyn Adaptor3dSurface>; 2],
    domains: [WalkingDomain; 2],
}

/// The guide bounded to the range of the faces, and the restricted faces.
fn setup(guide: &FaceBlendGuide) -> Result<WalkSetup, Failure> {
    let spine = ElSpine::new();
    spine.set_curve(&guide.curve)?;
    spine.set_first_parameter(guide.range.0);
    spine.set_last_parameter(guide.range.1);
    let surfaces: [Handle<dyn Adaptor3dSurface>; 2] =
        [guide.surfaces[0].upcast(), guide.surfaces[1].upcast()];
    let domains: [WalkingDomain; 2] = [
        Rc::new(BRepTopAdaptorTopolTool::with_surface(&surfaces[0])?),
        Rc::new(BRepTopAdaptorTopolTool::with_surface(&surfaces[1])?),
    ];
    Ok(WalkSetup {
        spine: Handle::new(spine),
        surfaces,
        domains,
    })
}

/// The start solution `(u1, v1, u2, v2)`: the projections on both faces of the guide
/// point at `t`, the ball center there.
fn start_solution(guide: &FaceBlendGuide, t: f64) -> Result<Vector<'static>, Failure> {
    let center = guide
        .curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null guide"))?
        .value(t)?;
    let mut x = Vector::with_bounds(1, 4)?;
    for (i, base) in guide.bases.iter().enumerate() {
        let (u, v) = ProjectPointOnSurf::with_surface(center, base, ExtAlgo::Grad)?
            .lower_distance_parameters()?;
        let at = 2 * i as i32;
        x[at + 1] = u;
        x[at + 2] = v;
    }
    Ok(x)
}

/// The length of the guide over the range of the faces.
fn guide_length(guide: &FaceBlendGuide) -> Result<f64, Failure> {
    let c = martensite_tkg3d::geom_adaptor::GeomAdaptorCurve::with_curve(&guide.curve)?;
    let a: &dyn Adaptor3dCurve = &c;
    martensite_tkgeombase::cpnts::AbscissaPoint::length_between(a, guide.range.0, guide.range.1)
}

/// The walking settings: 20 steps over the guide at most, and the deflection of the
/// sections relative to the guide length, as the edge blend scales it.
fn tolerances(
    guide: &FaceBlendGuide,
    options: &FaceBlendOptions,
) -> Result<WalkingTolerances, Failure> {
    Ok(WalkingTolerances {
        max_step: (guide.range.1 - guide.range.0) / 20.,
        tol3d: options.tol3d,
        tol_guide: options.tol3d,
        fleche: guide_length(guide)? * options.fleche,
    })
}

/// The walking from the middle of the guide to both ends of the faces, and its function.
fn walk(
    guide: &FaceBlendGuide,
    radius: f64,
    options: &FaceBlendOptions,
) -> Result<(BRepBlendLineHandle, ConstRad), Failure> {
    let ws = setup(guide)?;
    let hguide: Handle<dyn Adaptor3dCurve> = ws.spine.upcast();
    let [s1, s2] = &ws.surfaces;
    let mut func = ConstRad::new(s1, s2, &hguide)?;
    func.set_radius(radius, guide.choix);
    func.set_section_law(options.law);
    let mut finv = ConstRadInv::new(s1, s2, &hguide);
    finv.set_radius(radius, guide.choix);
    let mut walking = BRepBlendWalking::new(s1, s2, &ws.domains[0], &ws.domains[1], &ws.spine);
    let t0 = 0.5 * (guide.range.0 + guide.range.1);
    let start = start_solution(guide, t0)?;
    let settings = tolerances(guide, options)?;
    walking.perform(
        &mut func,
        &mut finv,
        (t0, guide.range.1),
        settings,
        &start,
        true,
    )?;
    if !walking.is_done() {
        return Err(face_blend_decline(&format!(
            "no section of radius = {radius} at the guide parameter {t0}, expected a ball that touches both faces there"
        )));
    }
    walking.complete(&mut func, &mut finv, guide.range.0)?;
    Ok((walking.line()?.clone(), func))
}

/// The walking, then the approximation of its sections.
pub(super) fn walk_and_approximate(
    guide: &FaceBlendGuide,
    radius: f64,
    options: FaceBlendOptions,
) -> Result<FaceBlend, Failure> {
    let (lin, func) = walk(guide, radius, &options)?;
    let app: SharedAppFunction = shared(func);
    let the_func: Handle<dyn SweepFunction> = Handle::new(BRepBlendAppFunc::new(
        &lin,
        &app,
        options.tol3d,
        options.tol2d,
    )?)
    .into_upcast();
    let (first, last) = {
        let l = lock(&lin);
        (l.point(1)?.parameter(), l.point(l.nb_points())?.parameter())
    };
    let approx = BRepBlendAppSurface::new(
        &the_func,
        first,
        last,
        AppSurfaceOptions {
            tol3d: options.tol3d,
            tol2d: options.tol2d,
            tol_angular: options.tol_angular,
            continuity: Continuity::C1,
            degmax: 20,
            segmax: 5000,
        },
    )?;
    if !AppBlendApprox::is_done(&approx) {
        return Err(Failure::with_message(
            "StdFail_NotDone",
            &format!(
                "FaceBlend: approximation of {} sections failed",
                lock(&lin).nb_points()
            ),
        ));
    }
    Ok(FaceBlend {
        surface: approx_surface(&approx)?,
        contacts: [face_pcurve(&approx, 1)?, face_pcurve(&approx, 2)?],
        tolerance: approx.tol_reached()?.0,
        guide: guide.curve.clone(),
    })
}
