//! Regression tests for issue #699 Slice 5:
//! - `edge-round-across-a-square-hole`: filleting an edge across the mouth of a through-hole.
//! - `round-swallowing-a-tiny-face`: rounding both edges of a narrow flat swallowed by the ball.
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICheck, BRepAlgoAPICut};
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakeBox, BRepPrimAPIMakePrism};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon, BRepBuilderAPIMakeShape,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use std::f64::consts::PI;

fn volume(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::volume_properties_eps(shape, &mut props, 1e-9, false, false).unwrap();
    props.mass()
}

fn surface_area(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::surface_properties_eps(shape, &mut props, 1e-9, false).unwrap();
    props.mass()
}

fn shell_count(shape: &Shape) -> usize {
    let mut count = 0;
    let mut ex = Explorer::new(shape, ShapeEnum::Shell, ShapeEnum::Shape).unwrap();
    while ex.more() {
        count += 1;
        ex.next().unwrap();
    }
    count
}

fn unique_edges(shape: &Shape) -> Vec<Edge> {
    let mut out: Vec<Edge> = Vec::new();
    let mut ex = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let edge = topods::edge(ex.current()).unwrap();
        if !out.iter().any(|existing| existing.is_same(&edge)) {
            out.push(edge);
        }
        ex.next().unwrap();
    }
    out
}

fn edge_midpoint(edge: &Edge) -> Point3 {
    let curve = BRepAdaptorCurve::with_edge(edge).unwrap();
    let mid = 0.5 * (curve.first_parameter().unwrap() + curve.last_parameter().unwrap());
    curve.value(mid).unwrap()
}

fn assert_valid_solid(shape: &Shape) {
    assert!(
        BRepCheckAnalyzer::new(shape, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap(),
        "expected BRepCheck-valid solid"
    );
    assert!(
        BRepAlgoAPICheck::from_shape(shape, false, true)
            .unwrap()
            .is_valid(),
        "expected self-intersection-free solid"
    );
    assert_eq!(shell_count(shape), 1, "expected one closed outer shell");
}

/// Block [0,40]x[0,30]x[0,20] with a through-hole [16,24]x[2,10]x[0,20] along Z.
fn block_with_square_hole() -> Shape {
    let block =
        BRepPrimAPIMakeBox::from_points(Point3::new(0.0, 0.0, 0.0), Point3::new(40.0, 30.0, 20.0))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let hole = BRepPrimAPIMakeBox::from_points(
        Point3::new(16.0, 2.0, -1.0),
        Point3::new(24.0, 10.0, 21.0),
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone();
    let cut = BRepAlgoAPICut::from_shapes(&block, &hole).unwrap();
    assert!(cut.is_done());
    cut.shape().to_shape()
}

/// Prism z in [0, 5] on the pentagon obtained by chamfering (10, 10) by `leg`.
fn broken_corner_prism(leg: f64) -> Shape {
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for (x, y) in [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0 - leg),
        (10.0 - leg, 10.0),
        (0.0, 10.0),
    ] {
        poly.add_point(Point3::new(x, y, 0.0)).unwrap();
    }
    poly.close().unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    let mut prism =
        BRepPrimAPIMakePrism::new(&face.into_shape(), Vector3::new(0.0, 0.0, 5.0), false, true)
            .unwrap();
    prism.shape().unwrap().clone()
}

#[test]
fn edge_round_across_a_square_hole() {
    let solid = block_with_square_hole();
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    let mut added = 0;
    for edge in unique_edges(&solid) {
        let mid = edge_midpoint(&edge);
        if mid.y().abs() < 1e-6 && (mid.z() - 20.0).abs() < 1e-6 {
            api.add_with_radius(6.0, &edge).unwrap();
            added += 1;
        }
    }
    assert_eq!(added, 1, "expected the front-top edge (y=0, z=20)");

    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "hole-crossing fillet should succeed");
    let result = api.shape().unwrap().clone();
    assert_valid_solid(&result);

    let q = 4.0 * 5.0_f64.sqrt() + 18.0 * martensite_cmath::asin(2.0 / 3.0);
    let expected_volume = 24000.0 - 1440.0 * (1.0 - PI / 4.0) - 8.0 * (136.0 + q);
    let expected_area = 2.0 * (600.0 - 36.0 * (1.0 - PI / 4.0)) + 3424.0 + 120.0 * PI
        - 48.0 * martensite_cmath::asin(2.0 / 3.0)
        + 2.0 * (136.0 + q)
        + 8.0 * (14.0 + 2.0 * 5.0_f64.sqrt())
        + 160.0;

    let got_volume = volume(&result);
    let got_area = surface_area(&result);
    let vol_rel = (got_volume - expected_volume).abs() / expected_volume;
    let area_rel = (got_area - expected_area).abs() / expected_area;
    assert!(
        vol_rel < 1e-6,
        "volume = {got_volume}, expected {expected_volume} (rel err = {vol_rel:.3e})"
    );
    assert!(
        area_rel < 1e-6,
        "area = {got_area}, expected {expected_area} (rel err = {area_rel:.3e})"
    );
}

#[test]
fn round_swallowing_a_tiny_face() {
    let leg = 1e-4;
    let solid = broken_corner_prism(leg);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    let mut added = 0;
    for edge in unique_edges(&solid) {
        let mid = edge_midpoint(&edge);
        let on_first = (mid.x() - 10.0).abs() < 1e-6
            && (mid.y() - (10.0 - leg)).abs() < 1e-6
            && (mid.z() - 2.5).abs() < 1e-6;
        let on_second = (mid.x() - (10.0 - leg)).abs() < 1e-6
            && (mid.y() - 10.0).abs() < 1e-6
            && (mid.z() - 2.5).abs() < 1e-6;
        if on_first || on_second {
            api.add_with_radius(1.0, &edge).unwrap();
            added += 1;
        }
    }
    assert_eq!(
        added, 2,
        "expected both vertical edges bounding the tiny flat"
    );

    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "tiny-face swallowing fillet should succeed");
    let result = api.shape().unwrap().clone();
    assert_valid_solid(&result);

    let r = 1.0_f64;
    let expected_volume = 5.0 * (100.0 - (1.0 - PI / 4.0) * r * r);
    let expected_area =
        2.0 * (100.0 - (1.0 - PI / 4.0) * r * r) + 5.0 * (40.0 - 2.0 * r + 0.5 * PI * r);

    let got_volume = volume(&result);
    let got_area = surface_area(&result);
    let vol_rel = (got_volume - expected_volume).abs() / expected_volume;
    let area_rel = (got_area - expected_area).abs() / expected_area;
    assert!(
        vol_rel < 1e-6,
        "volume = {got_volume}, expected {expected_volume} (rel err = {vol_rel:.3e})"
    );
    assert!(
        area_rel < 1e-6,
        "area = {got_area}, expected {expected_area} (rel err = {area_rel:.3e})"
    );

    // The narrow flat is gone; every remaining face has macroscopic area.
    let mut ex_f = Explorer::new(&result, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex_f.more() {
        let face_area = surface_area(ex_f.current());
        assert!(
            face_area > 1.0,
            "unexpected sliver face of area {face_area} survived swallowing"
        );
        ex_f.next().unwrap();
    }
}

#[test]
fn wide_chamfer_is_not_swallowed_by_small_rounds() {
    // Chamfer leg = 2.0 (width 2*sqrt(2) ~= 2.83) with r = 0.5 (2 * r * tan(pi/8) ~= 0.414):
    // both 135-degree edges round individually and the chamfer face survives.
    let leg = 2.0;
    let r = 0.5_f64;
    let solid = broken_corner_prism(leg);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in unique_edges(&solid) {
        let mid = edge_midpoint(&edge);
        let on_first = (mid.x() - 10.0).abs() < 1e-6
            && (mid.y() - (10.0 - leg)).abs() < 1e-6
            && (mid.z() - 2.5).abs() < 1e-6;
        let on_second = (mid.x() - (10.0 - leg)).abs() < 1e-6
            && (mid.y() - 10.0).abs() < 1e-6
            && (mid.z() - 2.5).abs() < 1e-6;
        if on_first || on_second {
            api.add_with_radius(r, &edge).unwrap();
        }
    }

    api.build(&ProgressRange::default()).unwrap();
    assert!(
        api.is_done(),
        "wide chamfer double-edge fillet should succeed"
    );
    let result = api.shape().unwrap().clone();
    assert_valid_solid(&result);

    // Each 135-degree corner removes r^2 * (tan(pi/8) - pi/8) per unit height.
    let per_corner = r * r * (2.0_f64.sqrt() - 1.0 - PI / 8.0);
    let expected_volume = 5.0 * (100.0 - 0.5 * leg * leg - 2.0 * per_corner);
    let got_volume = volume(&result);
    assert!(
        (got_volume - expected_volume).abs() < 1e-5,
        "volume = {got_volume}, expected {expected_volume}"
    );
}
