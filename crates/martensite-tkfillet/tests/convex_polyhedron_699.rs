//! Owned regression tests for #699 Slice 3: convex polyhedron exact morphological
//! rounding `(P ⊖ B_R) ⊕ B_R` conditioned fast path on all 5 brep-bench polyhedra,
//! box sanity check, and radius-too-large decline.
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::Point3;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeSolid, BRepBuilderAPISewing,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use martensite_tktopalgo::brep_lib;
use std::f64::consts::PI;

fn polyhedron_solid(vertices: &[[f64; 3]], faces: &[&[usize]]) -> Shape {
    let mut sewing = BRepBuilderAPISewing::new(1.0e-6, true, true, true, false);
    for loop_ids in faces {
        let mut poly = BRepBuilderAPIMakePolygon::new();
        for &vi in *loop_ids {
            let [x, y, z] = vertices[vi];
            poly.add_point(Point3::new(x, y, z)).unwrap();
        }
        poly.close().unwrap();
        let wire = poly.wire().unwrap();
        let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)
            .unwrap()
            .face()
            .unwrap();
        sewing.add(&face).unwrap();
    }
    sewing.perform(&ProgressRange::default()).unwrap();
    let shell = topods::shell(sewing.sewed_shape()).unwrap();
    let mut solid = BRepBuilderAPIMakeSolid::from_shell(&shell)
        .unwrap()
        .solid()
        .unwrap();
    brep_lib::orient_closed_solid(&mut solid).unwrap();
    let shape = solid.into_shape();
    assert!(
        BRepCheckAnalyzer::new(&shape, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap(),
        "input test polyhedron must be valid"
    );
    shape
}

fn unique_edges(shape: &Shape) -> Vec<Edge> {
    let mut map = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(shape, ShapeEnum::Edge, &mut map).unwrap();
    (1..=map.extent())
        .map(|i| topods::edge(map.find_key(i).unwrap()).unwrap())
        .collect()
}

fn round_all_edges(shape: &Shape, radius: f64) -> Shape {
    let edges = unique_edges(shape);
    let mut api = BRepFilletAPIMakeFillet::new(shape, FilletShape::Rational).unwrap();
    for edge in &edges {
        api.add_with_radius(radius, edge).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "MakeFillet must succeed");
    assert_eq!(api.nb_faulty_contours(), 0);
    assert_eq!(api.nb_faulty_vertices(), 0);
    assert!(!api.has_result());
    api.shape().unwrap().clone()
}

fn volume_and_area(shape: &Shape) -> (f64, f64) {
    let mut vp = GProps::new();
    BRepGProp::volume_properties_eps(shape, &mut vp, 1.0e-8, false, false).unwrap();
    let mut sp = GProps::new();
    BRepGProp::surface_properties_eps(shape, &mut sp, 1.0e-8, false).unwrap();
    (vp.mass(), sp.mass())
}

fn assert_valid_and_matches(name: &str, result: &Shape, expected_vol: f64, expected_area: f64) {
    let valid = BRepCheckAnalyzer::new(result, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap();
    assert!(valid, "{name}: BRepCheckAnalyzer must report valid");
    let (vol, area) = volume_and_area(result);
    let rel_v = (vol - expected_vol).abs() / expected_vol;
    let rel_a = (area - expected_area).abs() / expected_area;
    assert!(
        rel_v < 1.0e-6,
        "{name}: volume {vol} vs expected {expected_vol} (rel err {rel_v:.3e})"
    );
    assert!(
        rel_a < 1.0e-6,
        "{name}: area {area} vs expected {expected_area} (rel err {rel_a:.3e})"
    );
}

fn corner_cut_block() -> Shape {
    let verts = [
        [6.0, 0.0, 0.0],
        [0.0, 4.0, 0.0],
        [0.0, 0.0, 2.0],
        [20.0, 0.0, 0.0],
        [20.0, 14.0, 0.0],
        [0.0, 14.0, 0.0],
        [20.0, 0.0, 10.0],
        [20.0, 14.0, 10.0],
        [0.0, 14.0, 10.0],
        [0.0, 0.0, 10.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 2, 1],
        &[0, 1, 5, 4, 3],
        &[9, 6, 7, 8],
        &[0, 3, 6, 9, 2],
        &[5, 8, 7, 4],
        &[1, 2, 9, 8, 5],
        &[3, 4, 7, 6],
    ];
    polyhedron_solid(&verts, faces)
}

#[test]
fn box_all_edges_exact_sanity() {
    let (a, r) = (10.0, 2.0);
    let solid = BRepPrimAPIMakeBox::from_sizes(a, a, a)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let result = round_all_edges(&solid, r);
    let c = a - 2.0 * r;
    let expected_vol = martensite_cmath::powi(c, 3)
        + 6.0 * c * c * r
        + 3.0 * PI * r * r * c
        + (4.0 / 3.0) * PI * martensite_cmath::powi(r, 3);
    let expected_area = 6.0 * c * c + 6.0 * PI * r * c + 4.0 * PI * r * r;
    assert_valid_and_matches("box-all-edges", &result, expected_vol, expected_area);
}

#[test]
fn octahedron_all_edges() {
    let verts = [
        [10.0, 0.0, 0.0],
        [-10.0, 0.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, -10.0, 0.0],
        [0.0, 0.0, 10.0],
        [0.0, 0.0, -10.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 2, 4],
        &[2, 1, 4],
        &[1, 3, 4],
        &[3, 0, 4],
        &[2, 0, 5],
        &[1, 2, 5],
        &[3, 1, 5],
        &[0, 3, 5],
    ];
    let solid = polyhedron_solid(&verts, faces);
    assert_eq!(unique_edges(&solid).len(), 12);
    let result = round_all_edges(&solid, 2.0);
    assert_valid_and_matches(
        "octahedron-all-edges",
        &result,
        1_270.765_708_917_430_1,
        619.295_046_509_691_2,
    );
}

#[test]
fn rectangular_pyramid_all_edges() {
    let verts = [
        [-10.0, -6.0, 0.0],
        [10.0, -6.0, 0.0],
        [10.0, 6.0, 0.0],
        [-10.0, 6.0, 0.0],
        [0.0, 0.0, 12.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 3, 2, 1],
        &[0, 1, 4],
        &[1, 2, 4],
        &[2, 3, 4],
        &[3, 0, 4],
    ];
    let solid = polyhedron_solid(&verts, faces);
    assert_eq!(unique_edges(&solid).len(), 8);
    let result = round_all_edges(&solid, 1.5);
    assert_valid_and_matches(
        "rectangular-pyramid-all-edges",
        &result,
        848.690_972_160_223_9,
        527.660_726_666_457_4,
    );
}

#[test]
fn corner_cut_block_every_edge_rounded_to_its_cut() {
    let solid = corner_cut_block();
    assert_eq!(unique_edges(&solid).len(), 15);
    let result = round_all_edges(&solid, 3.0);
    assert_valid_and_matches(
        "corner-cut-block-to-its-cut",
        &result,
        2_496.230_016_469_244,
        1_003.185_789_489_240_3,
    );
}

#[test]
fn corner_cut_block_every_edge_rounded_past_its_cut() {
    let solid = corner_cut_block();
    assert_eq!(unique_edges(&solid).len(), 15);
    let result = round_all_edges(&solid, 4.0);
    assert_valid_and_matches(
        "corner-cut-block-past-its-cut",
        &result,
        2_281.392_222_255_062_7,
        919.716_754_404_113_7,
    );
}

#[test]
fn tapered_block_every_edge_rounded_past_its_top() {
    let t15 = martensite_cmath::tan(15.0 * PI / 180.0);
    let hx1 = 12.0 - 20.0 * t15;
    let hy1 = 8.0 - 20.0 * t15;
    let verts = [
        [-12.0, -8.0, 0.0],
        [12.0, -8.0, 0.0],
        [12.0, 8.0, 0.0],
        [-12.0, 8.0, 0.0],
        [-hx1, -hy1, 20.0],
        [hx1, -hy1, 20.0],
        [hx1, hy1, 20.0],
        [-hx1, hy1, 20.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 3, 2, 1],
        &[4, 5, 6, 7],
        &[0, 1, 5, 4],
        &[1, 2, 6, 5],
        &[2, 3, 7, 6],
        &[3, 0, 4, 7],
    ];
    let solid = polyhedron_solid(&verts, faces);
    assert_eq!(unique_edges(&solid).len(), 12);
    let result = round_all_edges(&solid, 4.0);
    assert_valid_and_matches(
        "tapered-block-past-its-top",
        &result,
        3_344.060_329_342_43,
        1_201.210_612_340_199_8,
    );
}

#[test]
fn radius_exceeding_inradius_declines_cleanly() {
    let solid = BRepPrimAPIMakeBox::from_sizes(10.0, 10.0, 10.0)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let edges = unique_edges(&solid);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in &edges {
        api.add_with_radius(6.0, edge).unwrap();
    }
    let err = api.build(&ProgressRange::default()).unwrap_err();
    assert_eq!(err.exception_type(), "ChFi3d_ConvexRoundDecline");
    assert!(!api.is_done());
}
