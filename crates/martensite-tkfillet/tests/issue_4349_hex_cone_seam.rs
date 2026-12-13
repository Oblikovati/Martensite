//! Regression tests for Oblikovati #4349: filleting the six axial edges of a chamfered
//! hex head where the conical chamfer seam passes through an axial hex corner.
use martensite_tkbo::brep_algo_api::BRepAlgoAPICommon;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Direction3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakeCone, BRepPrimAPIMakePrism};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon, BRepBuilderAPIMakeShape,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

fn volume_of(s: &Shape) -> f64 {
    let mut p = GProps::new();
    BRepGProp::volume_properties(s, &mut p, false, false, false).unwrap();
    p.mass()
}

fn face_count(s: &Shape) -> usize {
    let mut count = 0usize;
    let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        count += 1;
        ex.next().unwrap();
    }
    count
}

fn max_tolerances(s: &Shape) -> (f64, f64, f64) {
    let mut max_v = 0.0_f64;
    let mut ex = Explorer::new(s, ShapeEnum::Vertex, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let v = topods::vertex(ex.current()).unwrap();
        max_v = max_v.max(BRepTool::vertex_tolerance(&v).unwrap());
        ex.next().unwrap();
    }
    let mut max_e = 0.0_f64;
    let mut ex = Explorer::new(s, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        max_e = max_e.max(BRepTool::edge_tolerance(&e).unwrap());
        ex.next().unwrap();
    }
    let mut max_f = 0.0_f64;
    let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let f = topods::face(ex.current()).unwrap();
        max_f = max_f.max(BRepTool::face_tolerance(&f).unwrap());
        ex.next().unwrap();
    }
    (max_v, max_e, max_f)
}

fn build_chamfered_hex_head(seam_dir: [f64; 2]) -> Shape {
    let pts = [
        [0.57735026919, 0.0],
        [0.28867513459, 0.5],
        [-0.28867513459, 0.5],
        [-0.57735026919, 0.0],
        [-0.28867513459, -0.5],
        [0.28867513459, -0.5],
    ];
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for [x, y] in pts {
        poly.add_point(Point3::new(x, y, 0.0)).unwrap();
    }
    poly.close().unwrap();
    let hex_face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let hex = BRepPrimAPIMakePrism::new(&hex_face, Vector3::new(0.0, 0.0, 0.4), true, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    let h = 5.2;
    let r_top = 0.48;
    // tan(60 deg) = sqrt(3).
    let r_bot = r_top + h * 3.0_f64.sqrt();
    let ax2 = Axis2::with_x_direction(
        Point3::new(0.0, 0.0, 0.4 - h),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
        Direction3::new(seam_dir[0], seam_dir[1], 0.0).unwrap(),
    )
    .unwrap();
    let cone = BRepPrimAPIMakeCone::with_axes(ax2, r_bot, r_top, h)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    BRepAlgoAPICommon::from_shapes(&hex, &cone)
        .unwrap()
        .shape()
        .to_shape()
}

fn collect_axial_hex_edges(head: &Shape) -> Vec<Edge> {
    let mut edges = Vec::new();
    let mut seen = Vec::new();
    let mut ex = Explorer::new(head, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        let mut ve = Explorer::new(ex.current(), ShapeEnum::Vertex, ShapeEnum::Shape).unwrap();
        let mut vpts = Vec::new();
        while ve.more() {
            let p = BRepTool::pnt(&topods::vertex(ve.current()).unwrap()).unwrap();
            vpts.push([p.x(), p.y(), p.z()]);
            ve.next().unwrap();
        }
        if vpts.len() == 2 {
            let dx = (vpts[0][0] - vpts[1][0]).abs();
            let dy = (vpts[0][1] - vpts[1][1]).abs();
            let dz = (vpts[0][2] - vpts[1][2]).abs();
            let key = (
                (vpts[0][0] * 1e4).round() as i64,
                (vpts[0][1] * 1e4).round() as i64,
            );
            if dx < 1e-4 && dy < 1e-4 && dz > 0.2 && !seen.contains(&key) {
                seen.push(key);
                edges.push(e);
            }
        }
        ex.next().unwrap();
    }
    edges
}

fn assert_chamfered_hex_fillet(seam_dir: [f64; 2], radius_cm: f64) -> f64 {
    let head = build_chamfered_hex_head(seam_dir);
    let vol0 = volume_of(&head);
    assert!((vol0 - 0.34404).abs() < 1e-4, "vol0={vol0}");

    let axial = collect_axial_hex_edges(&head);
    assert_eq!(axial.len(), 6, "expected 6 axial hex edges");
    let mut maker = BRepFilletAPIMakeFillet::new(&head, FilletShape::Rational).unwrap();
    for edge in &axial {
        maker.add_with_radius(radius_cm, edge).unwrap();
    }
    maker.build(&ProgressRange::default()).unwrap();
    let out = maker.shape().unwrap().clone();
    let (mv, me, mf) = max_tolerances(&out);
    let vol1 = volume_of(&out);
    let faces = face_count(&out);
    let valid = BRepCheckAnalyzer::new(&out, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap();
    assert!(valid, "filleted hex head must be BRepCheck-valid");
    assert_eq!(
        faces, 15,
        "expected 15 faces (top + bottom + cone + 6 sides + 6 fillets)"
    );
    assert!(
        mv < 1.5e-4 && me < 1.5e-4 && mf < 1.5e-4,
        "result tolerance exceeded 0.0015 mm: max_v={:.4}mm max_e={:.4}mm max_f={:.4}mm",
        mv * 10.0,
        me * 10.0,
        mf * 10.0
    );
    assert!(
        vol1 < vol0 && vol1 > vol0 - 0.001,
        "unexpected volume {vol1}"
    );
    vol1
}

#[test]
fn hex_head_with_conical_chamfer_axial_edges_fillet_r03_and_r05_mm() {
    let seam_on_corner = [1.0, 0.0];
    let seam_on_flat = [0.5 * 3.0_f64.sqrt(), 0.5];
    // Seam directly through the (5.7735, 0, 3.4379) mm corner (Oblikovati #4349).
    let v_seam_03 = assert_chamfered_hex_fillet(seam_on_corner, 0.03);
    // Seam away from all six corners must match volume within 1e-6 cm3.
    let v_mid_03 = assert_chamfered_hex_fillet(seam_on_flat, 0.03);
    assert!(
        (v_seam_03 - v_mid_03).abs() < 1e-6,
        "seam-on-corner volume {v_seam_03} diverged from seam-on-flat volume {v_mid_03}"
    );
    // Larger hex head radius (0.5 mm, matching dado M7-12 Raccordo1).
    let v_seam_05 = assert_chamfered_hex_fillet(seam_on_corner, 0.05);
    let v_mid_05 = assert_chamfered_hex_fillet(seam_on_flat, 0.05);
    assert!(
        (v_seam_05 - v_mid_05).abs() < 1e-6,
        "R0.5 seam-on-corner volume {v_seam_05} diverged from seam-on-flat volume {v_mid_05}"
    );
}
