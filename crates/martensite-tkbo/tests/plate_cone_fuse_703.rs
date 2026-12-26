//! Regression tests for #703: `get_face_off` must not misclassify an exterior tangent
//! face as internal when the shared edge's 3D curve lies within edge tolerance of a cone.
use martensite_tkbo::{
    bop_tools,
    brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse},
    int_tools::Context,
};
use martensite_tkbrep::{
    brep::{BRepBuilder, BRepTool},
    topexp::Explorer,
    topods::{Face, Shape, Wire},
};
use martensite_tkernel::standard::Handle;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
use martensite_tkg3d::{
    geom::{GeomCircle, GeomConicalSurface, GeomCurve, GeomSurface, GeomToroidalSurface},
    top_abs::{Orientation, ShapeEnum},
};
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis1, Axis2, Axis2d, Axis3, Direction2, Direction3, Point2, Point3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeCone, BRepPrimAPIMakeCylinder, BRepPrimAPIMakeOneAxis, BRepPrimAPIMakeRevol,
};
use martensite_tktopalgo::{
    brep_builder_api::{
        BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
        BRepBuilderAPIMakeWire,
    },
    brep_check::BRepCheckAnalyzer,
    brep_gprop::BRepGProp,
};

fn dx() -> Direction3 {
    Direction3::new(1., 0., 0.).unwrap()
}

fn dz() -> Direction3 {
    Direction3::new(0., 0., 1.).unwrap()
}

fn volume(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::volume_properties(shape, &mut props, false, false, false).unwrap();
    props.mass()
}

fn fuse(a: &Shape, b: &Shape) -> Shape {
    let op = BRepAlgoAPIFuse::from_shapes(a, b).unwrap();
    assert!(op.is_done(), "fuse did not finish");
    op.shape().to_shape()
}

fn cut(a: &Shape, b: &Shape) -> Shape {
    let op = BRepAlgoAPICut::from_shapes(a, b).unwrap();
    assert!(op.is_done(), "cut did not finish");
    op.shape().to_shape()
}

fn z_cylinder(radius: f64, z0: f64, z1: f64) -> Shape {
    let axes = Axis2::new(Point3::new(0., 0., z0), dz()).unwrap();
    BRepPrimAPIMakeCylinder::with_axes(axes, radius, z1 - z0)
        .solid()
        .unwrap()
        .into_shape()
}

fn plate_and_cone(r0: f64, alpha: f64) -> Shape {
    let plate = cut(&z_cylinder(20., -5., 0.), &z_cylinder(6.2, -3., 1.));
    let t = martensite_cmath::tan(alpha);
    let r1 = r0 + 4. * t;
    let r2 = r0 - 8. * t;
    let axes = Axis2::new(Point3::new(0., 0., -4.), dz()).unwrap();
    let cone = BRepPrimAPIMakeCone::with_axes(axes, r1, r2, 12.)
        .unwrap()
        .solid()
        .unwrap()
        .into_shape();
    fuse(&plate, &cone)
}

/// Closed revolved tangent-fillet spandrel between `z = 0` and the coaxial cone of half-angle
/// `alpha` and radius `r0` at `z = 0`, for rolling-ball radius `radius = 2.0`.
fn revolved_spandrel(r0: f64, alpha: f64, radius: f64) -> Shape {
    let (sa, ca) = (martensite_cmath::sin(alpha), martensite_cmath::cos(alpha));
    let rc = r0 + radius * (1. - sa) / ca;
    let r_cone = rc - radius * ca;
    let z_cone = radius * (1. - sa);
    let p_corner = Point3::new(r0, 0., 0.);
    let p_plate = Point3::new(rc, 0., 0.);
    let p_cone = Point3::new(r_cone, 0., z_cone);
    // Circular arc in the XZ plane centered at (rc, 0, radius), tangent to z = 0 at p_plate
    // and tangent to the cone generator at p_cone (y_dir = z × x = +Z).
    let center = Point3::new(rc, 0., radius);
    let arc_axes = Axis2::with_x_direction(
        center,
        Direction3::new(0., 1., 0.).unwrap(),
        Direction3::new(-1., 0., 0.).unwrap(),
    )
    .unwrap();
    let circle: Handle<dyn GeomCurve> =
        Handle::new(GeomCircle::new(arc_axes, radius).unwrap()).into_upcast();
    let e_arc =
        BRepBuilderAPIMakeEdge::from_curve_params(&circle, -std::f64::consts::FRAC_PI_2, -alpha)
            .unwrap()
            .edge()
            .unwrap();
    let e_cone = BRepBuilderAPIMakeEdge::from_points(p_cone, p_corner)
        .unwrap()
        .edge()
        .unwrap();
    let e_plate = BRepBuilderAPIMakeEdge::from_points(p_corner, p_plate)
        .unwrap()
        .edge()
        .unwrap();
    let mut wire = BRepBuilderAPIMakeWire::new();
    wire.add_edge(&e_plate).unwrap();
    wire.add_edge(&e_arc).unwrap();
    wire.add_edge(&e_cone).unwrap();
    let profile = BRepBuilderAPIMakeFace::from_wire(&wire.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .into_shape();
    let axis = Axis1::new(Point3::new(0., 0., 0.), dz());
    let revolved = BRepPrimAPIMakeRevol::new(&profile, axis, std::f64::consts::TAU, false)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let solids: Vec<Shape> = Explorer::new(&revolved, ShapeEnum::Solid, ShapeEnum::Shape)
        .unwrap()
        .collect();
    assert_eq!(
        solids.len(),
        1,
        "expected MakeRevol to build a closed solid"
    );
    solids[0].clone()
}

fn uv_line(u0: f64, v0: f64, du: f64, dv: f64) -> Handle<dyn Geom2dCurve> {
    Handle::new(Geom2dLine::new(Axis2d::new(
        Point2::new(u0, v0),
        Direction2::new(du, dv).unwrap(),
    )))
    .into_upcast()
}

fn make_shared_band(
    surf: &Handle<dyn GeomSurface>,
    v0: f64,
    v1: f64,
    shared_edge: &martensite_tkbrep::topods::Edge,
    shared_at_v1: bool,
) -> Face {
    let pi = std::f64::consts::PI;
    let builder = BRepBuilder::default();
    let mut e_bottom =
        BRepBuilderAPIMakeEdge::from_pcurve_params(&uv_line(0., v0, 1., 0.), surf, 0., pi)
            .unwrap()
            .edge()
            .unwrap();
    let mut e_top =
        BRepBuilderAPIMakeEdge::from_pcurve_params(&uv_line(0., v1, 1., 0.), surf, 0., pi)
            .unwrap()
            .edge()
            .unwrap();
    let e_right =
        BRepBuilderAPIMakeEdge::from_pcurve_params(&uv_line(pi, v0, 0., 1.), surf, 0., v1 - v0)
            .unwrap()
            .edge()
            .unwrap();
    let mut e_left =
        BRepBuilderAPIMakeEdge::from_pcurve_params(&uv_line(0., v0, 0., 1.), surf, 0., v1 - v0)
            .unwrap()
            .edge()
            .unwrap();
    e_top.set_orientation(Orientation::Reversed);
    e_left.set_orientation(Orientation::Reversed);
    if shared_at_v1 {
        let mut s = shared_edge.clone();
        s.set_orientation(Orientation::Reversed);
        e_top = s;
    } else {
        let mut s = shared_edge.clone();
        s.set_orientation(Orientation::Forward);
        e_bottom = s;
    }
    let mut face = Face::default();
    builder.make_face_on_surface(&mut face, surf, 1e-7).unwrap();
    let mut wire = Wire::default();
    builder.make_wire(&mut wire);
    for edge in [&e_bottom, &e_right, &e_top, &e_left] {
        builder.add(&mut wire, edge).unwrap();
    }
    builder.add(&mut face, &wire).unwrap();
    let shared_v = if shared_at_v1 { v1 } else { v0 };
    builder
        .update_edge_pcurve_on_face(shared_edge, &uv_line(0., shared_v, 1., 0.), &face, 7.2e-6)
        .unwrap();
    face
}

#[test]
fn internal_face_between_does_not_misclassify_exterior_tangent_face_when_edge_has_tolerance_gap() {
    // Reproduces the exact numerical failure of #703 directly at `internal_face_between`:
    // a cone (semi_angle = -0.3) split at z_c = 1.408960, an exterior tangent torus curving
    // outward (+n) with R = 2, and a shared circular edge shifted inward by 6e-7 (within
    // etol = 7.2e-6), so `proj_ps` rejects `frame.point` on the lower cone face.
    let (r0, alpha, radius) = (5.0_f64, 0.3_f64, 2.0_f64);
    let (sa, ca) = (martensite_cmath::sin(alpha), martensite_cmath::cos(alpha));
    let rc = r0 + radius * (1. - sa) / ca;
    let r_contact = rc - radius * ca;
    let z_contact = radius * (1. - sa);
    let v_contact = (z_contact + 4.0) / ca;

    let cone_pos = Axis3::new(Point3::new(0., 0., -4.), dz(), dx()).unwrap();
    let cone_surf: Handle<dyn GeomSurface> = Handle::new(
        GeomConicalSurface::new(cone_pos, -alpha, r0 + 4. * martensite_cmath::tan(alpha)).unwrap(),
    )
    .into_upcast();
    let torus_pos = Axis3::new(Point3::new(0., 0., radius), dz(), dx()).unwrap();
    let torus_surf: Handle<dyn GeomSurface> =
        Handle::new(GeomToroidalSurface::new(torus_pos, rc, radius).unwrap()).into_upcast();

    let shifted_circle: Handle<dyn GeomCurve> = Handle::new(
        GeomCircle::new(
            Axis2::new(Point3::new(0., 0., z_contact + 2e-7), dz()).unwrap(),
            r_contact - 6e-7,
        )
        .unwrap(),
    )
    .into_upcast();
    let edge = BRepBuilderAPIMakeEdge::from_curve_params(&shifted_circle, 0., std::f64::consts::PI)
        .unwrap()
        .edge()
        .unwrap();
    BRepBuilder::default()
        .update_edge_tolerance(&edge, 7.2e-6)
        .unwrap();

    let c_lower = make_shared_band(&cone_surf, 4.0 / ca, v_contact, &edge, true);
    let c_upper = make_shared_band(&cone_surf, v_contact, 12.0 / ca, &edge, false);
    let blend = make_shared_band(
        &torus_surf,
        std::f64::consts::PI + alpha,
        1.5 * std::f64::consts::PI,
        &edge,
        false,
    );
    assert!(BRepTool::edge_tolerance(&edge).unwrap() >= 7e-6);

    let ctx = Context::default();
    let state = bop_tools::internal_face_between(&blend, &edge, &c_lower, &c_upper, &ctx).unwrap();
    // The blend curves strictly outside the cone: state must be 0 (outside) or 2 (ambiguous,
    // falling back to 3D solid classification), never 1 (inside).
    assert_ne!(
        state, 1,
        "exterior tangent blend face must not be classified as internal (state={state})"
    );
}

#[test]
fn fuse_plate_and_cone_with_revolved_spandrel_preserves_outer_shell_in_both_orders() {
    for alpha in [0.1_f64, 0.2, 0.3, 0.4] {
        let base = plate_and_cone(5.0, alpha);
        let spandrel = revolved_spandrel(5.0, alpha, 2.0);
        let expected_volume = volume(&base) + volume(&spandrel);

        for (label, fused) in [
            ("base_then_spandrel", fuse(&base, &spandrel)),
            ("spandrel_then_base", fuse(&spandrel, &base)),
        ] {
            assert!(
                BRepCheckAnalyzer::new(&fused, true, false, false)
                    .unwrap()
                    .is_valid()
                    .unwrap(),
                "alpha={alpha} {label}: invalid fused solid"
            );
            let solids: Vec<Shape> = Explorer::new(&fused, ShapeEnum::Solid, ShapeEnum::Shape)
                .unwrap()
                .collect();
            assert_eq!(solids.len(), 1, "alpha={alpha} {label}: expected 1 solid");
            let shells: Vec<Shape> = Explorer::new(&solids[0], ShapeEnum::Shell, ShapeEnum::Shape)
                .unwrap()
                .collect();
            assert_eq!(
                shells.len(),
                2,
                "alpha={alpha} {label}: expected outer growth shell + internal moat shell"
            );
            let got = volume(&fused);
            assert!(
                (got - expected_volume).abs() < 1e-3,
                "alpha={alpha} {label}: got volume {got}, expected {expected_volume}"
            );
        }
    }
}
