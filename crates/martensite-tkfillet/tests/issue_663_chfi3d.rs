//! Reproducers and regression tests for issue #663 (ChFi3d face-overflow / keep-edge filleting,
//! tapered/filleted corner vertices, and 4-sided corner filling patch tolerance).
use martensite_tkbo::brep_algo_api::BRepAlgoAPIFuse;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis1, Direction3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeBox, BRepPrimAPIMakePrism, BRepPrimAPIMakeRevol,
};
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

fn is_valid(s: &Shape) -> bool {
    BRepCheckAnalyzer::new(s, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap()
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

fn nearest_edge(s: &Shape, target: Point3) -> Edge {
    let mut best: Option<(f64, Edge)> = None;
    let mut ex = Explorer::new(s, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        if let Ok((curve, f, l)) = BRepTool::curve(&e)
            && let Some(c) = curve.get()
            && let Ok(mid) = c.value(0.5 * (f + l))
        {
            let d = mid.distance(&target);
            if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                best = Some((d, e));
            }
        }
        ex.next().unwrap();
    }
    best.expect("expected at least one edge with 3D curve").1
}

fn fuse(a: &Shape, b: &Shape) -> Shape {
    let f = BRepAlgoAPIFuse::from_shapes(a, b).unwrap();
    assert!(f.is_done(), "fuse failed");
    f.shape().clone()
}

fn fuse_unified(a: &Shape, b: &Shape) -> Shape {
    let f = BRepAlgoAPIFuse::from_shapes(a, b).unwrap();
    assert!(f.is_done(), "fuse failed");
    let u = martensite_tkshhealing::shape_upgrade::ShapeUpgradeUnifySameDomain::new(
        f.shape(),
        true,
        true,
        false,
    );
    u.build().unwrap();
    u.shape()
}

/// Raccordo1 geometry (cm): web plane at X = 0.625, 60° drafted flank 0.69 cm wide
/// rising to X = 0.970, straight edge along Z of length 0.315 cm, filleted with R = 10.0 cm.
#[test]
fn issue_663_raccordo1_face_overflow_keep_edge() {
    let web = BRepPrimAPIMakeBox::from_points(
        Point3::new(0.0, 0.0, -0.1575),
        Point3::new(0.625, 6.0, 0.1575),
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone();

    // Drafted boss on +X: X from 0.625 to 0.970 (dx = 0.345 cm),
    // 60° flank from (0.625, 2.0) to (0.970, 2.0 - 0.345 * tan(60°)).
    let dy = 0.345 * martensite_cmath::tan(60.0_f64.to_radians());
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for p in [
        Point3::new(0.625, 0.0, -0.1575),
        Point3::new(0.625, 2.0, -0.1575),
        Point3::new(0.970, 2.0 - dy, -0.1575),
        Point3::new(0.970, 0.0, -0.1575),
    ] {
        poly.add_point(p).unwrap();
    }
    poly.close().unwrap();
    let wire = poly.wire().unwrap().clone();
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let boss = BRepPrimAPIMakePrism::new(face.as_ref(), Vector3::new(0.0, 0.0, 0.315), false, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    let body = fuse_unified(&web, &boss);
    let base_vol = volume_of(&body);
    let edge = nearest_edge(&body, Point3::new(0.625, 2.0, 0.0));

    let mut mk = BRepFilletAPIMakeFillet::new(&body, FilletShape::Rational).unwrap();
    mk.add_with_radius(10.0, &edge).unwrap();
    mk.build(&ProgressRange::default()).unwrap();
    assert!(
        mk.is_done(),
        "Raccordo1 R=10cm keep-edge fillet must succeed"
    );
    assert_eq!(mk.nb_faulty_contours(), 0);
    assert_eq!(mk.nb_faulty_vertices(), 0);
    let res = mk.shape().unwrap().clone();
    let new_vol = volume_of(&res);
    assert!(is_valid(&res), "Raccordo1 result must be BRepCheck-valid");
    assert!(
        new_vol > base_vol + 0.04,
        "concave R=10cm fillet should add material (base={base_vol:.6}, new={new_vol:.6})"
    );
}

/// Raccordo3 geometry (cm): web plane at X = 0.625 meeting a 4° tapered cone (R=1.64 at X=0,
/// height 0.90 along +X) along a ~0.9 cm curved arc edge, filleted with R = 2.0 cm.
#[test]
fn issue_663_raccordo3_cone_face_overflow_keep_edge() {
    let r1 = 1.64;
    let h = 0.90;
    let r_at_web = r1 - 0.625 * martensite_cmath::tan(4.0_f64.to_radians());
    let r2 = r1 - h * martensite_cmath::tan(4.0_f64.to_radians());
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for p in [
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(0.0, 4.0, 0.0),
        Point3::new(0.625, 4.0, 0.0),
        Point3::new(0.625, r_at_web, 0.0),
        Point3::new(h, r2, 0.0),
        Point3::new(h, 1.0, 0.0),
    ] {
        poly.add_point(p).unwrap();
    }
    poly.close().unwrap();
    let prof = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let ax = Axis1::new(
        Point3::new(0.0, 0.0, 0.0),
        Direction3::new(1.0, 0.0, 0.0).unwrap(),
    );
    let angle = 32.0_f64.to_radians();
    let body = BRepPrimAPIMakeRevol::new(prof.as_ref(), ax, angle, false)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    let base_vol = volume_of(&body);
    let a_mid = 0.5 * angle;
    let edge = nearest_edge(
        &body,
        Point3::new(
            0.625,
            r_at_web * martensite_cmath::cos(a_mid),
            r_at_web * martensite_cmath::sin(a_mid),
        ),
    );

    let mut mk = BRepFilletAPIMakeFillet::new(&body, FilletShape::Rational).unwrap();
    mk.add_with_radius(2.0, &edge).unwrap();
    mk.build(&ProgressRange::default()).unwrap();
    assert!(
        mk.is_done(),
        "Raccordo3 R=2cm cone keep-edge fillet must succeed"
    );
    assert_eq!(mk.nb_faulty_contours(), 0);
    assert_eq!(mk.nb_faulty_vertices(), 0);
    let res = mk.shape().unwrap().clone();
    let new_vol = volume_of(&res);
    assert!(is_valid(&res), "Raccordo3 result must be BRepCheck-valid");
    assert!(
        new_vol > base_vol + 0.05,
        "concave R=2cm cone fillet should add material (base={base_vol:.6}, new={new_vol:.6})"
    );
}

/// Raccordo23-style 4-sided GeomPlate corner patch: a 4-edge vertex with a 60° drafted flank
/// and curved fillet boundary where a R=0.3 cm fillet terminates and triggers `perform_more_three_corner`
/// (`GeomPlate`); checks that vertex/edge/face tolerances stay tight.
#[test]
fn issue_663_four_sided_corner_plate_tolerance() {
    // Build a block with a 60° drafted flank on +Y and a cylindrical boss on +Z, then fillet
    // 4 edges meeting at a 4-edge vertex so `perform_more_three_corner` (GeomPlate) runs.
    let mut poly = BRepBuilderAPIMakePolygon::new();
    let dy = 0.345 * martensite_cmath::tan(60.0_f64.to_radians());
    for p in [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(0.97, 0.0, 0.0),
        Point3::new(0.97, 2.35, 0.0),
        Point3::new(0.625, 2.35 + dy, 0.0),
        Point3::new(0.0, 2.35 + dy, 0.0),
    ] {
        poly.add_point(p).unwrap();
    }
    poly.close().unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let base = BRepPrimAPIMakePrism::new(face.as_ref(), Vector3::new(0.0, 0.0, 2.0), false, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    // Add a stepped cap on top (+Z) with an edge meeting the drafted corner at (0.97, 2.35, 2.0)
    // to create a 4-edge vertex where a curved/non-orthogonal fillet meets drafted flanks.
    let cap =
        BRepPrimAPIMakeBox::from_points(Point3::new(0.0, 0.0, 2.0), Point3::new(0.97, 2.35, 3.0))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let body = fuse(&base, &cap);

    // First fillet the vertical drafted corner edge (0.97, 2.35, 0..2) with R=0.15, then fillet
    // the horizontal top-of-base edge at X=0.97, Z=2.0 with R=0.30, OR fillet all 4 edges at
    // the 4-edge vertex (0.97, 2.35, 2.0) simultaneously.
    let e_vert_lo = nearest_edge(&body, Point3::new(0.97, 2.35, 1.0));
    let e_vert_hi = nearest_edge(&body, Point3::new(0.97, 2.35, 2.5));
    let e_horiz_x = nearest_edge(&body, Point3::new(0.97, 1.17, 2.0));
    let e_horiz_y = nearest_edge(&body, Point3::new(0.48, 2.35, 2.0));

    let mut mk = BRepFilletAPIMakeFillet::new(&body, FilletShape::Rational).unwrap();
    mk.add_with_radius(0.3, &e_vert_lo).unwrap();
    mk.add_with_radius(0.3, &e_vert_hi).unwrap();
    mk.add_with_radius(0.3, &e_horiz_x).unwrap();
    mk.add_with_radius(0.3, &e_horiz_y).unwrap();
    mk.build(&ProgressRange::default()).unwrap();
    assert!(mk.is_done(), "4-edge drafted corner fillet must succeed");
    assert_eq!(mk.nb_faulty_contours(), 0);
    assert_eq!(mk.nb_faulty_vertices(), 0);
    let res = mk.shape().unwrap().clone();
    assert!(
        is_valid(&res),
        "corner fillet result must be BRepCheck-valid"
    );
    let (mv, me, mf) = max_tolerances(&res);
    assert!(
        mv < 0.002 && me < 0.002 && mf < 0.002,
        "corner patch tolerances must stay below 0.002 cm (got v={mv:.6e}, e={me:.6e}, f={mf:.6e})"
    );
}

/// Fillet ending at a 4-edge drafted vertex (tests GeomPlate empty-projection fallback)
/// followed by a sequential beam-to-cap fillet ending on a previously filleted face (#663).
#[test]
fn issue_663_sequential_fillet_on_drafted_filleted_vertex() {
    let mut poly = BRepBuilderAPIMakePolygon::new();
    let dy = 0.345 * martensite_cmath::tan(60.0_f64.to_radians());
    for p in [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(0.97, 0.0, 0.0),
        Point3::new(0.97, 2.35, 0.0),
        Point3::new(0.625, 2.35 + dy, 0.0),
        Point3::new(0.0, 2.35 + dy, 0.0),
    ] {
        poly.add_point(p).unwrap();
    }
    poly.close().unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let base = BRepPrimAPIMakePrism::new(face.as_ref(), Vector3::new(0.0, 0.0, 2.0), false, true)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let cap =
        BRepPrimAPIMakeBox::from_points(Point3::new(0.0, 0.0, 2.0), Point3::new(0.97, 2.35, 3.0))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let body = fuse(&base, &cap);

    // Step 1: fillet the vertical drafted corner edge (0.97, 2.35, 0..2) with R=0.25 cm
    // ending at the 4-edge drafted vertex (previously failed with CompProjectedCurve part 1..0).
    let e_vert_lo = nearest_edge(&body, Point3::new(0.97, 2.35, 1.0));
    let mut mk1 = BRepFilletAPIMakeFillet::new(&body, FilletShape::Rational).unwrap();
    mk1.add_with_radius(0.25, &e_vert_lo).unwrap();
    mk1.build(&ProgressRange::default()).unwrap();
    assert!(
        mk1.is_done(),
        "step 1 fillet at 4-edge drafted vertex must succeed"
    );
    let step1 = mk1.shape().unwrap().clone();
    assert!(is_valid(&step1), "step 1 result must be BRepCheck-valid");

    // Step 2: beam-to-cap sequential fillet meeting a previously filleted cap face (Raccordo20/21).
    let beam =
        BRepPrimAPIMakeBox::from_points(Point3::new(-0.4, 0.0, 0.0), Point3::new(0.4, 2.0, 1.5))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let cap2 =
        BRepPrimAPIMakeBox::from_points(Point3::new(-0.8, 2.0, 0.0), Point3::new(0.8, 3.5, 2.0))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let body2 = fuse_unified(&beam, &cap2);
    // First fillet the cap's top-front edge at Y=2.0, Z=2.0 with R=0.2 cm.
    let e_cap_top = nearest_edge(&body2, Point3::new(0.0, 2.0, 2.0));
    let mut mk_cap = BRepFilletAPIMakeFillet::new(&body2, FilletShape::Rational).unwrap();
    mk_cap.add_with_radius(0.2, &e_cap_top).unwrap();
    mk_cap.build(&ProgressRange::default()).unwrap();
    assert!(mk_cap.is_done(), "cap top fillet must succeed");
    let body2_filleted = mk_cap.shape().unwrap().clone();
    // Now fillet the beam-to-cap edges at X=±0.4, Y=2.0 with R=0.1 cm.
    let e_beam_l = nearest_edge(&body2_filleted, Point3::new(-0.4, 2.0, 0.75));
    let e_beam_r = nearest_edge(&body2_filleted, Point3::new(0.4, 2.0, 0.75));
    let mut mk2 = BRepFilletAPIMakeFillet::new(&body2_filleted, FilletShape::Rational).unwrap();
    mk2.add_with_radius(0.1, &e_beam_l).unwrap();
    mk2.add_with_radius(0.1, &e_beam_r).unwrap();
    mk2.build(&ProgressRange::default()).unwrap();
    assert!(mk2.is_done(), "step 2 beam-to-cap fillet must succeed");
    let res2 = mk2.shape().unwrap().clone();
    assert!(is_valid(&res2), "step 2 result must be BRepCheck-valid");
    let (mv, me, mf) = max_tolerances(&res2);
    assert!(
        mv < 0.002 && me < 0.002 && mf < 0.002,
        "step 2 tolerances must stay below 0.002 cm (got v={mv:.6e}, e={me:.6e}, f={mf:.6e})"
    );
}
