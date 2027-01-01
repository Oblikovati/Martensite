//! Call-counting regression test for `BRepCheckAnalyzer` on planar faces without stored pcurves (#725).
mod brep_check_support;

use brep_check_support::Planar;
use martensite_cmath::{cos, sin};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Compound, Shape};
use martensite_tkbrep::toptools::IndexedDataMapOfShapeListOfShape;
use martensite_tkernel::{message::ProgressRange, ncollection::Array1, standard::Handle};
use martensite_tkg2d::geom2d::{Geom2dBezierCurve, Geom2dCurve};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::gp::{Direction3, Plane3, Point2, Point3, Vector3};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeWire, BRepBuilderAPISewing,
};
use martensite_tktopalgo::brep_check::{BRepCheckAnalyzer, BRepCheckStatus};
use std::sync::Mutex;

static COUNTER_TEST_LOCK: Mutex<()> = Mutex::new(());

fn build_height_field(n: usize) -> Shape {
    let stride = n + 1;
    let mut points = Vec::with_capacity(stride * stride);
    for row in 0..=n {
        for col in 0..=n {
            let z = sin(row as f64 * 0.7) + cos(col as f64 * 0.5);
            points.push((row as f64, col as f64, z));
        }
    }
    let mut planar = Planar::new(&points);
    for row in 0..n {
        for col in 0..n {
            let (q0, q1) = (row * stride + col, (row + 1) * stride + col);
            let (q2, q3) = ((row + 1) * stride + col + 1, row * stride + col + 1);
            planar.face_without_pcurves(&[&[q0, q1, q2]], None);
            planar.face_without_pcurves(&[&[q0, q2, q3]], None);
        }
    }
    planar.finish();
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    for face in &planar.faces {
        builder.add(&mut compound, face).unwrap();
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

fn circle_wire_at_z(cx: f64, cy: f64, z: f64, radius: f64) -> martensite_tkbrep::topods::Wire {
    use martensite_tkmath::gp::{Axis2, Circle3, Direction3};
    let axis = Axis2::with_x_direction(
        Point3::new(cx, cy, z),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
        Direction3::new(1.0, 0.0, 0.0).unwrap(),
    )
    .unwrap();
    let circ = Circle3::new(axis, radius).unwrap();
    let edge = BRepBuilderAPIMakeEdge::from_circ(circ)
        .unwrap()
        .edge()
        .unwrap();
    BRepBuilderAPIMakeWire::from_edge(&edge)
        .unwrap()
        .wire()
        .unwrap()
}

#[test]
fn multi_hole_circular_planar_face_checks_exact_and_props_match_closed_form_730() {
    let _guard = COUNTER_TEST_LOCK.lock().unwrap();
    use martensite_tkgeombase::gprop::GProps;
    use martensite_tkmath::{
        gp::{Transform3, Vector3},
        toploc::Location,
    };
    use martensite_tktopalgo::brep_gprop::BRepGProp;
    use std::f64::consts::PI;

    let builder = BRepBuilder::default();
    let outer = rect_wire_at_z(0.0, 0.0, 20.0, 20.0, 0.0);
    let mut face = topods::face(
        &BRepBuilderAPIMakeFace::from_wire(&outer, true)
            .unwrap()
            .shape()
            .unwrap()
            .clone(),
    )
    .unwrap();

    let radius = 0.4;
    for row in 0..5 {
        for col in 0..5 {
            let hole =
                circle_wire_at_z(2.0 + 3.5 * col as f64, 2.0 + 3.5 * row as f64, 0.0, radius);
            builder.add(&mut face, &hole.reversed()).unwrap();
        }
    }

    let mut shift = Transform3::default();
    shift.set_translation(Vector3::new(4.0, -3.0, 2.5));
    let located = face.clone().moved(&Location::new(shift), true).unwrap();

    for parallel in [false, true] {
        let before = BRepTool::curve_on_plane_call_count();
        let analyzer = BRepCheckAnalyzer::new(&located, true, parallel, true).unwrap();
        let after = BRepTool::curve_on_plane_call_count();
        assert_all_statuses_no_error(&analyzer, &located);
        assert_eq!(after - before, 4 + 25);
    }

    let expected_area = 400.0 - 25.0 * PI * radius * radius;
    for candidate in [located.clone(), located.reversed()] {
        let mut adaptive = GProps::new();
        BRepGProp::surface_properties(&candidate, &mut adaptive, false, false).unwrap();
        let mut fixed = GProps::new();
        BRepGProp::surface_properties_eps(&candidate, &mut fixed, 1.0, false).unwrap();
        assert!((adaptive.mass() - expected_area).abs() <= 1e-12 * expected_area);
        assert!((fixed.mass() - expected_area).abs() <= 1e-12 * expected_area);
        assert!(adaptive.centre_of_mass().distance(&fixed.centre_of_mass()) <= 1e-12);
    }

    // Nested hole inside hole (2.0, 2.0) must fail exact imbrication classification.
    let mut nested = face.clone();
    builder
        .add(
            &mut nested,
            &circle_wire_at_z(2.0, 2.0, 0.0, 0.15).reversed(),
        )
        .unwrap();
    let nested_shape = nested.into_shape();
    assert!(
        !BRepCheckAnalyzer::new(&nested_shape, true, false, true)
            .unwrap()
            .is_valid()
            .unwrap()
    );

    // Unreversed CCW hole must fail orientation check.
    let mut bad_orient = topods::face(
        &BRepBuilderAPIMakeFace::from_wire(&outer, true)
            .unwrap()
            .shape()
            .unwrap()
            .clone(),
    )
    .unwrap();
    builder
        .add(&mut bad_orient, &circle_wire_at_z(5.0, 5.0, 0.0, radius))
        .unwrap();
    let bad_orient_shape = bad_orient.into_shape();
    assert!(!shape_is_valid(&bad_orient_shape, true));

    // Hole crossing the outer y = 0 edge must fail wire intersection check.
    let mut crossing = face;
    builder
        .add(
            &mut crossing,
            &circle_wire_at_z(10.0, 0.1, 0.0, radius).reversed(),
        )
        .unwrap();
    assert!(!shape_is_valid(&crossing.into_shape(), true));
}

fn shape_is_valid(shape: &Shape, exact: bool) -> bool {
    BRepCheckAnalyzer::new(shape, true, false, exact)
        .unwrap()
        .is_valid()
        .unwrap()
}

fn disconnected_flat_triangle(plane: Plane3, [a, b, c]: [Point3; 3]) -> Shape {
    let mut wire = BRepBuilderAPIMakeWire::new();
    for (p0, p1) in [(a, b), (b, c), (c, a)] {
        let edge = BRepBuilderAPIMakeEdge::from_points(p0, p1)
            .unwrap()
            .edge()
            .unwrap();
        wire.add_edge(&edge).unwrap();
    }
    let w = wire.wire().unwrap();
    BRepBuilderAPIMakeFace::from_plane_wire(plane, &w, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn sew_disconnected_flat_grid(n: usize) -> BRepBuilderAPISewing {
    let z = Direction3::new(0.0, 0.0, 1.0).unwrap();
    let plane = Plane3::new(Point3::new(0.0, 0.0, 0.0), z).unwrap();
    let mut sewing = BRepBuilderAPISewing::new(1e-5, true, true, true, false);
    for row in 0..n {
        for col in 0..n {
            let [x0, y0, x1, y1] = [col as f64, row as f64, (col + 1) as f64, (row + 1) as f64];
            let p = [
                Point3::new(x0, y0, 0.0),
                Point3::new(x1, y0, 0.0),
                Point3::new(x1, y1, 0.0),
                Point3::new(x0, y1, 0.0),
            ];
            for tri in [[p[0], p[1], p[2]], [p[0], p[2], p[3]]] {
                sewing.add(&disconnected_flat_triangle(plane, tri)).unwrap();
            }
        }
    }
    sewing.perform(&ProgressRange::default()).unwrap();
    sewing
}

#[test]
fn sewing_flat_triangle_grid_validates_exact_and_encodes_cn_regularity_733() {
    let sewing = sew_disconnected_flat_grid(10);
    assert_eq!(
        (sewing.nb_free_edges(), sewing.nb_contigous_edges()),
        (40, 280)
    );
    let sewed = sewing.sewed_shape().clone();
    assert_eq!(sewed.shape_type().unwrap(), ShapeEnum::Shell);
    for exact in [false, true] {
        let analyzer = BRepCheckAnalyzer::new(&sewed, true, false, exact).unwrap();
        assert_all_statuses_no_error(&analyzer, &sewed);
    }
    assert_sewn_edges_same_param_and_cn(&sewed, 280);
}

fn assert_sewn_edges_same_param_and_cn(sewed: &Shape, expected_interior: usize) {
    let mut map_ef = IndexedDataMapOfShapeListOfShape::default();
    topexp::map_shapes_and_ancestors(sewed, ShapeEnum::Edge, ShapeEnum::Face, &mut map_ef).unwrap();
    let mut interior = 0usize;
    for idx in 1..=map_ef.extent() {
        let edge = topods::edge(map_ef.find_key(idx).unwrap()).unwrap();
        assert!(BRepTool::same_parameter(&edge).unwrap() && BRepTool::same_range(&edge).unwrap());
        let faces = map_ef.find_from_index(idx).unwrap();
        if faces.extent() == 2 {
            let f1 = topods::face(faces.first().unwrap()).unwrap();
            let f2 = topods::face(faces.last().unwrap()).unwrap();
            assert_eq!(
                BRepTool::continuity_on_faces(&edge, &f1, &f2).unwrap(),
                Continuity::CN
            );
            interior += 1;
        }
    }
    assert_eq!(interior, expected_interior);
}

fn build_flat_planar_shell(n: usize) -> Shape {
    let s = n + 1;
    let pts: Vec<_> = (0..=n)
        .flat_map(|r| (0..=n).map(move |c| (r as f64, c as f64, 0.0)))
        .collect();
    let mut planar = Planar::new(&pts);
    let up = Some(Vector3::new(0.0, 0.0, 1.0));
    for r in 0..n {
        for c in 0..n {
            let [q0, q1, q2, q3] = [
                r * s + c,
                (r + 1) * s + c,
                (r + 1) * s + c + 1,
                r * s + c + 1,
            ];
            planar.face(&[&[q0, q1, q2]], up, &[], 0.0);
            planar.face(&[&[q0, q2, q3]], up, &[], 0.0);
        }
    }
    planar.finish();
    planar.shell(&planar.faces).into_shape()
}

#[test]
fn flat_800_triangle_shell_is_valid_733() {
    assert!(shape_is_valid(&build_flat_planar_shell(20), false));
}

#[test]
fn single_wire_planar_triangle_with_reversed_wire_is_invalid_733() {
    let mut planar = Planar::new(&[(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0)]);
    planar.face(&[&[0, 1, 2]], None, &[], 0.0);
    planar.finish();
    let mut bad_face = martensite_tkbrep::topods::Face::default();
    let b = BRepBuilder::default();
    b.make_face_on_surface(&mut bad_face, &planar.surfaces[0], brep_check_support::TOL)
        .unwrap();
    b.add(&mut bad_face, &planar.wires[0][0].reversed())
        .unwrap();
    let bad_shape = bad_face.into_shape();
    let bad = BRepCheckAnalyzer::new(&bad_shape, true, false, false).unwrap();
    assert!(!bad.is_valid().unwrap());
    let res = bad.result(&bad_shape).unwrap();
    let statuses = res.get().unwrap().status().unwrap();
    assert!(
        statuses
            .iter()
            .any(|&s| s == BRepCheckStatus::BadOrientationOfSubshape)
    );
}

fn hinged_two_triangle_planar() -> Planar {
    let pts = [
        (0.0, 0.0, 0.0),
        (1.0, 0.0, 0.0),
        (1.0, 1.0, 0.0),
        (0.0, -1.0, 0.0),
    ];
    let mut planar = Planar::new(&pts);
    planar.face(&[&[0, 1, 2]], Some(Vector3::new(0.0, 0.0, 1.0)), &[], 0.0);
    planar.face(&[&[0, 1, 3]], Some(Vector3::new(0.0, 0.0, -1.0)), &[], 0.0);
    planar.finish();
    planar
}

#[test]
fn visited_memoization_catches_shared_vertex_defect_on_second_face_733() {
    let base = hinged_two_triangle_planar();
    assert!(shape_is_valid(&base.shell(&base.faces).into_shape(), false));
    let vtx = hinged_two_triangle_planar();
    BRepBuilder::default()
        .update_vertex_on_face(&vtx.vertices[0], 5.0, 5.0, &vtx.faces[1], 1e-7)
        .unwrap();
    let shell = vtx.shell(&vtx.faces).into_shape();
    let analyzer = BRepCheckAnalyzer::new(&shell, true, false, false).unwrap();
    assert!(
        analyzer
            .is_valid_shape(&vtx.faces[0].clone().into_shape())
            .unwrap()
    );
    assert!(!analyzer.is_valid().unwrap());
}

#[test]
fn visited_memoization_catches_shared_edge_defect_on_second_face_733() {
    let edge_case = hinged_two_triangle_planar();
    let poles = [
        Point2::new(0.0, 0.0),
        Point2::new(0.5, 0.05),
        Point2::new(1.0, 0.0),
    ];
    let bezier = Geom2dBezierCurve::new(&Array1::from_shared(&poles, 1)).unwrap();
    let bow: Handle<dyn Geom2dCurve> = Handle::new(bezier).into_upcast();
    BRepBuilder::default()
        .update_edge_pcurve_on_face(&edge_case.edges[&(0, 1)], &bow, &edge_case.faces[1], 1e-7)
        .unwrap();
    let shell = edge_case.shell(&edge_case.faces).into_shape();
    let analyzer = BRepCheckAnalyzer::new(&shell, true, false, true).unwrap();
    assert!(
        analyzer
            .is_valid_shape(&edge_case.faces[0].clone().into_shape())
            .unwrap()
    );
    assert!(!analyzer.is_valid().unwrap());
}
