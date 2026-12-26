//! Ordered solid assembly, validation, tolerance cap check, and compound wrapping (#699).
use super::convex_round_decline;
use super::types::{ConvexTolerances, GeneratedSurfaceRecord};
use martensite_tkbo::brep_algo_api::BRepAlgoAPICheck;
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topods::{Builder, Compound, Face, Shape, Shell, Solid};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_lib;

/// Assembles all expanded faces into a closed solid, validates topology/geometry,
/// self-intersection, and bounded entity tolerances in strict order, updates generated
/// face tolerances, and wraps the solid in a `Compound`.
pub(super) fn assemble_and_validate_solid(
    builder: &BRepBuilder,
    tol: f64,
    tols: ConvexTolerances,
    planar: &[(usize, Face)],
    cylindrical: &mut [GeneratedSurfaceRecord],
    spherical: &mut [GeneratedSurfaceRecord],
) -> Result<Shape, Failure> {
    let solid = build_oriented_solid(builder, tol, planar, cylindrical, spherical)?;
    validate_solid_ordered(solid.as_ref(), tols)?;
    refresh_surface_tolerances(cylindrical)?;
    refresh_surface_tolerances(spherical)?;
    wrap_in_compound(solid.as_ref())
}

fn build_oriented_solid(
    builder: &BRepBuilder,
    tol: f64,
    planar: &[(usize, Face)],
    cylindrical: &[GeneratedSurfaceRecord],
    spherical: &[GeneratedSurfaceRecord],
) -> Result<Solid, Failure> {
    let mut shell = Shell::default();
    builder.make_shell(&mut shell);
    let all_faces = planar
        .iter()
        .map(|(_, f)| f)
        .chain(cylindrical.iter().chain(spherical).map(|r| &r.face));
    for face in all_faces {
        builder.add(&mut shell, face)?;
    }
    shell.set_closed(true)?;
    let mut solid = Solid::default();
    builder.make_solid(&mut solid);
    builder.add(&mut solid, &shell)?;
    finalize_solid_tolerances(&mut solid, tol)?;
    Ok(solid)
}

fn finalize_solid_tolerances(solid: &mut Solid, tol: f64) -> Result<(), Failure> {
    brep_lib::orient_closed_solid(solid)?;
    brep_lib::same_parameter_shape(solid.as_ref(), tol, true)?;
    brep_lib::update_tolerances(solid.as_ref(), false)?;
    brep_lib::encode_regularity(solid.as_ref(), brep_lib::ENCODE_REGULARITY_TOL_ANG)
}

/// Validates topology/geometry, self-intersection, and entity tolerance caps in strict order.
fn validate_solid_ordered(solid: &Shape, tols: ConvexTolerances) -> Result<(), Failure> {
    if !BRepCheckAnalyzer::new(solid, true, false, false)?.is_valid()? {
        return Err(convex_round_decline(
            "expanded solid failed BRepCheckAnalyzer topology/geometry validation, expected valid closed solid",
        ));
    }
    if !BRepAlgoAPICheck::from_shape(solid, false, true)?.is_valid() {
        return Err(convex_round_decline(
            "expanded solid failed BRepAlgoAPICheck self-intersection check, expected non-self-intersecting solid",
        ));
    }
    check_tolerance_cap(solid, tols)
}

fn check_tolerance_cap(solid: &Shape, tols: ConvexTolerances) -> Result<(), Failure> {
    let cap = tols.tolerance_cap();
    let max_v = BRepTool::max_tolerance(solid, ShapeEnum::Vertex)?;
    let max_e = BRepTool::max_tolerance(solid, ShapeEnum::Edge)?;
    let max_f = BRepTool::max_tolerance(solid, ShapeEnum::Face)?;
    let worst = max_v.max(max_e).max(max_f);
    if worst > cap {
        return Err(convex_round_decline(&format!(
            "expanded solid max entity tolerance = {worst:.3e} (v={max_v:.3e}, e={max_e:.3e}, f={max_f:.3e}) exceeds cap {cap:.3e}, expected <= {cap:.3e}"
        )));
    }
    Ok(())
}

fn refresh_surface_tolerances(records: &mut [GeneratedSurfaceRecord]) -> Result<(), Failure> {
    for rec in records {
        rec.tolerance = BRepTool::face_tolerance(&rec.face)?;
    }
    Ok(())
}

fn wrap_in_compound(solid: &Shape) -> Result<Shape, Failure> {
    let mut comp = Compound::default();
    Builder.make_compound(&mut comp);
    let mut shape: Shape = comp.into();
    Builder.add(&mut shape, solid)?;
    Ok(shape)
}
