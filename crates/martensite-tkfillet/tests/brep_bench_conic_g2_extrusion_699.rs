//! Owned `< 1e-6` brep-bench regression tests for the remaining 7 cases from #699:
//! - #698 section laws: `conic-edge`, `parabolic-cylinder-rim`, `g2-edge`.
//! - #700 `SurfaceOfExtrusion` area integration: `elliptic-cylinder-rim`,
//!   `elliptic-hole-rim`, `elliptic-boss-root`, `spline-boss-rim`.
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::Handle;
use martensite_tkfillet::blend_func::{ConicRho, SectionLaw};
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::geom::{GeomBSplineCurve, GeomCurve, GeomEllipse};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::CurveType;
use martensite_tkmath::gp::{Axis2, Direction3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeBox, BRepPrimAPIMakeCylinder, BRepPrimAPIMakePrism,
};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::{BRepGProp, VolumeGKFlags};

const REL_TOL: f64 = 1.0e-6;
const MAX_ENTITY_TOL: f64 = 1.0e-2;
const BEAN_POLES: [(f64, f64); 8] = [
    (-10.0, -5.0),
    (0.0, -7.0),
    (10.0, -5.0),
    (12.0, 4.0),
    (4.0, 7.0),
    (0.0, 3.0),
    (-4.0, 7.0),
    (-12.0, 4.0),
];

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

fn find_edge_between(shape: &Shape, a: Point3, b: Point3) -> Edge {
    unique_edges(shape)
        .into_iter()
        .find(|e| {
            let (v1, v2) = topexp::vertices(e, false);
            let (p1, p2) = (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap());
            (p1.distance(&a) < 1e-4 && p2.distance(&b) < 1e-4)
                || (p1.distance(&b) < 1e-4 && p2.distance(&a) < 1e-4)
        })
        .expect("expected edge between endpoints")
}

fn find_non_line_edges_at_z(shape: &Shape, z: f64) -> Vec<Edge> {
    unique_edges(shape)
        .into_iter()
        .filter(|e| {
            let curve = BRepAdaptorCurve::with_edge(e).unwrap();
            let mid = edge_midpoint(e);
            curve.get_type().unwrap() != CurveType::Line && (mid.z() - z).abs() < 1e-4
        })
        .collect()
}

fn find_curved_edges_at_z(shape: &Shape, z: f64, expected_type: CurveType) -> Vec<Edge> {
    unique_edges(shape)
        .into_iter()
        .filter(|e| {
            let curve = BRepAdaptorCurve::with_edge(e).unwrap();
            let mid = edge_midpoint(e);
            curve.get_type().unwrap() == expected_type && (mid.z() - z).abs() < 1e-4
        })
        .collect()
}

fn box_from_corners(min: [f64; 3], max: [f64; 3]) -> Shape {
    let p0 = Point3::new(min[0], min[1], min[2]);
    let p1 = Point3::new(max[0], max[1], max[2]);
    BRepPrimAPIMakeBox::from_points(p0, p1)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn extrude_closed_curve(curve: &Handle<dyn GeomCurve>, height: f64) -> Shape {
    let edge = BRepBuilderAPIMakeEdge::from_curve(curve)
        .unwrap()
        .edge()
        .unwrap();
    let wire = BRepBuilderAPIMakeWire::from_edge(&edge)
        .unwrap()
        .wire()
        .unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap();
    let vec = Vector3::new(0.0, 0.0, height);
    BRepPrimAPIMakePrism::new(&face.into_shape(), vec, false, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn elliptic_prism(z0: f64, height: f64, major: f64, minor: f64) -> Shape {
    let ax = Axis2::with_x_direction(
        Point3::new(0.0, 0.0, z0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
        Direction3::new(1.0, 0.0, 0.0).unwrap(),
    )
    .unwrap();
    let ellipse: Handle<dyn GeomCurve> =
        Handle::new(GeomEllipse::new(ax, major, minor).unwrap()).cast();
    extrude_closed_curve(&ellipse, height)
}

fn periodic_bean_prism(height: f64) -> Shape {
    let mut poles: Array1<'static, Point3> = Array1::with_bounds(1, 8).unwrap();
    for (i, &(x, y)) in BEAN_POLES.iter().enumerate() {
        poles
            .set_value(i as i32 + 1, Point3::new(x, y, 0.0))
            .unwrap();
    }
    let mut knots: Array1<'static, f64> = Array1::with_bounds(1, 9).unwrap();
    let mut mults: Array1<'static, i32> = Array1::with_bounds(1, 9).unwrap();
    for i in 1..=9 {
        knots.set_value(i, f64::from(i - 1)).unwrap();
        mults.set_value(i, 1).unwrap();
    }
    let spline: Handle<dyn GeomCurve> =
        Handle::new(GeomBSplineCurve::new(&poles, &knots, &mults, 3, true).unwrap()).cast();
    extrude_closed_curve(&spline, height)
}

fn assert_faces_and_tolerances(label: &str, shape: &Shape) {
    let mut ex = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut faces = 0;
    while ex.more() {
        let face = topods::face(ex.current()).unwrap();
        assert!(!BRepTool::surface(&face).unwrap().is_null(), "{label}");
        let tol = BRepTool::face_tolerance(&face).unwrap();
        assert!(tol.is_finite() && tol <= MAX_ENTITY_TOL, "{label}: {tol}");
        let mut fp = GProps::new();
        BRepGProp::surface_properties_eps(face.as_ref(), &mut fp, 1e-6, false).unwrap();
        assert!(fp.mass() > 0.0, "{label}: degenerate zero-area face");
        faces += 1;
        ex.next().unwrap();
    }
    assert!(faces > 0, "{label}: empty result");
}

fn assert_history(label: &str, api: &mut BRepFilletAPIMakeFillet, seed_edge: &Edge) {
    assert!(api.nb_surfaces() >= 1, "{label}: no generated surfaces");
    assert!(
        !api.new_faces(1).unwrap().is_empty(),
        "{label}: no new faces"
    );
    assert!(
        !api.generated(seed_edge.as_ref()).unwrap().is_empty(),
        "{label}: missing edge history"
    );
}

fn assert_volume_and_area(label: &str, shape: &Shape, expected_vol: f64, expected_area: f64) {
    let mut vp_gk = GProps::new();
    let gk_err =
        BRepGProp::volume_properties_gk(shape, &mut vp_gk, 1e-8, false, VolumeGKFlags::default())
            .unwrap();
    assert!(
        (0.0..1e-6).contains(&gk_err),
        "{label}: vol GK err {gk_err:.3e}"
    );
    let mut vp_eps = GProps::new();
    let eps_err = BRepGProp::volume_properties_eps(shape, &mut vp_eps, 1e-8, false, false).unwrap();
    assert!(
        eps_err.is_finite() && eps_err < 1e-6,
        "{label}: vol eps err {eps_err:.3e}"
    );
    let mut ap = GProps::new();
    let a_err = BRepGProp::surface_properties_eps(shape, &mut ap, 1e-8, false).unwrap();
    assert!(
        a_err.is_finite() && a_err < 1e-6,
        "{label}: area err {a_err:.3e}"
    );
    let gk_rel = (vp_gk.mass() - expected_vol).abs() / expected_vol;
    let eps_rel = (vp_eps.mass() - expected_vol).abs() / expected_vol;
    let area_rel = (ap.mass() - expected_area).abs() / expected_area;
    assert!(
        gk_rel < REL_TOL,
        "{label}: vol_gk {} != {expected_vol} ({gk_rel:.3e})",
        vp_gk.mass()
    );
    assert!(
        eps_rel < REL_TOL,
        "{label}: vol_eps {} != {expected_vol} ({eps_rel:.3e})",
        vp_eps.mass()
    );
    assert!(
        area_rel < REL_TOL,
        "{label}: area {} != {expected_area} ({area_rel:.3e})",
        ap.mass()
    );
}

fn build_and_check_exact(
    label: &str,
    api: &mut BRepFilletAPIMakeFillet,
    seed_edge: &Edge,
    expected_vol: f64,
    expected_area: f64,
) {
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "{label}: build not done");
    let shape = api.shape().unwrap().clone();
    let valid = BRepCheckAnalyzer::new(&shape, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap();
    assert!(valid, "{label}: result failed BRepCheckAnalyzer");
    assert_volume_and_area(label, &shape, expected_vol, expected_area);
    assert_faces_and_tolerances(label, &shape);
    assert_history(label, api, seed_edge);
}

#[test]
fn brep_bench_conic_edge() {
    let block = box_from_corners([0.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let edge = find_edge_between(
        &block,
        Point3::new(20.0, 0.0, 10.0),
        Point3::new(20.0, 10.0, 10.0),
    );
    let mut api = BRepFilletAPIMakeFillet::new(&block, FilletShape::Polynomial).unwrap();
    api.add_with_radius(3.0, &edge).unwrap();
    api.set_section_law(SectionLaw::Conic(ConicRho::new(0.5).unwrap()), 1)
        .unwrap();
    build_and_check_exact("conic-edge", &mut api, &edge, 1985.0, 985.696_757_204_207);
}

#[test]
fn brep_bench_parabolic_cylinder_rim() {
    let cyl = BRepPrimAPIMakeCylinder::new(5.0, 10.0)
        .shape()
        .unwrap()
        .clone();
    let rims = find_curved_edges_at_z(&cyl, 10.0, CurveType::Circle);
    assert_eq!(rims.len(), 1, "expected one top circular rim");
    let mut api = BRepFilletAPIMakeFillet::new(&cyl, FilletShape::Polynomial).unwrap();
    api.add_with_radius(2.0, &rims[0]).unwrap();
    api.set_section_law(SectionLaw::Conic(ConicRho::new(0.5).unwrap()), 1)
        .unwrap();
    build_and_check_exact(
        "parabolic-cylinder-rim",
        &mut api,
        &rims[0],
        766.129_728_455_431,
        446.199_358_258_659_23,
    );
}

#[test]
fn brep_bench_g2_edge() {
    let block = box_from_corners([0.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let edge = find_edge_between(
        &block,
        Point3::new(20.0, 0.0, 10.0),
        Point3::new(20.0, 10.0, 10.0),
    );
    let mut api = BRepFilletAPIMakeFillet::new(&block, FilletShape::Polynomial).unwrap();
    api.add_with_radius(3.0, &edge).unwrap();
    api.set_section_law(SectionLaw::CurvatureContinuous, 1)
        .unwrap();
    build_and_check_exact("g2-edge", &mut api, &edge, 1991.0, 989.543_194_396_835_3);
}

#[test]
fn brep_bench_elliptic_cylinder_rim() {
    let solid = elliptic_prism(0.0, 8.0, 10.0, 6.0);
    let rims = find_curved_edges_at_z(&solid, 8.0, CurveType::Ellipse);
    assert_eq!(rims.len(), 1, "expected one top elliptic rim");
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    api.add_with_radius(2.0, &rims[0]).unwrap();
    build_and_check_exact(
        "elliptic-cylinder-rim",
        &mut api,
        &rims[0],
        1_466.548_831_454_315_4,
        739.818_667_771_573_5,
    );
}

#[test]
fn brep_bench_elliptic_hole_rim() {
    let plate = box_from_corners([-15.0, -10.0, 0.0], [15.0, 10.0, 4.0]);
    let cutter = elliptic_prism(-1.0, 6.0, 6.0, 3.0);
    let solid = BRepAlgoAPICut::from_shapes(&plate, &cutter)
        .unwrap()
        .shape()
        .clone();
    let rims = find_non_line_edges_at_z(&solid, 4.0);
    assert!(!rims.is_empty(), "expected top elliptic hole rim");
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in &rims {
        api.add_with_radius(1.0, edge).unwrap();
    }
    build_and_check_exact(
        "elliptic-hole-rim",
        &mut api,
        &rims[0],
        2_167.266_667_040_222,
        1_591.133_916_865_91,
    );
}

#[test]
fn brep_bench_elliptic_boss_root() {
    let plate = box_from_corners([-20.0, -15.0, 0.0], [20.0, 15.0, 4.0]);
    let boss = elliptic_prism(4.0, 6.0, 10.0, 6.0);
    let solid = BRepAlgoAPIFuse::from_shapes(&plate, &boss)
        .unwrap()
        .shape()
        .clone();
    let roots = find_curved_edges_at_z(&solid, 4.0, CurveType::Ellipse);
    assert!(!roots.is_empty(), "expected elliptic boss root edges");
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in &roots {
        api.add_with_radius(2.0, edge).unwrap();
    }
    build_and_check_exact(
        "elliptic-boss-root",
        &mut api,
        &roots[0],
        5_977.207_966_448_124,
        3_224.278_165_409_765_7,
    );
}

#[test]
fn brep_bench_spline_boss_rim() {
    let solid = periodic_bean_prism(6.0);
    let rims = find_curved_edges_at_z(&solid, 6.0, CurveType::BSplineCurve);
    assert_eq!(rims.len(), 1, "expected one top spline rim");
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    api.add_with_radius(1.0, &rims[0]).unwrap();
    build_and_check_exact(
        "spline-boss-rim",
        &mut api,
        &rims[0],
        1_280.739_036_317_494_8,
        746.136_082_812_943,
    );
}
