//! Owned regression suite for #699 Slice 2 (normal-section variable-radius):
//! - `LawLinear` for 2-point and collinear multi-edge linear ramps (`add_with_radii`,
//!   `set_radius_on_vertex`), clamped `FilSpine` completion, per-edge `LawComposite` via
//!   `set_radius_law`, and `add_with_law`.
//! - Non-collinear 3+-point bumps keep `LawInterpol` bell interpolation.
//! - Per-face geometry, tolerance, and history verification alongside closed-form oracles.
use martensite_tkbo::brep_algo_api::BRepAlgoAPICut;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Shape, Vertex};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::standard::Handle;
use martensite_tkfillet::brep_fillet_api::{BRepFilletAPILocalOperation, BRepFilletAPIMakeFillet};
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeomalgo::law::{LawComposite, LawFunction, LawLinear};
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Circle3, Direction3, Point2, Point3, Vector3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeBox, BRepPrimAPIMakeCylinder, BRepPrimAPIMakeOneAxis, BRepPrimAPIMakePrism,
};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon,
    BRepBuilderAPIMakeShape, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use std::f64::consts::PI;

fn pt(x: f64, y: f64, z: f64) -> Point3 {
    Point3::new(x, y, z)
}

fn seg(a: Point3, b: Point3) -> Edge {
    BRepBuilderAPIMakeEdge::from_points(a, b)
        .unwrap()
        .edge()
        .unwrap()
}

fn unique_edges(shape: &Shape) -> Vec<Edge> {
    let mut ex = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    let mut out: Vec<Edge> = Vec::new();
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

fn edge_endpoints(edge: &Edge) -> (Point3, Point3) {
    let v1 = topexp::first_vertex(edge, false);
    let v2 = topexp::last_vertex(edge, false);
    (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap())
}

fn find_edge_between(shape: &Shape, a: Point3, b: Point3) -> Edge {
    unique_edges(shape)
        .into_iter()
        .find(|e| {
            let (p1, p2) = edge_endpoints(e);
            (p1.distance(&a) < 1e-4 && p2.distance(&b) < 1e-4)
                || (p1.distance(&b) < 1e-4 && p2.distance(&a) < 1e-4)
        })
        .expect("expected edge between endpoints")
}

fn add_oriented_radii(
    api: &mut BRepFilletAPIMakeFillet,
    edge: &Edge,
    p_start: Point3,
    r_start: f64,
    r_end: f64,
) {
    let (p1, _) = edge_endpoints(edge);
    if p1.distance(&p_start) < 1e-3 {
        api.add_with_radii(r_start, r_end, edge).unwrap();
    } else {
        api.add_with_radii(r_end, r_start, edge).unwrap();
    }
}

fn new_fillet(shape: &Shape) -> BRepFilletAPIMakeFillet {
    let mut api = BRepFilletAPIMakeFillet::new(shape, FilletShape::Rational).unwrap();
    api.set_params(1e-2, 1e-4, 1e-5, 1e-5, 1e-6, 1e-3);
    api
}

fn assert_faces_tolerances_and_history(
    api: &mut BRepFilletAPIMakeFillet,
    filleted_edge: &Edge,
    max_tol: f64,
) {
    let shape = api.shape().unwrap().clone();
    let mut ex_f = Explorer::new(&shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut face_count = 0;
    while ex_f.more() {
        let face = topods::face(ex_f.current()).unwrap();
        assert!(!BRepTool::surface(&face).unwrap().is_null());
        let tol = BRepTool::face_tolerance(&face).unwrap();
        assert!(
            tol.is_finite() && tol <= max_tol,
            "face tol {tol} > {max_tol}"
        );
        let mut fp = GProps::new();
        BRepGProp::surface_properties_eps(face.as_ref(), &mut fp, 1e-6, false).unwrap();
        assert!(fp.mass() > 0.0, "degenerate zero-area face");
        face_count += 1;
        ex_f.next().unwrap();
    }
    assert!(face_count > 0);
    for edge in unique_edges(&shape) {
        let tol = BRepTool::edge_tolerance(&edge).unwrap();
        assert!(
            tol.is_finite() && tol <= max_tol,
            "edge tol {tol} > {max_tol}"
        );
    }
    assert!(api.nb_surfaces() >= 1);
    assert!(!api.new_faces(1).unwrap().is_empty());
    assert!(!api.generated(filleted_edge.as_ref()).unwrap().is_empty());
}

fn build_and_check(
    api: &mut BRepFilletAPIMakeFillet,
    expected_vol: f64,
    expected_area: f64,
    rel_tol: f64,
) {
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    let shape = api.shape().unwrap();
    let check = BRepCheckAnalyzer::new(shape, true, false, false).unwrap();
    assert!(check.is_valid().unwrap(), "result failed BRepCheck");
    let mut vp = GProps::new();
    BRepGProp::volume_properties_eps(shape, &mut vp, 1e-8, false, false).unwrap();
    let vol = vp.mass();
    let mut ap = GProps::new();
    BRepGProp::surface_properties_eps(shape, &mut ap, 1e-8, false).unwrap();
    let area = ap.mass();
    let vol_rel = (vol - expected_vol).abs() / expected_vol;
    let area_rel = (area - expected_area).abs() / expected_area;
    assert!(
        vol_rel < rel_tol,
        "volume {vol} expected {expected_vol} (rel err {vol_rel:.3e} >= {rel_tol:.1e})"
    );
    assert!(
        area_rel < rel_tol,
        "area {area} expected {expected_area} (rel err {area_rel:.3e} >= {rel_tol:.1e})"
    );
}

fn cube10() -> Shape {
    BRepPrimAPIMakeBox::from_sizes(10., 10., 10.)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn polygon_prism(points: &[Point3], extrude: Vector3) -> Shape {
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for &p in points {
        poly.add_point(p).unwrap();
    }
    poly.close().unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    BRepPrimAPIMakePrism::new(&face.into_shape(), extrude, false, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn v_radius_law(r_end: f64, r_mid: f64, length: f64) -> Handle<dyn LawFunction> {
    let half = 0.5 * length;
    let (up, down) = (LawLinear::new(), LawLinear::new());
    up.set(0.0, r_end, half, r_mid);
    down.set(half, r_mid, length, r_end);
    let composite = LawComposite::new();
    composite.change_laws(|laws| {
        laws.append(Handle::new(up).into_upcast());
        laws.append(Handle::new(down).into_upcast());
    });
    Handle::new(composite).into_upcast()
}

fn make_pocket_block() -> Shape {
    let block = BRepPrimAPIMakeBox::at_point(pt(-40., -40., 0.), 80., 80., 16.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let (z, zdir) = (6.0, Direction3::new(0., 0., 1.).unwrap());
    let arc = |c: (f64, f64), xdir: (f64, f64)| {
        let ax = Axis2::with_x_direction(
            pt(c.0, c.1, z),
            zdir,
            Direction3::new(xdir.0, xdir.1, 0.).unwrap(),
        )
        .unwrap();
        BRepBuilderAPIMakeEdge::from_circ_params(Circle3::new(ax, 4.0).unwrap(), 0.0, PI / 2.0)
            .unwrap()
            .edge()
            .unwrap()
    };
    let mut wb = BRepBuilderAPIMakeWire::new();
    for e in [
        seg(pt(-21., -25., z), pt(21., -25., z)),
        arc((21., -21.), (0., -1.)),
        seg(pt(25., -21., z), pt(25., 21., z)),
        arc((21., 21.), (1., 0.)),
        seg(pt(21., 25., z), pt(-21., 25., z)),
        arc((-21., 21.), (0., 1.)),
        seg(pt(-25., 21., z), pt(-25., -21., z)),
        arc((-21., -21.), (-1., 0.)),
    ] {
        wb.add_edge(&e).unwrap();
    }
    let face = BRepBuilderAPIMakeFace::from_wire(&wb.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    let pocket =
        BRepPrimAPIMakePrism::new(&face.into_shape(), Vector3::new(0., 0., 12.), false, true)
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    BRepAlgoAPICut::from_shapes(&block, &pocket)
        .unwrap()
        .shape()
        .clone()
}

fn make_rounded_corner_prism() -> Shape {
    let ax = Axis2::with_x_direction(
        pt(10., 4., 0.),
        Direction3::new(0., 0., 1.).unwrap(),
        Direction3::new(0., -1., 0.).unwrap(),
    )
    .unwrap();
    let arc =
        BRepBuilderAPIMakeEdge::from_circ_params(Circle3::new(ax, 4.0).unwrap(), 0.0, PI / 2.0)
            .unwrap()
            .edge()
            .unwrap();
    let mut wb = BRepBuilderAPIMakeWire::new();
    for e in [
        seg(pt(0., 0., 0.), pt(10., 0., 0.)),
        arc,
        seg(pt(14., 4., 0.), pt(14., 14., 0.)),
        seg(pt(14., 14., 0.), pt(0., 14., 0.)),
        seg(pt(0., 14., 0.), pt(0., 0., 0.)),
    ] {
        wb.add_edge(&e).unwrap();
    }
    let face = BRepBuilderAPIMakeFace::from_wire(&wb.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    BRepPrimAPIMakePrism::new(&face.into_shape(), Vector3::new(0., 0., 10.), false, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn contour_vertices(api: &BRepFilletAPIMakeFillet, ic: i32) -> Vec<Vertex> {
    let mut verts: Vec<Vertex> = Vec::new();
    for j in 1..=api.nb_edges(ic).unwrap() {
        let e = api.edge(ic, j).unwrap();
        for v in [
            topexp::first_vertex(&e, false),
            topexp::last_vertex(&e, false),
        ] {
            if !verts.iter().any(|existing| existing.is_same(&v)) {
                verts.push(v);
            }
        }
    }
    verts
}

#[test]
fn brep_bench_variable_radius_edge() {
    let cube = cube10();
    let edge = find_edge_between(&cube, pt(10., 10., 0.), pt(10., 10., 10.));
    let mut api = new_fillet(&cube);
    add_oriented_radii(&mut api, &edge, pt(10., 10., 0.), 1.0, 2.0);
    build_and_check(&mut api, 994.9926238126071, 592.4995517137655, 1e-6);
    assert_faces_tolerances_and_history(&mut api, &edge, 1e-2);
}

#[test]
fn add_with_law_matches_variable_radius_edge_closed_form() {
    let cube = cube10();
    let edge = find_edge_between(&cube, pt(10., 10., 0.), pt(10., 10., 10.));
    let (p1, _) = edge_endpoints(&edge);
    let (r_start, r_end) = if p1.z() < 5.0 { (1.0, 2.0) } else { (2.0, 1.0) };
    let linear = LawLinear::new();
    linear.set(0.0, r_start, 10.0, r_end);
    let law: Handle<dyn LawFunction> = Handle::new(linear).into_upcast();
    let mut api = new_fillet(&cube);
    api.add_with_law(&law, &edge).unwrap();
    build_and_check(&mut api, 994.9926238126071, 592.4995517137655, 1e-6);
    assert_faces_tolerances_and_history(&mut api, &edge, 1e-2);
}

#[test]
fn brep_bench_variable_radius_concave_edge() {
    let l_pts = [
        pt(0., 0., 0.),
        pt(20., 0., 0.),
        pt(20., 0., 4.),
        pt(6., 0., 4.),
        pt(6., 0., 12.),
        pt(0., 0., 12.),
    ];
    let solid = polygon_prism(&l_pts, Vector3::new(0., 10., 0.));
    let edge = find_edge_between(&solid, pt(6., 0., 4.), pt(6., 10., 4.));
    let mut api = new_fillet(&solid);
    add_oriented_radii(&mut api, &edge, pt(6., 0., 4.), 1.0, 3.0);
    build_and_check(&mut api, 1289.299412919444, 889.6185084327392, 1e-6);
}

#[test]
fn brep_bench_variable_radius_obtuse_edge() {
    let hex: Vec<Point3> = (0..6)
        .map(|k| {
            let a = f64::from(k) * PI / 3.0;
            pt(
                6.0 * martensite_cmath::cos(a),
                6.0 * martensite_cmath::sin(a),
                0.0,
            )
        })
        .collect();
    let solid = polygon_prism(&hex, Vector3::new(0., 0., 10.));
    let edge = find_edge_between(&solid, pt(6., 0., 0.), pt(6., 0., 10.));
    let mut api = new_fillet(&solid);
    add_oriented_radii(&mut api, &edge, pt(6., 0., 0.), 1.0, 4.0);
    build_and_check(&mut api, 931.5448315358009, 543.4750692845354, 1e-6);
}

#[test]
fn brep_bench_variable_radius_semicircular_rim() {
    let ax = Axis2::with_x_direction(
        pt(0., 0., 0.),
        Direction3::new(0., 0., 1.).unwrap(),
        Direction3::new(0., -1., 0.).unwrap(),
    )
    .unwrap();
    let solid = BRepPrimAPIMakeCylinder::with_axes_angle(ax, 5.0, 6.0, PI)
        .unwrap()
        .solid()
        .unwrap()
        .into_shape();
    let rim = unique_edges(&solid)
        .into_iter()
        .find(|e| {
            let mid = edge_midpoint(e);
            (mid.z() - 6.0).abs() < 1e-3 && mid.x() > 4.0
        })
        .expect("semicircular top rim edge");
    let mut api = new_fillet(&solid);
    add_oriented_radii(&mut api, &rim, pt(0., -5., 6.), 1.0, 2.0);
    build_and_check(&mut api, 228.31860381364436, 221.09030860032684, 1e-6);
}

#[test]
fn brep_bench_variable_radius_to_a_point() {
    let cube = cube10();
    let edge = find_edge_between(&cube, pt(10., 10., 0.), pt(10., 10., 10.));
    let mut api = new_fillet(&cube);
    add_oriented_radii(&mut api, &edge, pt(10., 10., 0.), 2.0, 0.0);
    build_and_check(&mut api, 997.1386421786326, 594.8778376869467, 1e-6);
}

#[test]
fn brep_bench_pocket_floor_round_eased_through_tighter_corners() {
    let solid = make_pocket_block();
    let floor_edges: Vec<Edge> = unique_edges(&solid)
        .into_iter()
        .filter(|e| {
            let m = edge_midpoint(e);
            (m.z() - 6.0).abs() < 1e-3 && m.x().abs() <= 25.1 && m.y().abs() <= 25.1
        })
        .collect();
    assert_eq!(floor_edges.len(), 8);
    let mut api = new_fillet(&solid);
    api.add(&floor_edges[0]).unwrap();
    for edge in &floor_edges {
        let (ic, iinc) = api
            .builder_of_fillets()
            .builder_base()
            .contains_with_index(edge)
            .unwrap();
        assert!(ic > 0 && iinc > 0);
        let (p1, p2) = edge_endpoints(edge);
        if p1.distance(&p2) < 10.0 {
            api.set_radius_on_edge(4.0, ic, edge).unwrap();
        } else {
            let law = v_radius_law(4.0, 6.0, 42.0);
            api.set_radius_law(&law, ic, iinc).unwrap();
        }
    }
    build_and_check(&mut api, 78517.71123528268, 19441.07008577397, 1e-6);
}

#[test]
fn multi_edge_collinear_linear_ramp_emits_exact_law_linear() {
    let solid = make_rounded_corner_prism();
    let e1 = find_edge_between(&solid, pt(0., 0., 10.), pt(10., 0., 10.));
    let mut api = new_fillet(&solid);
    api.add(&e1).unwrap();
    assert_eq!(api.nb_edges(1).unwrap(), 3);
    let slope = 0.05;
    for v in contour_vertices(&api, 1) {
        let s = api.abscissa(1, &v).unwrap();
        api.set_radius_on_vertex(1.0 + slope * s, 1, &v).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    let shape = api.shape().unwrap().clone();
    let check = BRepCheckAnalyzer::new(&shape, true, false, false).unwrap();
    assert!(
        check.is_valid().unwrap(),
        "multi-edge ramp failed BRepCheck"
    );
    let law_handle = api.get_law(1, &e1).unwrap();
    let law = law_handle.get().expect("elementary law on edge 1");
    let total_len = api.length(1).unwrap();
    for frac in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let s = frac * total_len;
        let (r, dr) = law.d1(s).unwrap();
        assert!((r - (1.0 + slope * s)).abs() < 1e-10, "r({s}) = {r}");
        assert!(
            (dr - slope).abs() < 1e-10,
            "dr({s}) = {dr}, expected {slope}"
        );
    }
    let mut vp = GProps::new();
    BRepGProp::volume_properties_eps(&shape, &mut vp, 1e-8, false, false).unwrap();
    let expected_vol = 1909.709539206299;
    let rel_err = (vp.mass() - expected_vol).abs() / expected_vol;
    assert!(
        rel_err < 1e-5,
        "vol {} expected {expected_vol} (rel {rel_err:.3e})",
        vp.mass()
    );
    assert_faces_tolerances_and_history(&mut api, &e1, 1e-2);
}

#[test]
fn non_collinear_three_point_bump_keeps_bell_interpolation() {
    let cube = cube10();
    let edge = find_edge_between(&cube, pt(10., 10., 0.), pt(10., 10., 10.));
    let mut api = new_fillet(&cube);
    let pairs = [
        Point2::new(0.0, 1.0),
        Point2::new(0.5, 2.0),
        Point2::new(1.0, 1.0),
    ];
    api.add_with_pairs(&pairs, &edge).unwrap();
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    let law_handle = api.get_law(1, &edge).unwrap();
    let law = law_handle.get().expect("elementary law");
    let (r0, dr0) = law.d1(0.0).unwrap();
    let (r_mid, _) = law.d1(5.0).unwrap();
    assert!((r0 - 1.0).abs() < 1e-9);
    assert!((r_mid - 2.0).abs() < 1e-9);
    assert!(
        dr0.abs() < 1e-6,
        "expected zero end slope from LawInterpol, got {dr0}"
    );
}
