//! Call-counting regression test for `BRepCheckAnalyzer` on planar faces without stored pcurves (#725).
use martensite_cmath::{cos, sin};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Compound, Edge, Shape, Vertex};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeVertex, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_check::{BRepCheckAnalyzer, BRepCheckStatus};
use std::collections::HashMap;
use std::sync::Mutex;

static COUNTER_TEST_LOCK: Mutex<()> = Mutex::new(());

fn build_height_field(n: usize) -> Shape {
    let stride = n + 1;
    let mut vertices: Vec<Vertex> = Vec::with_capacity(stride * stride);
    for i in 0..=n {
        for j in 0..=n {
            let z = sin(i as f64 * 0.7) + cos(j as f64 * 0.5);
            let v = BRepBuilderAPIMakeVertex::new(Point3::new(i as f64, j as f64, z))
                .unwrap()
                .vertex()
                .unwrap();
            vertices.push(v);
        }
    }
    let mut edges: HashMap<(usize, usize), Edge> = HashMap::new();
    let mut oriented_edge = |a: usize, b: usize| -> Shape {
        let key = if a < b { (a, b) } else { (b, a) };
        let edge = edges
            .entry(key)
            .or_insert_with(|| {
                BRepBuilderAPIMakeEdge::from_vertices(&vertices[key.0], &vertices[key.1])
                    .unwrap()
                    .edge()
                    .unwrap()
            })
            .clone();
        if a < b {
            edge.oriented(Orientation::Forward)
        } else {
            edge.oriented(Orientation::Reversed)
        }
    };
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    for i in 0..n {
        for j in 0..n {
            let (p00, p10) = (i * stride + j, (i + 1) * stride + j);
            let (p11, p01) = ((i + 1) * stride + (j + 1), i * stride + (j + 1));
            for [a, b, c] in [[p00, p10, p11], [p00, p11, p01]] {
                let mut wire = BRepBuilderAPIMakeWire::new();
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    wire.add_edge(&topods::edge(&oriented_edge(u, v)).unwrap())
                        .unwrap();
                }
                let face = BRepBuilderAPIMakeFace::from_wire(&wire.wire().unwrap(), true)
                    .unwrap()
                    .shape()
                    .unwrap()
                    .clone();
                builder.add(&mut compound, &face).unwrap();
            }
        }
    }
    compound.into_shape()
}

fn assert_all_statuses_no_error(analyzer: &BRepCheckAnalyzer, shape: &Shape) {
    assert!(analyzer.is_valid().unwrap());
    for kind in [
        ShapeEnum::Face,
        ShapeEnum::Wire,
        ShapeEnum::Edge,
        ShapeEnum::Vertex,
    ] {
        for sub in Explorer::new(shape, kind, ShapeEnum::Shape).unwrap() {
            let result = analyzer.result(&sub).unwrap();
            let checker = result.get().expect("sub-shape checker present");
            assert_eq!(
                checker.status().unwrap().first(),
                Some(&BRepCheckStatus::NoError)
            );
        }
    }
}

#[test]
fn brep_check_analyzer_projects_planar_pcurves_once_per_edge_use() {
    let _guard = COUNTER_TEST_LOCK.lock().unwrap();
    let n = 10_usize;
    let expected_edge_uses = 6 * n * n;
    let shape = build_height_field(n);

    for parallel in [false, true] {
        for exact in [false, true] {
            let before = BRepTool::curve_on_plane_call_count();
            let analyzer = BRepCheckAnalyzer::new(&shape, true, parallel, exact).unwrap();
            let after = BRepTool::curve_on_plane_call_count();
            assert_all_statuses_no_error(&analyzer, &shape);
            assert_eq!(
                after - before,
                expected_edge_uses,
                "parallel={parallel}, exact={exact}: expected 1 curve_on_plane call per edge use ({expected_edge_uses}), got {}",
                after - before
            );
        }
    }
}

#[test]
fn brep_check_analyzer_detects_self_intersecting_unstored_planar_wire() {
    let _guard = COUNTER_TEST_LOCK.lock().unwrap();
    let pts = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 2.0, 0.0),
        Point3::new(0.0, 2.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
    ];
    let mut wire = BRepBuilderAPIMakeWire::new();
    for i in 0..4 {
        let edge = BRepBuilderAPIMakeEdge::from_points(pts[i], pts[(i + 1) % 4])
            .unwrap()
            .edge()
            .unwrap();
        wire.add_edge(&edge).unwrap();
    }
    let face = BRepBuilderAPIMakeFace::from_wire(&wire.wire().unwrap(), true)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let analyzer = BRepCheckAnalyzer::new(&face, true, false, false).unwrap();
    assert!(!analyzer.is_valid().unwrap());
}

fn rect_wire_at_z(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> martensite_tkbrep::topods::Wire {
    let pts = [
        Point3::new(x0, y0, z),
        Point3::new(x1, y0, z),
        Point3::new(x1, y1, z),
        Point3::new(x0, y1, z),
    ];
    let mut wire = BRepBuilderAPIMakeWire::new();
    for i in 0..4 {
        let edge = BRepBuilderAPIMakeEdge::from_points(pts[i], pts[(i + 1) % 4])
            .unwrap()
            .edge()
            .unwrap();
        wire.add_edge(&edge).unwrap();
    }
    wire.wire().unwrap()
}

#[test]
fn brep_check_analyzer_located_multi_wire_planar_face_projects_once_and_flags_bad_hole() {
    let _guard = COUNTER_TEST_LOCK.lock().unwrap();
    use martensite_tkmath::{
        gp::{Transform3, Vector3},
        toploc::Location,
    };

    let builder = BRepBuilder::default();
    let outer = rect_wire_at_z(0.0, 0.0, 10.0, 10.0, 0.0);
    let inner = rect_wire_at_z(2.0, 2.0, 8.0, 8.0, 0.0);

    let mut valid_face = topods::face(
        &BRepBuilderAPIMakeFace::from_wire(&outer, true)
            .unwrap()
            .shape()
            .unwrap()
            .clone(),
    )
    .unwrap();
    builder.add(&mut valid_face, &inner.reversed()).unwrap();

    let mut trsf = Transform3::default();
    trsf.set_translation(Vector3::new(15.0, -7.0, 3.0));
    let located = valid_face.moved(&Location::new(trsf), true).unwrap();

    let before = BRepTool::curve_on_plane_call_count();
    let valid_analyzer = BRepCheckAnalyzer::new(&located, true, false, false).unwrap();
    let after = BRepTool::curve_on_plane_call_count();
    assert_all_statuses_no_error(&valid_analyzer, &located);
    assert_eq!(after - before, 8);

    let mut bad_face = topods::face(
        &BRepBuilderAPIMakeFace::from_wire(&outer, true)
            .unwrap()
            .shape()
            .unwrap()
            .clone(),
    )
    .unwrap();
    builder.add(&mut bad_face, &inner).unwrap();
    let bad_shape = bad_face.into_shape();
    let bad_analyzer = BRepCheckAnalyzer::new(&bad_shape, true, false, false).unwrap();
    assert!(!bad_analyzer.is_valid().unwrap());
}
