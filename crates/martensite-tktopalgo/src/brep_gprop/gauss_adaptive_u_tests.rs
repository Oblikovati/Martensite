//! Unit tests of the behavior-2 inner-integral inputs (#700).
use super::{box_area, continuity_breaks, inner_mass_scale, merged_knots};
use crate::brep_builder_api::BRepBuilderAPIMakeFace;
use crate::brep_gprop::BRepGPropFace;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{
    GeomBSplineCurve, GeomCurve, GeomSurface, GeomSurfaceOfLinearExtrusion,
};
use martensite_tkmath::gp::{Direction3, Point3};

fn extrusion_tool(curve: Handle<dyn GeomCurve>, (u1, u2): (f64, f64)) -> BRepGPropFace {
    let direction = Direction3::new(0., 0., 1.).unwrap();
    let surface: Handle<dyn GeomSurface> =
        Handle::new(GeomSurfaceOfLinearExtrusion::new(&curve, direction).unwrap()).cast();
    let face = BRepBuilderAPIMakeFace::from_surface_bounds(&surface, (u1, u2, 0., 2.), 1e-9)
        .unwrap()
        .face()
        .unwrap();
    BRepGPropFace::with_face(&face, false).unwrap()
}

/// A clamped cubic B-spline on the x axis, monotone in x, with interior knots 1, 2 and 3.
fn straight_spline() -> Handle<dyn GeomCurve> {
    let mut poles = Array1::with_bounds(1, 7).unwrap();
    for i in 1..=7 {
        poles
            .set_value(i, Point3::new(f64::from(i), 0., 0.))
            .unwrap();
    }
    let mut knots = Array1::with_bounds(1, 5).unwrap();
    let mut mults = Array1::with_bounds(1, 5).unwrap();
    for i in 1..=5 {
        knots.set_value(i, f64::from(i - 1)).unwrap();
        mults
            .set_value(i, if i == 1 || i == 5 { 4 } else { 1 })
            .unwrap();
    }
    Handle::new(GeomBSplineCurve::new(&poles, &knots, &mults, 3, false).unwrap()).into_upcast()
}

#[test]
fn merged_knots_are_ascending_and_distinct() {
    let merged = merged_knots(&[0., 2., 4.], &[1., 2., 3., 0.]);
    assert_eq!(merged, vec![0., 1., 2., 3., 4.]);
}

#[test]
fn continuity_breaks_of_an_extruded_spline_are_its_knots_in_the_face_range() {
    let tool = extrusion_tool(straight_spline(), (0.5, 3.5));
    let breaks = continuity_breaks(&tool).unwrap();
    assert_eq!(breaks, vec![0.5, 1., 2., 3., 3.5]);
}

#[test]
fn inner_mass_scale_is_the_box_area_per_unit_v() {
    // The box is the strip swept by the curve over u in [1, 3] and v in [0, 2]: its area
    // over the v extent is the length of that arc, x(3) - x(1) for a monotone x-axis curve.
    let tool = extrusion_tool(straight_spline(), (1., 3.));
    let area = box_area(&tool, Point3::new(0., 0., 0.)).unwrap();
    let scale = inner_mass_scale(area, &tool).unwrap();
    assert!(
        (area - 2. * scale).abs() <= 1e-12 * area,
        "area {area}, scale {scale}"
    );
    let (start, end) = (tool_point_x(&tool, 1.), tool_point_x(&tool, 3.));
    assert!(
        (scale - (end - start)).abs() <= 1e-12 * scale,
        "scale {scale}, length {}",
        end - start
    );
}

fn tool_point_x(tool: &BRepGPropFace, u: f64) -> f64 {
    tool.normal(u, 0.).unwrap().0.x()
}
