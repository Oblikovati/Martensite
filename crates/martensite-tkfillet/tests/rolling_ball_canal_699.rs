//! Owned regression suite for #699 Slice 2 (`FilletSectionMode::RollingBall` & canal):
//! - Constant-radius 3D rolling-ball geometry (`tee-of-two-cylinders`,
//!   `bezier-dome-one-edge`) and variable-radius sphere-envelope canal surfaces
//!   (`spherical-octant-variable-round`, `cube10` tilted canal-circle end-face bow).
//! - Canal arc-length (`angle * rho`), `CANAL_ENVELOPE_DECLINE` on singular/supersonic
//!   envelopes, `SECTION_LAW_DECLINE` on non-circular section laws in `RollingBall` mode,
//!   and `ROLLING_BALL_DECLINE` on restriction walks.
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::Array2;
use martensite_tkernel::standard::Handle;
use martensite_tkfillet::blend::BlendAppFunction;
use martensite_tkfillet::blend_func::{EvolRad, SECTION_LAW_DECLINE, SectionLaw};
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::{
    CANAL_ENVELOPE_DECLINE, FilletSectionMode, FilletShape, ROLLING_BALL_DECLINE,
};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::{
    GeomBezierSurface, GeomCircle, GeomCurve, GeomCylindricalSurface, GeomLine, GeomPlane,
    GeomSurface,
};
use martensite_tkg3d::geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeomalgo::law::{LawFunction, LawLinear};
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Axis3, Direction3, Point3};
use martensite_tkmath::math::Vector;
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeBox, BRepPrimAPIMakeCylinder, BRepPrimAPIMakeOneAxis, BRepPrimAPIMakeSphere,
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

fn new_rolling_fillet(shape: &Shape) -> BRepFilletAPIMakeFillet {
    let mut api = BRepFilletAPIMakeFillet::new(shape, FilletShape::Rational).unwrap();
    api.set_params(1e-2, 1e-4, 1e-5, 1e-5, 1e-6, 1e-3);
    api.set_section_mode(FilletSectionMode::RollingBall);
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
    vol_rel_tol: f64,
    area_rel_tol: f64,
) -> (f64, f64) {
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
        vol_rel < vol_rel_tol,
        "volume {vol} expected {expected_vol} (rel err {vol_rel:.3e} >= {vol_rel_tol:.1e})"
    );
    assert!(
        area_rel < area_rel_tol,
        "area {area} expected {expected_area} (rel err {area_rel:.3e} >= {area_rel_tol:.1e})"
    );
    (vol, area)
}

fn cube10() -> Shape {
    BRepPrimAPIMakeBox::from_sizes(10., 10., 10.)
        .unwrap()
        .shape()
        .unwrap()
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

fn plane_adaptor(normal: Direction3, x: Direction3) -> Handle<dyn Adaptor3dSurface> {
    let surf: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(
        Axis3::new(Point3::default(), normal, x).unwrap(),
    ))
    .cast();
    Handle::new(GeomAdaptorSurface::with_surface(&surf).unwrap()).cast()
}

fn vec4(vals: [f64; 4]) -> Vector<'static> {
    let mut v = Vector::with_bounds(1, 4).unwrap();
    for (i, val) in (1..).zip(vals) {
        v[i] = val;
    }
    v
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
    let edge = find_edge_between(&octant, pt(0., 0., 2.), pt(0., 0., 8.));
    let mut api = new_rolling_fillet(&octant);
    assert_eq!(api.section_mode(), FilletSectionMode::RollingBall);
    add_oriented_radii(
        &mut api,
        &edge,
        pt(0., 0., 2.),
        2.0 / 2.0_f64.sqrt(),
        8.0 / 2.0_f64.sqrt(),
    );
    build_and_check(&mut api, 249.80520325878905, 234.21401532551496, 1e-6, 1e-6);
    assert_faces_tolerances_and_history(&mut api, &edge, 1e-2);
}

#[test]
fn brep_bench_tee_of_two_cylinders() {
    let bar_ax = Axis2::new(pt(-20., 0., 0.), Direction3::new(1., 0., 0.).unwrap()).unwrap();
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
    let mut api = new_rolling_fillet(&tee);
    for edge in &junction {
        api.add_with_radius(1.0, edge).unwrap();
    }
    build_and_check(&mut api, 4786.206212384999, 1906.16972839, 1e-6, 1e-6);
    assert_faces_tolerances_and_history(&mut api, &junction[0], 1e-2);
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
    let mut api = new_rolling_fillet(&solid);
    api.add_with_radius(1.0, &top_y0).unwrap();
    build_and_check(&mut api, 3149.170713175, 1307.507498975, 1e-6, 1e-6);
    assert_faces_tolerances_and_history(&mut api, &top_y0, 1e-2);
}

#[test]
fn cube10_variable_radius_rolling_ball_end_face_bow() {
    let cube = cube10();
    let edge = find_edge_between(&cube, pt(10., 10., 0.), pt(10., 10., 10.));
    let mut api = new_rolling_fillet(&cube);
    add_oriented_radii(&mut api, &edge, pt(10., 10., 0.), 1.0, 2.0);
    // Exact right-circular-cone canal clipped by z=0 and z=10 has volume 995.009058 (vs
    // NormalSection 994.992624); tilted characteristic circle bows inward at z=0.
    let (vol, _) = build_and_check(&mut api, 995.009058307879, 592.513587461819, 2e-6, 5e-5);
    assert!(
        vol > 995.005,
        "rolling-ball canal volume {vol} should exceed NormalSection 994.9926"
    );
    assert_faces_tolerances_and_history(&mut api, &edge, 1e-2);
}

#[test]
fn canal_arc_length_uses_characteristic_radius_rho() {
    let s1 = plane_adaptor(
        Direction3::new(1., 0., 0.).unwrap(),
        Direction3::new(0., 1., 0.).unwrap(),
    );
    let s2 = plane_adaptor(
        Direction3::new(0., 1., 0.).unwrap(),
        Direction3::new(0., 0., 1.).unwrap(),
    );
    let line: Handle<dyn GeomCurve> = Handle::new(GeomLine::from_point(
        Point3::default(),
        Direction3::new(0., 0., 1.).unwrap(),
    ))
    .cast();
    let guide: Handle<dyn Adaptor3dCurve> =
        Handle::new(GeomAdaptorCurve::with_curve(&line).unwrap()).cast();
    let linear = LawLinear::new();
    linear.set(1.0, 1.0 / 2.0_f64.sqrt(), 8.0, 8.0 / 2.0_f64.sqrt());
    let law: Handle<dyn LawFunction> = Handle::new(linear).into_upcast();
    let mut func = EvolRad::new(&s1, &s2, &guide, &law).unwrap();
    func.set_choix(2);
    func.set_section_mode(FilletSectionMode::RollingBall);
    let t = 4.0;
    let r = t / 2.0_f64.sqrt();
    func.set_param(t).unwrap();
    assert!(func.is_solution(&vec4([r, t, t, r]), 1e-6).unwrap());
    let expected_rho = 6.0_f64.sqrt();
    let expected_arc_len = martensite_cmath::acos(-1.0 / 3.0) * expected_rho;
    let actual_len = func.get_section_size().unwrap();
    assert!(
        (actual_len - expected_arc_len).abs() < 1e-10,
        "canal arc length {actual_len} expected angle*rho = {expected_arc_len} (not angle*R = {})",
        martensite_cmath::acos(-1.0 / 3.0) * r
    );
}

#[test]
fn stationary_and_supersonic_canal_decline_with_canal_envelope_decline() {
    // 1. Stationary ball center |C'| == 0: cylinder r=2 + plane z=0 with R(t)=2 along rim.
    let cyl: Handle<dyn GeomSurface> =
        Handle::new(GeomCylindricalSurface::new(Axis3::default(), 2.0).unwrap()).cast();
    let s_cyl: Handle<dyn Adaptor3dSurface> =
        Handle::new(GeomAdaptorSurface::with_surface(&cyl).unwrap()).cast();
    let s_pln = plane_adaptor(
        Direction3::new(0., 0., 1.).unwrap(),
        Direction3::new(1., 0., 0.).unwrap(),
    );
    let circ: Handle<dyn GeomCurve> = Handle::new(
        GeomCircle::new(
            Axis2::new(Point3::default(), Direction3::new(0., 0., 1.).unwrap()).unwrap(),
            2.0,
        )
        .unwrap(),
    )
    .cast();
    let g_circ: Handle<dyn Adaptor3dCurve> =
        Handle::new(GeomAdaptorCurve::with_curve(&circ).unwrap()).cast();
    let const_law = LawLinear::new();
    const_law.set(0.0, 2.0, 2.0 * PI, 2.0);
    let law_h: Handle<dyn LawFunction> = Handle::new(const_law).into_upcast();
    let mut stat_fn = EvolRad::new(&s_cyl, &s_pln, &g_circ, &law_h).unwrap();
    stat_fn.set_choix(3);
    stat_fn.set_section_mode(FilletSectionMode::RollingBall);
    stat_fn.set_param(0.0).unwrap();
    let err = stat_fn
        .is_solution(&vec4([0.0, 2.0, 0.0, 0.0]), 1e-6)
        .unwrap_err();
    assert_eq!(err.exception_type(), CANAL_ENVELOPE_DECLINE);
    let err2 = stat_fn
        .section_circle(0.0, [0.0, 2.0, 0.0, 0.0])
        .unwrap_err();
    assert_eq!(err2.exception_type(), CANAL_ENVELOPE_DECLINE);

    // 2. Supersonic slope |R'/|C'|| >= 1 - 1e-12 on two nearly-tangent planes (alpha = 1e-7).
    let alpha = 1.0e-7_f64;
    let x = Direction3::new(1., 0., 0.).unwrap();
    let p1 = plane_adaptor(Direction3::new(0., 0., 1.).unwrap(), x);
    let p2 = plane_adaptor(
        Direction3::new(
            0.,
            -martensite_cmath::sin(alpha),
            martensite_cmath::cos(alpha),
        )
        .unwrap(),
        x,
    );
    let line: Handle<dyn GeomCurve> =
        Handle::new(GeomLine::from_point(Point3::default(), x)).cast();
    let g_line: Handle<dyn Adaptor3dCurve> =
        Handle::new(GeomAdaptorCurve::with_curve(&line).unwrap()).cast();
    let steep = LawLinear::new();
    steep.set(0.0, 1.0, 1.0, 1.0 + 1.0e7);
    let steep_h: Handle<dyn LawFunction> = Handle::new(steep).into_upcast();
    let mut sup_fn = EvolRad::new(&p1, &p2, &g_line, &steep_h).unwrap();
    sup_fn.set_choix(1);
    sup_fn.set_section_mode(FilletSectionMode::RollingBall);
    sup_fn.set_param(0.0).unwrap();
    let v = martensite_cmath::tan(0.5 * alpha);
    let err = sup_fn
        .is_solution(&vec4([0.0, -v, 0.0, v]), 1e-6)
        .unwrap_err();
    assert_eq!(err.exception_type(), CANAL_ENVELOPE_DECLINE);
    let err2 = sup_fn.section_circle(0.0, [0.0, -v, 0.0, v]).unwrap_err();
    assert_eq!(err2.exception_type(), CANAL_ENVELOPE_DECLINE);
}

#[test]
fn non_circular_section_law_declines_in_rolling_ball_mode() {
    let cube = cube10();
    let edge = find_edge_between(&cube, pt(10., 10., 0.), pt(10., 10., 10.));
    let mut api = new_rolling_fillet(&cube);
    api.add_with_radius(1.5, &edge).unwrap();
    api.set_section_law(SectionLaw::CurvatureContinuous, 1)
        .unwrap();
    let err = api.build(&ProgressRange::default()).unwrap_err();
    assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);
    assert!(err.message().contains("RollingBall"), "{err:?}");
    assert!(err.message().contains("CurvatureContinuous"), "{err:?}");
}

#[test]
fn rolling_ball_restriction_walk_declines_with_rolling_ball_decline() {
    let narrow = BRepPrimAPIMakeBox::from_sizes(10., 2., 10.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let edge = find_edge_between(&narrow, pt(10., 2., 0.), pt(10., 2., 10.));
    let mut api = new_rolling_fillet(&narrow);
    api.add_with_radius(3.0, &edge).unwrap();
    let err = api.build(&ProgressRange::default()).unwrap_err();
    assert_eq!(err.exception_type(), ROLLING_BALL_DECLINE);
}
