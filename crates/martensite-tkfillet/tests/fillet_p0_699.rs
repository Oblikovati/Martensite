//! Owned regression tests for #699 Slice 1 (P0 quick wins):
//! nearly-flat roof ridge tangency tolerance and L-prism horn-torus corner routing.
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakePrism;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon, BRepBuilderAPIMakeShape,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

fn prism_from_polygon(points: &[(f64, f64)], height: f64) -> Shape {
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for &(x, y) in points {
        poly.add_point(Point3::new(x, y, 0.0)).unwrap();
    }
    poly.close().unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    BRepPrimAPIMakePrism::new(
        &face.into_shape(),
        Vector3::new(0.0, 0.0, height),
        false,
        true,
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone()
}

fn unique_edges(shape: &Shape) -> Vec<Edge> {
    let mut map = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(shape, ShapeEnum::Edge, &mut map).unwrap();
    (1..=map.extent())
        .map(|i| topods::edge(map.find_key(i).unwrap()).unwrap())
        .collect()
}

fn edge_endpoints(edge: &Edge) -> (Point3, Point3) {
    let (v1, v2) = topexp::vertices(edge, false);
    (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap())
}

fn volume_of(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::volume_properties(shape, &mut props, false, false, false).unwrap();
    props.mass()
}

fn area_of(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::surface_properties(shape, &mut props, false, false).unwrap();
    props.mass()
}

fn assert_valid_and_close(shape: &Shape, expected_vol: f64, expected_area: f64) {
    let valid = BRepCheckAnalyzer::new(shape, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap();
    assert!(valid, "filleted solid must pass BRepCheckAnalyzer");
    let vol = volume_of(shape);
    let area = area_of(shape);
    let rel_vol = (vol - expected_vol).abs() / expected_vol;
    let rel_area = (area - expected_area).abs() / expected_area;
    assert!(
        rel_vol < 1.0e-6,
        "volume {vol} diverged from closed-form {expected_vol} (rel={rel_vol:.3e})"
    );
    assert!(
        rel_area < 1.0e-6,
        "area {area} diverged from closed-form {expected_area} (rel={rel_area:.3e})"
    );
}

#[test]
fn nearly_flat_ridge_matches_closed_form_volume_and_area() {
    let ridge_y = 5.0 + 4.0 * martensite_cmath::tan(0.5_f64.to_radians());
    let prism = prism_from_polygon(
        &[
            (0.0, 0.0),
            (8.0, 0.0),
            (8.0, 5.0),
            (4.0, ridge_y),
            (0.0, 5.0),
        ],
        6.0,
    );
    let ridge_edges: Vec<Edge> = unique_edges(&prism)
        .into_iter()
        .filter(|edge| {
            let (p1, p2) = edge_endpoints(edge);
            (p1.x() - 4.0).abs() < 1.0e-6
                && (p2.x() - 4.0).abs() < 1.0e-6
                && (p1.y() - ridge_y).abs() < 1.0e-6
                && (p2.y() - ridge_y).abs() < 1.0e-6
        })
        .collect();
    assert_eq!(ridge_edges.len(), 1, "expected exactly one roof ridge edge");
    let mut maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    maker.add_with_radius(180.0, &ridge_edges[0]).unwrap();
    maker.build(&ProgressRange::default()).unwrap();
    assert!(maker.is_done(), "179 deg roof ridge fillet must succeed");
    let out = maker.shape().unwrap().clone();
    assert_valid_and_close(&out, 240.7947137228925, 236.26625383031265);
}

#[test]
fn l_prism_convex_edges_sweeps_horn_torus_matching_closed_form() {
    let prism = prism_from_polygon(
        &[
            (0.0, 0.0),
            (9.0, 0.0),
            (9.0, 3.0),
            (3.0, 3.0),
            (3.0, 7.0),
            (0.0, 7.0),
        ],
        5.0,
    );
    let edges = unique_edges(&prism);
    assert_eq!(edges.len(), 18, "L-prism must have 18 edges");
    let convex_edges: Vec<Edge> = edges
        .into_iter()
        .filter(|edge| {
            let (p1, p2) = edge_endpoints(edge);
            let is_concave_vertical = (p1.x() - 3.0).abs() < 1.0e-6
                && (p2.x() - 3.0).abs() < 1.0e-6
                && (p1.y() - 3.0).abs() < 1.0e-6
                && (p2.y() - 3.0).abs() < 1.0e-6;
            !is_concave_vertical
        })
        .collect();
    assert_eq!(convex_edges.len(), 17, "expected 17 convex L-prism edges");
    let mut maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    for edge in &convex_edges {
        maker.add_with_radius(1.0, edge).unwrap();
    }
    maker.build(&ProgressRange::default()).unwrap();
    assert!(maker.is_done(), "L-prism convex-edge fillet must succeed");
    let out = maker.shape().unwrap().clone();
    assert_valid_and_close(&out, 177.42388661871328, 198.60735976900786);
}
