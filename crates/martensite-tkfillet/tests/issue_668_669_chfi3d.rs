//! Reproducers and regression tests for issues #668 (revolved dish seam-vertex tolerance)
//! and #669 (connecting-rod R100 mm Raccordo1 limiting vertex failure).
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis1, Axis2, Circle3, Direction3, Plane3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeBox, BRepPrimAPIMakePrism, BRepPrimAPIMakeRevol,
};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon,
    BRepBuilderAPIMakeShape, BRepBuilderAPIMakeWire,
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

fn xy_pt_mm(p: [f64; 2]) -> Point3 {
    Point3::new(p[0] / 10.0, p[1] / 10.0, 0.0)
}

fn line_edge_mm(p: [f64; 2], q: [f64; 2]) -> Edge {
    BRepBuilderAPIMakeEdge::from_points(xy_pt_mm(p), xy_pt_mm(q))
        .unwrap()
        .edge()
        .unwrap()
        .clone()
}

fn arc_edge_mm(center: [f64; 2], start: [f64; 2], end: [f64; 2], ccw: bool) -> Edge {
    let c = xy_pt_mm(center);
    let p = xy_pt_mm(start);
    let q = xy_pt_mm(end);
    let r = c.distance(&p);
    let normal = if ccw {
        Direction3::new(0.0, 0.0, 1.0).unwrap()
    } else {
        Direction3::new(0.0, 0.0, -1.0).unwrap()
    };
    let xdir = Direction3::new(p.x() - c.x(), p.y() - c.y(), 0.0).unwrap();
    let ax2 = Axis2::with_x_direction(c, normal, xdir).unwrap();
    let circ = Circle3::new(ax2, r).unwrap();
    // Compute sweep angle from start to end in the circle's local frame.
    let ux = xdir.x();
    let uy = xdir.y();
    let (vx, vy) = if ccw { (-uy, ux) } else { (uy, -ux) };
    let dx = q.x() - c.x();
    let dy = q.y() - c.y();
    let mut ang = martensite_cmath::atan2(dx * vx + dy * vy, dx * ux + dy * uy);
    if ang <= 0.0 {
        ang += std::f64::consts::TAU;
    }
    BRepBuilderAPIMakeEdge::from_circ_params(circ, 0.0, ang)
        .unwrap()
        .edge()
        .unwrap()
        .clone()
}

/// Issue #668: 0.1 mm (0.01 cm) fillet on 10 closed circular edges of a revolved dish
/// (`scodellino.SLDPRT`) must keep seam-vertex tolerances well within budget (`<= 0.000137 cm`).
#[test]
fn issue_668_revolved_dish_ten_circular_edges_tolerance() {
    let mut wire_builder = BRepBuilderAPIMakeWire::new();
    let edges = [
        line_edge_mm([3.301_507_323_5, -6.4], [4.43, 0.0]),
        line_edge_mm([4.43, 0.0], [4.5, 0.0]),
        line_edge_mm([4.5, 0.0], [4.5, 2.75]),
        line_edge_mm([4.5, 2.75], [6.5, 2.75]),
        line_edge_mm([6.5, 2.75], [6.5, 1.95]),
        arc_edge_mm(
            [7.0, 1.95],
            [6.5, 1.95],
            [7.093_536_807_5, 1.458_827_051_2],
            true,
        ),
        line_edge_mm(
            [7.093_536_807_5, 1.458_827_051_2],
            [8.251_705_54, 1.679_383_590_5],
        ),
        arc_edge_mm(
            [9.0, -2.25],
            [8.251_705_54, 1.679_383_590_5],
            [11.162_221_585_1, 1.115_233_694_3],
            false,
        ),
        line_edge_mm(
            [11.162_221_585_1, 1.115_233_694_3],
            [12.229_722_301_9, 0.429_345_788_2],
        ),
        arc_edge_mm(
            [12.5, 0.85],
            [12.229_722_301_9, 0.429_345_788_2],
            [12.5, 0.35],
            true,
        ),
        line_edge_mm([12.5, 0.35], [13.5, 0.35]),
        line_edge_mm([13.5, 0.35], [13.5, -0.85]),
        line_edge_mm([13.5, -0.85], [9.3, -0.85]),
        line_edge_mm([9.3, -0.85], [9.3, -2.05]),
        line_edge_mm([9.3, -2.05], [6.3, -2.05]),
        line_edge_mm([6.3, -2.05], [6.3, -3.25]),
        line_edge_mm([6.3, -3.25], [4.801_507_323_5, -6.4]),
        line_edge_mm([4.801_507_323_5, -6.4], [3.301_507_323_5, -6.4]),
    ];
    for e in &edges {
        wire_builder.add_edge(e).unwrap();
    }
    let wire = wire_builder.wire().unwrap().clone();
    let prof = BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let ax = Axis1::new(
        Point3::new(0.0, 0.0, 0.0),
        Direction3::new(0.0, 1.0, 0.0).unwrap(),
    );
    let dish = BRepPrimAPIMakeRevol::new(prof.as_ref(), ax, std::f64::consts::TAU, false)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    let targets_y_r_mm: &[(f64, f64)] = &[
        (0.35, 13.5),
        (-0.85, 13.5),
        (2.75, 6.5),
        (2.75, 4.5),
        (-0.85, 9.3),
        (-2.05, 9.3),
        (-2.05, 6.3),
        (-3.25, 6.3),
        (-6.4, 4.801_507_323_5),
        (-6.4, 3.301_507_323_5),
    ];

    let mut selected = Vec::new();
    let mut ex = Explorer::new(&dish, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        if let Ok((curve, f, l)) = BRepTool::curve(&e)
            && let Some(c) = curve.get()
            && let Ok(p0) = c.value(f)
            && let Ok(pm) = c.value(0.5 * (f + l))
        {
            let y0 = p0.y() * 10.0;
            let ym = pm.y() * 10.0;
            let r0 = martensite_cmath::hypot(p0.x(), p0.z()) * 10.0;
            let rm = martensite_cmath::hypot(pm.x(), pm.z()) * 10.0;
            if (y0 - ym).abs() < 0.05
                && (r0 - rm).abs() < 0.05
                && targets_y_r_mm
                    .iter()
                    .any(|&(ty, tr)| (y0 - ty).abs() < 0.05 && (r0 - tr).abs() < 0.05)
                && !selected.iter().any(|prev: &Edge| prev.is_same(&e))
            {
                selected.push(e);
            }
        }
        ex.next().unwrap();
    }
    assert_eq!(selected.len(), 10, "expected 10 circular dish edges");

    let mut mk = BRepFilletAPIMakeFillet::new(&dish, FilletShape::Rational).unwrap();
    for e in &selected {
        mk.add_with_radius(0.01, e).unwrap();
    }
    mk.build(&ProgressRange::default()).unwrap();
    assert!(mk.is_done(), "10-edge dish fillet must succeed");
    assert_eq!(mk.nb_faulty_contours(), 0);
    assert_eq!(mk.nb_faulty_vertices(), 0);
    let res = mk.shape().unwrap().clone();
    assert!(is_valid(&res), "dish fillet result must be BRepCheck-valid");

    let (mv, me, mf) = max_tolerances(&res);
    let vol = volume_of(&res);
    let sw_vol = 1.659_672_628_997_838_5;
    let rel_err = (vol - sw_vol).abs() / sw_vol;
    assert!(
        mv <= 0.000_137,
        "dish fillet vertex tolerance {mv:.6e} cm exceeds 0.000137 cm (e={me:.6e}, f={mf:.6e})"
    );
    assert!(
        rel_err < 1e-3,
        "dish fillet volume {vol:.6} vs SW {sw_vol:.6} (rel_err={rel_err:.6})"
    );
}

fn nearest_edge_to(s: &Shape, target: Point3) -> (f64, Edge) {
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
    best.expect("expected at least one edge")
}

/// Issue #669: R100 mm (10.0 cm) connecting-rod fillet (`Raccordo1`) on the 3 mm edge where the
/// curved -4°-tapered rib (`Estrusione6`, X=0.625) meets the 60°-drafted boss flank (`Sformo1`,
/// rising to X=0.970) sharing the outer -4° cone.
#[test]
fn issue_669_raccordo1_connecting_rod_limiting_vertex() {
    let cy = 8.002_770_1;
    let cz = -7.364_478_9;
    let t4 = martensite_cmath::tan(4.0_f64.to_radians());
    let r_out_0 = 6.657_45;
    let r_in_0 = 7.057_45;
    let ax = Axis1::new(
        Point3::new(0.0, cy, cz),
        Direction3::new(-1.0, 0.0, 0.0).unwrap(),
    );

    // Curved -4°-tapered rib (`Estrusione6`): X in [0, 0.625], revolved 0°..55° around ax.
    let mut rib_poly = BRepBuilderAPIMakePolygon::new();
    for p in [
        Point3::new(0.0, cy - r_out_0, cz),
        Point3::new(0.625, cy - (r_out_0 + 0.625 * t4), cz),
        Point3::new(0.625, cy - (r_in_0 - 0.625 * t4), cz),
        Point3::new(0.0, cy - r_in_0, cz),
    ] {
        rib_poly.add_point(p).unwrap();
    }
    rib_poly.close().unwrap();
    let rib_face = BRepBuilderAPIMakeFace::from_wire(&rib_poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let rib = BRepPrimAPIMakeRevol::new(rib_face.as_ref(), ax, 55.0_f64.to_radians(), false)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    // Big-end boss (`Estrusione3`): X in [0, 0.970], same outer -4° cone, cut by the 60° drafted flank.
    let mut boss_poly = BRepBuilderAPIMakePolygon::new();
    for p in [
        Point3::new(0.0, cy - r_out_0, cz),
        Point3::new(0.970, cy - (r_out_0 + 0.970 * t4), cz),
        Point3::new(0.970, cy - 8.5, cz),
        Point3::new(0.0, cy - 8.5, cz),
    ] {
        boss_poly.add_point(p).unwrap();
    }
    boss_poly.close().unwrap();
    let boss_face = BRepBuilderAPIMakeFace::from_wire(&boss_poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let boss_raw = BRepPrimAPIMakeRevol::new(boss_face.as_ref(), ax, 55.0_f64.to_radians(), false)
        .unwrap()
        .shape()
        .unwrap()
        .clone();

    // Half-space box to cut the 60° drafted flank through (0.625, 2.51, -3.25915).
    let s60 = martensite_cmath::sin(60.0_f64.to_radians());
    let c60 = martensite_cmath::cos(60.0_f64.to_radians());
    let inv_s2 = std::f64::consts::FRAC_1_SQRT_2;
    let n = Direction3::new(s60, -c60 * inv_s2, -c60 * inv_s2).unwrap();
    let p0 = Point3::new(0.625, 2.51, -3.259_15);
    let cut_pl = Plane3::new(p0, n).unwrap();
    let cut_face = BRepBuilderAPIMakeFace::from_plane_bounds(cut_pl, (-10.0, 10.0, -10.0, 10.0))
        .unwrap()
        .face()
        .unwrap()
        .clone();
    let cut_box = BRepPrimAPIMakePrism::new(
        cut_face.as_ref(),
        Vector3::new(n.x() * 10.0, n.y() * 10.0, n.z() * 10.0),
        false,
        true,
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone();
    let boss = BRepAlgoAPICut::from_shapes(&boss_raw, &cut_box)
        .unwrap()
        .shape()
        .clone();

    // Web slab (`Estrusione1` / `Estrusione2`): X in [0, 0.40].
    let web =
        BRepPrimAPIMakeBox::from_points(Point3::new(0.0, -0.5, -8.5), Point3::new(0.40, 4.5, -1.5))
            .unwrap()
            .shape()
            .unwrap()
            .clone();

    let fused1 = BRepAlgoAPIFuse::from_shapes(&rib, &boss)
        .unwrap()
        .shape()
        .clone();
    let fused2 = BRepAlgoAPIFuse::from_shapes(&fused1, &web)
        .unwrap()
        .shape()
        .clone();
    let unify = martensite_tkshhealing::shape_upgrade::ShapeUpgradeUnifySameDomain::new(
        &fused2, true, true, false,
    );
    unify.build().unwrap();
    let body = unify.shape();

    let (dist, edge) = nearest_edge_to(&body, p0);
    assert!(
        dist < 0.05,
        "expected target edge near {p0:?}, got dist={dist}"
    );

    let mut mk = BRepFilletAPIMakeFillet::new(&body, FilletShape::Rational).unwrap();
    mk.add_with_radius(10.0, &edge).unwrap();
    mk.build(&ProgressRange::default()).unwrap();
    assert!(mk.is_done(), "Raccordo1 R=10cm fillet must succeed");
    assert_eq!(mk.nb_faulty_contours(), 0);
    assert_eq!(mk.nb_faulty_vertices(), 0);
    let res = mk.shape().unwrap().clone();
    assert!(is_valid(&res), "Raccordo1 result must be BRepCheck-valid");

    let base_vol = volume_of(&body);
    let new_vol = volume_of(&res);
    let delta = new_vol - base_vol;
    assert!(
        delta > 0.01 && delta < 0.1,
        "concave R=10cm fillet should add material smoothly, got delta={delta:.6} cm^3"
    );
    let (mv, me, mf) = max_tolerances(&res);
    assert!(
        mv < 0.02 && me < 0.01 && mf < 1.0e-3,
        "Raccordo1 tolerances too large: (v={mv:.6e}, e={me:.6e}, f={mf:.6e})"
    );
}
