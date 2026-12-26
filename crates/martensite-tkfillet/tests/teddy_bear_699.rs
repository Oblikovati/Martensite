//! Teddy-bear 6-edge alternating convex/concave corner (#699): single-call
//! `MixedCornerOrder::{Decline, ConvexFirst, ConcaveFirst}` and sequential 2-pass
//! rolling-ball filleting verified against closed-form volume, area, validity, and
//! 3-valent sphere location.
use martensite_tkbo::brep_algo_api::BRepAlgoAPIFuse;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::{FilletSectionMode, FilletShape};
use martensite_tkfillet::{MIXED_CORNER_DECLINE, MixedCornerOrder};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};
use martensite_tkmath::gp::Point3;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tkshhealing::shape_upgrade::ShapeUpgradeUnifySameDomain;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

const RADIUS: f64 = 1.0;
const CONVEX_FIRST_VOLUME: f64 = 31.658_983_701_650;
const CONCAVE_FIRST_VOLUME: f64 = 32.341_016_298_350;
const EXPECTED_AREA: f64 = 68.252_314_678_287;
const MEASURE_TOL: f64 = 1.0e-6;

/// Builds the 3-bar teddy-bear solid `[0,2]^3 ∪ 3 bars` with 6 alternating edges at `(2,2,2)`.
fn teddy_bear_solid() -> Shape {
    let bx = BRepPrimAPIMakeBox::from_points(Point3::new(0., 0., 0.), Point3::new(4., 2., 2.))
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let by = BRepPrimAPIMakeBox::from_points(Point3::new(0., 0., 0.), Point3::new(2., 4., 2.))
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let bz = BRepPrimAPIMakeBox::from_points(Point3::new(0., 0., 0.), Point3::new(2., 2., 4.))
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let f1 = BRepAlgoAPIFuse::from_shapes(&bx, &by).unwrap();
    assert!(f1.is_done());
    let f2 = BRepAlgoAPIFuse::from_shapes(f1.shape(), &bz).unwrap();
    assert!(f2.is_done());
    let unifier = ShapeUpgradeUnifySameDomain::new(f2.shape(), true, true, false);
    unifier.build().unwrap();
    let solid = unifier.shape();
    assert!(is_valid(&solid));
    assert!((volume(&solid) - 32.0).abs() < 1.0e-9);
    assert!((area(&solid) - 72.0).abs() < 1.0e-9);
    solid
}

fn is_valid(shape: &Shape) -> bool {
    BRepCheckAnalyzer::new(shape, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap()
}

fn volume(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::volume_properties(shape, &mut props, false, false, false).unwrap();
    props.mass()
}

fn area(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::surface_properties(shape, &mut props, false, false).unwrap();
    props.mass()
}

/// Collects the 3 convex and 3 concave edges meeting at `(2, 2, 2)` on the teddy-bear solid.
fn saddle_edges(solid: &Shape) -> (Vec<Edge>, Vec<Edge>) {
    let center = Point3::new(2., 2., 2.);
    let (mut convex, mut concave) = (Vec::new(), Vec::new());
    let mut ex = Explorer::new(solid, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        ex.next().unwrap();
        let (v1, v2) = topexp::vertices(&e, false);
        let (p1, p2) = (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap());
        let other = if p1.distance(&center) < 1.0e-6 {
            p2
        } else if p2.distance(&center) < 1.0e-6 {
            p1
        } else {
            continue;
        };
        let is_convex = (other.x() - 4.).abs() < 1.0e-6
            || (other.y() - 4.).abs() < 1.0e-6
            || (other.z() - 4.).abs() < 1.0e-6;
        let target = if is_convex { &mut convex } else { &mut concave };
        if !target.iter().any(|k: &Edge| k.is_same(&e)) {
            target.push(e);
        }
    }
    assert_eq!(convex.len(), 3, "expected 3 convex edges at (2,2,2)");
    assert_eq!(concave.len(), 3, "expected 3 concave edges at (2,2,2)");
    (convex, concave)
}

/// Finds the 3 surviving straight edges anchored at `anchors` pointing toward `(2, 2, 2)`.
fn surviving_stage2_edges(shape: &Shape, anchors: [Point3; 3]) -> Vec<Edge> {
    let mut out = Vec::new();
    let mut ex = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        ex.next().unwrap();
        if BRepAdaptorCurve::with_edge(&e).unwrap().get_type().unwrap() != CurveType::Line {
            continue;
        }
        let (v1, v2) = topexp::vertices(&e, false);
        let (p1, p2) = (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap());
        let matches = anchors.iter().any(|anchor| {
            let (near, other) = if p1.distance(anchor) < 1.0e-5 {
                (p1, p2)
            } else if p2.distance(anchor) < 1.0e-5 {
                (p2, p1)
            } else {
                return false;
            };
            let to_saddle = martensite_tkmath::gp::Vector3::between(near, Point3::new(2., 2., 2.))
                .normalized()
                .unwrap();
            let dir = martensite_tkmath::gp::Vector3::between(near, other)
                .normalized()
                .unwrap();
            dir.dot(to_saddle) > 1.0 - 1.0e-4
        });
        if matches && !out.iter().any(|k: &Edge| k.is_same(&e)) {
            out.push(e);
        }
    }
    assert_eq!(out.len(), 3, "expected 3 surviving Stage 2 edges");
    out
}

/// Asserts that `shape` has a spherical face of radius `RADIUS` centered at `expected_center`.
fn assert_corner_sphere(shape: &Shape, expected_center: Point3) {
    let mut spheres = Vec::new();
    let mut ex = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let face = topods::face(ex.current()).unwrap();
        ex.next().unwrap();
        let adaptor = BRepAdaptorSurface::with_face(&face, true).unwrap();
        if adaptor.get_type().unwrap() == SurfaceType::Sphere {
            spheres.push(adaptor.sphere().unwrap());
        }
    }
    assert_eq!(spheres.len(), 1, "expected 1 corner sphere face");
    let sph = spheres[0];
    assert!(
        (sph.radius() - RADIUS).abs() < 1.0e-4,
        "sphere radius {} != {RADIUS}",
        sph.radius()
    );
    assert!(
        sph.location().distance(&expected_center) < 1.0e-4,
        "sphere center {:?} != {expected_center:?}",
        sph.location()
    );
}

fn assert_teddy_result(shape: &Shape, expected_vol: f64, expected_sphere: Point3) {
    assert!(is_valid(shape), "result solid must pass BRepCheckAnalyzer");
    let got_vol = volume(shape);
    let got_area = area(shape);
    let vol_rel = (got_vol - expected_vol).abs() / expected_vol;
    let area_rel = (got_area - EXPECTED_AREA).abs() / EXPECTED_AREA;
    assert!(
        vol_rel < MEASURE_TOL,
        "volume {got_vol:.12} != {expected_vol:.12} (rel err {vol_rel:.3e})"
    );
    assert!(
        area_rel < MEASURE_TOL,
        "area {got_area:.12} != {EXPECTED_AREA:.12} (rel err {area_rel:.3e})"
    );
    assert_corner_sphere(shape, expected_sphere);
}

#[test]
fn single_call_default_decline_rejects_teddy_bear_corner() {
    let solid = teddy_bear_solid();
    let (convex, concave) = saddle_edges(&solid);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    assert_eq!(api.mixed_corner_order(), MixedCornerOrder::Decline);
    for e in convex.iter().chain(concave.iter()) {
        api.add_with_radius(RADIUS, e).unwrap();
    }
    let err = api.build(&ProgressRange::default()).unwrap_err();
    assert_eq!(err.exception_type(), MIXED_CORNER_DECLINE, "{err:?}");
    assert!(!api.is_done());
    assert!(!api.builder_of_fillets().builder_base().is_done());
}

#[test]
fn single_call_convex_first_matches_exact_rolling_ball_oracle() {
    let solid = teddy_bear_solid();
    let (convex, concave) = saddle_edges(&solid);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    api.set_mixed_corner_order(MixedCornerOrder::ConvexFirst);
    assert_eq!(api.mixed_corner_order(), MixedCornerOrder::ConvexFirst);
    for e in convex.iter().chain(concave.iter()) {
        api.add_with_radius(RADIUS, e).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    let c = 1.0 + std::f64::consts::SQRT_2;
    assert_teddy_result(
        api.shape().unwrap(),
        CONVEX_FIRST_VOLUME,
        Point3::new(c, c, c),
    );
}

#[test]
fn single_call_concave_first_matches_exact_rolling_ball_oracle() {
    let solid = teddy_bear_solid();
    let (convex, concave) = saddle_edges(&solid);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    api.set_mixed_corner_order(MixedCornerOrder::ConcaveFirst);
    assert_eq!(api.mixed_corner_order(), MixedCornerOrder::ConcaveFirst);
    for e in convex.iter().chain(concave.iter()) {
        api.add_with_radius(RADIUS, e).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    let c = 3.0 - std::f64::consts::SQRT_2;
    assert_teddy_result(
        api.shape().unwrap(),
        CONCAVE_FIRST_VOLUME,
        Point3::new(c, c, c),
    );
}

#[test]
fn sequential_two_pass_convex_first_matches_exact_rolling_ball_oracle() {
    let solid = teddy_bear_solid();
    let (convex, _) = saddle_edges(&solid);
    let mut pass1 = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for e in &convex {
        pass1.add_with_radius(RADIUS, e).unwrap();
    }
    pass1.build(&ProgressRange::default()).unwrap();
    assert!(pass1.is_done());
    let s1 = pass1.shape().unwrap().clone();
    assert!(is_valid(&s1));

    let concave_anchors = [
        Point3::new(0., 2., 2.),
        Point3::new(2., 0., 2.),
        Point3::new(2., 2., 0.),
    ];
    let rem = surviving_stage2_edges(&s1, concave_anchors);
    let mut pass2 = BRepFilletAPIMakeFillet::new(&s1, FilletShape::Rational).unwrap();
    pass2.set_section_mode(FilletSectionMode::RollingBall);
    for e in &rem {
        pass2.add_with_radius(RADIUS, e).unwrap();
    }
    pass2.build(&ProgressRange::default()).unwrap();
    assert!(pass2.is_done());
    let c = 1.0 + std::f64::consts::SQRT_2;
    assert_teddy_result(
        pass2.shape().unwrap(),
        CONVEX_FIRST_VOLUME,
        Point3::new(c, c, c),
    );
}

#[test]
fn sequential_two_pass_concave_first_matches_exact_rolling_ball_oracle() {
    let solid = teddy_bear_solid();
    let (_, concave) = saddle_edges(&solid);
    let mut pass1 = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for e in &concave {
        pass1.add_with_radius(RADIUS, e).unwrap();
    }
    pass1.build(&ProgressRange::default()).unwrap();
    assert!(pass1.is_done());
    let s1 = pass1.shape().unwrap().clone();
    assert!(is_valid(&s1));

    let convex_anchors = [
        Point3::new(4., 2., 2.),
        Point3::new(2., 4., 2.),
        Point3::new(2., 2., 4.),
    ];
    let rem = surviving_stage2_edges(&s1, convex_anchors);
    let mut pass2 = BRepFilletAPIMakeFillet::new(&s1, FilletShape::Rational).unwrap();
    pass2.set_section_mode(FilletSectionMode::RollingBall);
    for e in &rem {
        pass2.add_with_radius(RADIUS, e).unwrap();
    }
    pass2.build(&ProgressRange::default()).unwrap();
    assert!(pass2.is_done());
    let c = 3.0 - std::f64::consts::SQRT_2;
    assert_teddy_result(
        pass2.shape().unwrap(),
        CONCAVE_FIRST_VOLUME,
        Point3::new(c, c, c),
    );
}

#[test]
fn mixed_corner_order_is_send_and_sync() {
    fn assert_shared<T: Send + Sync>() {}
    assert_shared::<MixedCornerOrder>();
    assert_eq!(MixedCornerOrder::default(), MixedCornerOrder::Decline);
}
