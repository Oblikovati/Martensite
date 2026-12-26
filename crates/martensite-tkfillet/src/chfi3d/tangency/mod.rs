//! ChFi3d::IsTangentFaces.
use martensite_tkbrep::brep_tools::FaceSurfaceCurves;
use martensite_tkbrep::{
    brep::BRepTool,
    brep_adaptor::BRepAdaptorSurface,
    topods::{Edge, Face},
};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkgeomalgo::local_analysis::{
    LocalAnalysisStatusErrorType, LocalAnalysisSurfaceContinuity, SurfaceContinuityTolerances,
};
use martensite_tkmath::{geom_abs::Shape, gp::Direction3};
use martensite_tktopalgo::brep_top_adaptor::BRepTopAdaptorTopolTool;

/// Legacy G1 normal-angle tolerance in radians (~5.73 deg) kept by `is_tangent_faces`
/// for offset analysis, walk overflow, chamfer contours, and BSpline contour chaining.
const LEGACY_TANGENCY_G1_TOL: f64 = 0.1;

/// Check sampled surface continuity and oriented middle normals using the legacy `0.1`
/// rad G1 threshold; `is_tangent_faces(&edge,&first,&second,Shape::G1)?`.
pub fn is_tangent_faces(
    edge: &Edge,
    first: &Face,
    second: &Face,
    order: Shape,
) -> Result<bool, Failure> {
    is_tangent_faces_with_angle(edge, first, second, order, LEGACY_TANGENCY_G1_TOL)
}

/// Check sampled surface continuity and oriented middle normals using `g1_angle` (in
/// radians) as the G1 normal-angle threshold;
/// `is_tangent_faces_with_angle(&edge,&first,&second,Shape::G1,5.0e-3)?`.
pub fn is_tangent_faces_with_angle(
    edge: &Edge,
    first: &Face,
    second: &Face,
    order: Shape,
    g1_angle: f64,
) -> Result<bool, Failure> {
    validate_g1_angle(g1_angle)?;
    if order == Shape::G1
        && g1_angle >= 1.0e-3
        && BRepTool::continuity_on_faces(edge, first, second)? != Shape::C0
    {
        return Ok(true);
    }
    let tolerance = (1.5 * BRepTool::edge_tolerance(edge)?).max(0.001);
    let Some(geometry) = FaceSurfaceCurves::load(edge, first, second)? else {
        return Ok(false);
    };
    let samples = sample_count(first)?.max(sample_count(second)?);
    let tolerances = continuity_tolerances(tolerance, g1_angle);
    if !sample_continuity(&geometry, order, &tolerances, samples)? {
        return Ok(false);
    }
    compatible_normals(&geometry, first, second)
}

fn validate_g1_angle(g1_angle: f64) -> Result<(), Failure> {
    if g1_angle.is_finite() && g1_angle >= 0.0 {
        return Ok(());
    }
    Err(Failure::with_message(
        "Standard_DomainError",
        &format!(
            "is_tangent_faces_with_angle: g1_angle = {g1_angle}, expected finite angle >= 0.0"
        ),
    ))
}

fn sample_count(face: &Face) -> Result<i32, Failure> {
    let surface: Handle<dyn Adaptor3dSurface> =
        Handle::new(BRepAdaptorSurface::with_face(face, true)?).into_upcast();
    BRepTopAdaptorTopolTool::with_surface(&surface)?.nb_samples()
}

fn sample_continuity(
    geometry: &FaceSurfaceCurves,
    order: Shape,
    tolerances: &SurfaceContinuityTolerances,
    samples: i32,
) -> Result<bool, Failure> {
    let delta = (geometry.last - geometry.first) / f64::from(samples - 1);
    let mut parameter = geometry.first;
    let mut not_done = 0;
    for index in 1..=samples {
        if index == samples {
            parameter = geometry.last;
        }
        match continuity_sample(geometry, parameter, order, tolerances)? {
            None => not_done += 1,
            Some(false) => return Ok(false),
            Some(true) => (),
        }
        parameter += delta;
    }
    Ok(not_done != samples)
}

fn continuity_sample(
    geometry: &FaceSurfaceCurves,
    parameter: f64,
    order: Shape,
    tolerances: &SurfaceContinuityTolerances,
) -> Result<Option<bool>, Failure> {
    let analysis = LocalAnalysisSurfaceContinuity::on_curves(
        (&geometry.first_curve, &geometry.second_curve),
        parameter,
        &geometry.first_surface,
        &geometry.second_surface,
        order,
        tolerances,
    )?;
    if analysis.is_done() {
        return sample_satisfies(&analysis, order).map(Some);
    }
    // This C2 failure is accepted without counting it toward the all-failed case.
    Ok((order == Shape::C2
        && analysis.status_error() == Some(LocalAnalysisStatusErrorType::NullSecondDerivative))
    .then_some(true))
}

fn continuity_tolerances(c0_tolerance: f64, g1_angle: f64) -> SurfaceContinuityTolerances {
    SurfaceContinuityTolerances {
        eps_c0: c0_tolerance,
        eps_c1: LEGACY_TANGENCY_G1_TOL,
        eps_c2: LEGACY_TANGENCY_G1_TOL,
        eps_g1: g1_angle,
        ..Default::default()
    }
}
fn sample_satisfies(
    analysis: &LocalAnalysisSurfaceContinuity,
    order: Shape,
) -> Result<bool, Failure> {
    if order == Shape::G1 {
        analysis.is_g1()
    } else {
        analysis.is_g2()
    }
}
fn compatible_normals(
    geometry: &FaceSurfaceCurves,
    first: &Face,
    second: &Face,
) -> Result<bool, Failure> {
    let parameter = (geometry.first + geometry.last) / 2.;
    let mut first_normal = Direction3::default();
    let mut second_normal = Direction3::default();
    // Nt's bool result is deliberately ignored, which keeps a default direction on false.
    martensite_tkbool::top_ope_brep_tool::nt(
        geometry.first_curve.value(parameter)?,
        first,
        &mut first_normal,
    )?;
    martensite_tkbool::top_ope_brep_tool::nt(
        geometry.second_curve.value(parameter)?,
        second,
        &mut second_normal,
    )?;
    Ok(first_normal.dot(second_normal) >= 0.)
}
