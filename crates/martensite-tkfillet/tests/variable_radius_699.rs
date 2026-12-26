//! Owned regression suite for #699 Slice 2:
//! - Normal-section variable-radius accuracy (`LawLinear`, clamped `FilSpine` completion,
//!   per-edge `LawComposite` via `set_radius_law`, `add_with_law`).
//! - True 3D rolling-ball normals for `ConstRad` (`tee-of-two-cylinders`,
//!   `bezier-dome-one-edge`) and 3D canal-surface mode for `EvolRad`
//!   (`spherical-octant-variable-round`).
//!
//! Every expected volume and area comes from the closed-form / consensus brep-bench specs.
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::Array2;
use martensite_tkernel::standard::Handle;
use martensite_tkfillet::FilletSectionMode;
use martensite_tkfillet::brep_fillet_api::{BRepFilletAPILocalOperation, BRepFilletAPIMakeFillet};
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::geom::{GeomBezierSurface, GeomCurve, GeomSurface};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeomalgo::law::{LawComposite, LawFunction, LawLinear};
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Circle3, Direction3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeBox, BRepPrimAPIMakeCylinder, BRepPrimAPIMakeOneAxis, BRepPrimAPIMakePrism,
    BRepPrimAPIMakeSphere,
};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon,
    BRepBuilderAPIMakeShape, BRepBuilderAPIMakeSolid, BRepBuilderAPIMakeWire, BRepBuilderAPISewing,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use martensite_tktopalgo::brep_lib::orient_closed_solid;
use std::f64::consts::PI;

fn assert_send_sync<T: Send + Sync>() {}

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

fn pt(x: f64, y: f64, z: f64) -> Point3 {
    Point3::new(x, y, z)
}

fn seg(a: Point3, b: Point3) -> Edge {
    BRepBuilderAPIMakeEdge::from_points(a, b)
        .unwrap()
        .edge()
        .unwrap()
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

fn make_side_face(pts: [Point3; 4], top_curve: &Handle<dyn GeomCurve>) -> Face {
    let [fa, fb, ta, tb] = pts;
    let mut wb = BRepBuilderAPIMakeWire::new();
    let top_e = BRepBuilderAPIMakeEdge::from_curve(top_curve)
        .unwrap()
        .edge()
        .unwrap();
    for e in [seg(fa, fb), seg(fb, tb), top_e, seg(ta, fa)] {
        wb.add_edge(&e).unwrap();
    }
    BRepBuilderAPIMakeFace::from_wire(&wb.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
}

fn make_bezier_dome_block() -> Shape {
    const Z: [[f64; 4]; 4] = [
        [4., 6., 7., 5.],
        [6., 14., 12., 7.],
        [5., 13., 16., 8.],
        [3., 6., 8., 6.],
    ];
    let mut poles: Array2<'static, Point3> = Array2::with_bounds(1, 4, 1, 4).unwrap();
    for (i, row) in Z.iter().enumerate() {
        for (j, &z) in row.iter().enumerate() {
            let p = pt(20.0 * (i as f64) / 3.0, 20.0 * (j as f64) / 3.0, z);
            poles.set_value(i as i32 + 1, j as i32 + 1, p).unwrap();
        }
    }
    let top_surf: Handle<dyn GeomSurface> =
        Handle::new(GeomBezierSurface::new(&poles).unwrap()).into_upcast();
    let top_ref = top_surf.get().unwrap();
    let top_face = BRepBuilderAPIMakeFace::from_surface(&top_surf, 1e-6)
        .unwrap()
        .face()
        .unwrap();
    let (p00, p10, p11, p01) = (
        pt(0., 0., 0.),
        pt(20., 0., 0.),
        pt(20., 20., 0.),
        pt(0., 20., 0.),
    );
    let (q00, q10, q11, q01) = (
        pt(0., 0., 4.),
        pt(20., 0., 3.),
        pt(20., 20., 6.),
        pt(0., 20., 5.),
    );
    let f_y0 = make_side_face([p00, p10, q00, q10], &top_ref.v_iso(0.0).unwrap());
    let f_x20 = make_side_face([p10, p11, q10, q11], &top_ref.u_iso(1.0).unwrap());
    let f_y20 = make_side_face([p11, p01, q11, q01], &top_ref.v_iso(1.0).unwrap());
    let f_x0 = make_side_face([p01, p00, q01, q00], &top_ref.u_iso(0.0).unwrap());
    let mut floor_poly = BRepBuilderAPIMakePolygon::new();
    for p in [p00, p01, p11, p10] {
        floor_poly.add_point(p).unwrap();
    }
    floor_poly.close().unwrap();
    let f_floor = BRepBuilderAPIMakeFace::from_wire(&floor_poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    let mut sew = BRepBuilderAPISewing::new(1e-6, true, true, true, false);
    for f in [top_face, f_y0, f_x20, f_y20, f_x0, f_floor] {
        sew.add(&f.into_shape()).unwrap();
    }
    sew.perform(&ProgressRange::default()).unwrap();
    let shell = topods::shell(sew.sewed_shape()).unwrap();
    let mut solid = BRepBuilderAPIMakeSolid::from_shell(&shell)
        .unwrap()
        .solid()
        .unwrap();
    orient_closed_solid(&mut solid).unwrap();
    solid.into_shape()
}

#[test]
fn fillet_section_mode_is_send_and_sync() {
    assert_send_sync::<FilletSectionMode>();
    assert_eq!(
        FilletSectionMode::default(),
        FilletSectionMode::NormalSection
    );
}

#[test]
fn brep_bench_variable_radius_edge() {
    let cube = cube10();
    let edge = find_edge_between(&cube, Point3::new(10., 10., 0.), Point3::new(10., 10., 10.));
    let mut api = new_fillet(&cube);
    add_oriented_radii(&mut api, &edge, Point3::new(10., 10., 0.), 1.0, 2.0);
    build_and_check(&mut api, 994.9926238126071, 592.4995517137655, 1e-6);
}

#[test]
fn add_with_law_matches_variable_radius_edge_closed_form() {
    let cube = cube10();
    let edge = find_edge_between(&cube, Point3::new(10., 10., 0.), Point3::new(10., 10., 10.));
    let (p1, _) = edge_endpoints(&edge);
    let (r_start, r_end) = if p1.z() < 5.0 { (1.0, 2.0) } else { (2.0, 1.0) };
    let linear = LawLinear::new();
    linear.set(0.0, r_start, 10.0, r_end);
    let law: Handle<dyn LawFunction> = Handle::new(linear).into_upcast();
    let mut api = new_fillet(&cube);
    api.add_with_law(&law, &edge).unwrap();
    build_and_check(&mut api, 994.9926238126071, 592.4995517137655, 1e-6);
}

#[test]
fn brep_bench_variable_radius_concave_edge() {
    let l_pts = [
        Point3::new(0., 0., 0.),
        Point3::new(20., 0., 0.),
        Point3::new(20., 0., 4.),
        Point3::new(6., 0., 4.),
        Point3::new(6., 0., 12.),
        Point3::new(0., 0., 12.),
    ];
    let solid = polygon_prism(&l_pts, Vector3::new(0., 10., 0.));
    let edge = find_edge_between(&solid, Point3::new(6., 0., 4.), Point3::new(6., 10., 4.));
    let mut api = new_fillet(&solid);
    add_oriented_radii(&mut api, &edge, Point3::new(6., 0., 4.), 1.0, 3.0);
    build_and_check(&mut api, 1289.299412919444, 889.6185084327392, 1e-6);
}

#[test]
fn brep_bench_variable_radius_obtuse_edge() {
    let hex: Vec<Point3> = (0..6)
        .map(|k| {
            let a = f64::from(k) * PI / 3.0;
            Point3::new(
                6.0 * martensite_cmath::cos(a),
                6.0 * martensite_cmath::sin(a),
                0.0,
            )
        })
        .collect();
    let solid = polygon_prism(&hex, Vector3::new(0., 0., 10.));
    let edge = find_edge_between(&solid, Point3::new(6., 0., 0.), Point3::new(6., 0., 10.));
    let mut api = new_fillet(&solid);
    add_oriented_radii(&mut api, &edge, Point3::new(6., 0., 0.), 1.0, 4.0);
    build_and_check(&mut api, 931.5448315358009, 543.4750692845354, 1e-6);
}

#[test]
fn brep_bench_variable_radius_semicircular_rim() {
    let ax = Axis2::with_x_direction(
        Point3::new(0., 0., 0.),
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
    add_oriented_radii(&mut api, &rim, Point3::new(0., -5., 6.), 1.0, 2.0);
    build_and_check(&mut api, 228.31860381364436, 221.09030860032684, 1e-6);
}

#[test]
fn brep_bench_variable_radius_to_a_point() {
    let cube = cube10();
    let edge = find_edge_between(&cube, Point3::new(10., 10., 0.), Point3::new(10., 10., 10.));
    let mut api = new_fillet(&cube);
    add_oriented_radii(&mut api, &edge, Point3::new(10., 10., 0.), 2.0, 0.0);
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
fn brep_bench_spherical_octant_variable_round() {
    let outer = BRepPrimAPIMakeSphere::with_latitudes_angle(8.0, 0.0, PI / 2.0, PI / 2.0)
        .unwrap()
        .solid()
        .unwrap()
        .into_shape();
    let inner = BRepPrimAPIMakeSphere::with_latitudes_angle(2.0, 0.0, PI / 2.0, PI / 2.0)
        .unwrap()
        .solid()
        .unwrap()
        .into_shape();
    let octant = BRepAlgoAPICut::from_shapes(&outer, &inner)
        .unwrap()
        .shape()
        .clone();
    let edge = find_edge_between(&octant, Point3::new(0., 0., 2.), Point3::new(0., 0., 8.));
    let mut api = new_fillet(&octant);
    api.set_section_mode(FilletSectionMode::RollingBall);
    assert_eq!(api.section_mode(), FilletSectionMode::RollingBall);
    let r_inner = 2.0 / 2.0_f64.sqrt();
    let r_outer = 8.0 / 2.0_f64.sqrt();
    add_oriented_radii(&mut api, &edge, Point3::new(0., 0., 2.), r_inner, r_outer);
    build_and_check(&mut api, 249.80520325878905, 234.21401532551496, 1e-6);
}

#[test]
fn brep_bench_tee_of_two_cylinders() {
    let bar_ax = Axis2::new(
        Point3::new(-20., 0., 0.),
        Direction3::new(1., 0., 0.).unwrap(),
    )
    .unwrap();
    let bar = BRepPrimAPIMakeCylinder::with_axes(bar_ax, 6.0, 40.0)
        .solid()
        .unwrap()
        .into_shape();
    let stem = BRepPrimAPIMakeCylinder::new(3.0, 15.0)
        .solid()
        .unwrap()
        .into_shape();
    let tee = BRepAlgoAPIFuse::from_shapes(&bar, &stem)
        .unwrap()
        .shape()
        .clone();
    let junction: Vec<Edge> = unique_edges(&tee)
        .into_iter()
        .filter(|e| {
            let m = edge_midpoint(e);
            m.x().abs() < 3.5 && m.y().abs() < 3.5 && m.z() > 4.5 && m.z() < 7.0
        })
        .collect();
    assert!(!junction.is_empty());
    let mut api = new_fillet(&tee);
    api.set_section_mode(FilletSectionMode::RollingBall);
    for edge in &junction {
        api.add_with_radius(1.0, edge).unwrap();
    }
    build_and_check(&mut api, 4786.206212384999, 1906.16972839, 1e-6);
}

#[test]
fn brep_bench_bezier_dome_one_edge() {
    let solid = make_bezier_dome_block();
    let top_y0 = unique_edges(&solid)
        .into_iter()
        .find(|e| {
            let m = edge_midpoint(e);
            m.y().abs() < 1e-3 && m.z() > 1.0 && m.x() > 1.0 && m.x() < 19.0
        })
        .expect("top y=0 Bezier edge");
    let mut api = new_fillet(&solid);
    api.set_section_mode(FilletSectionMode::RollingBall);
    api.add_with_radius(1.0, &top_y0).unwrap();
    build_and_check(&mut api, 3149.170713175, 1307.507498975, 1e-6);
}
