//! Unit tests bounding outer T and inner U evaluations on cancelling conical moments (#722).
use super::*;
use martensite_cmath::cos;
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{GeomConicalSurface, GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkmath::gp::{Axis3, Direction3};
use std::f64::consts::PI;

fn natural_conical_wall() -> Face {
    let origin = Point3::new(-1.3, 0.7, 0.2);
    let axis = Axis3::new(
        origin,
        Direction3::new(0.0, 1.0, 0.0).unwrap(),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let semi_angle = 5.0_f64.to_radians();
    let cone: Handle<dyn GeomSurface> =
        Handle::new(GeomConicalSurface::new(axis, semi_angle, 0.5).unwrap()).into_upcast();
    let v_max = 2.0 / cos(semi_angle);
    let trimmed: Handle<dyn GeomSurface> = Handle::new(
        GeomRectangularTrimmedSurface::new(&cone, (0.0, 2.0 * PI), (0.0, v_max), (true, true))
            .unwrap(),
    )
    .into_upcast();
    let mut face = Face::default();
    BRepBuilder::default()
        .make_face_on_surface(&mut face, &trimmed, 1.0e-7)
        .unwrap();
    face
}

#[test]
fn cancelling_conical_wall_moment_stops_in_one_outer_and_inner_pass() {
    let wall = natural_conical_wall();
    let mut surface = BRepGPropFace::new(false);
    surface.load_face(&wall).unwrap();
    surface.load_iso(false, IsoType::IsoU).unwrap();
    let (u_min, _, _, _) = surface.bounds().unwrap();
    let (t_min, t_max) = (
        surface.first_parameter().unwrap(),
        surface.last_parameter().unwrap(),
    );
    // Reference point on the Y-Z symmetry plane so CenterMassX cancels to round-off at every V.
    let symmetry_vertex = Point3::new(-1.3, 1.7, 0.8);
    let tolerance = 1.0e-5;
    let crv_tol = 0.1 * tolerance;
    let floor = ROUND_OFF_SHARE * powi(2.5, value_dimension(1));

    let mut t_func =
        BRepGPropTFunction::new(&surface, symmetry_vertex, true, &[0.0; 3], u_min, crv_tol);
    t_func.set_value_type(ValueType::CenterMassX);
    let mut integral = KronrodSingleIntegration::default();
    let knots = [t_min, t_max];
    let (value, _err) = spans_integral(
        &mut t_func,
        &mut integral,
        &knots,
        (5, crv_tol, tolerance, floor, 1000),
    )
    .unwrap()
    .unwrap();
    assert!(
        value.abs() < 1.0e-13,
        "expected cancelling moment, got {value}"
    );
    let (t_evals, u_evals) = t_func.evaluation_counts();
    assert_eq!(
        t_evals, 5,
        "outer T evaluations should finish in one 5-point pass"
    );
    assert_eq!(
        u_evals, 75,
        "inner U evaluations should finish in one 15-point pass per T point"
    );
}
