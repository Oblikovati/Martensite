//! Regression tests for #699: nearly-flat sharp ridges (seed-edge G1 angular tolerance)
//! and convex fillets meeting a sharp concave pivot (analytic horn torus and non-circular
//! constrained-filling routing).
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{self, Edge, Face, Shape, Vertex};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::blend_func::{ConicRho, SectionLaw};
use martensite_tkfillet::brep_fillet_api::{BRepFilletAPILocalOperation, BRepFilletAPIMakeFillet};
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakePrism;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon, BRepBuilderAPIMakeShape,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

const ROOF_HALF_WIDTH: f64 = 4.0;
const ROOF_WALL_HEIGHT: f64 = 5.0;
const ROOF_LENGTH: f64 = 6.0;
const L_PRISM_HEIGHT: f64 = 5.0;

fn prism_from_polygon(points: &[(f64, f64)], height: f64) -> Shape {
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for &(x, y) in points {
        poly.add_point(Point3::new(x, y, 0.0)).unwrap();
    }
    poly.close().unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&poly.wire().unwrap(), true)
        .unwrap()
        .face()
        .unwrap();
    BRepPrimAPIMakePrism::new(
        &face.into_shape(),
        Vector3::new(0.0, 0.0, height),
        false,
        true,
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone()
}

fn roof_prism_and_ridge(half_tilt_deg: f64) -> (Shape, Edge) {
    let ridge_y =
        ROOF_WALL_HEIGHT + ROOF_HALF_WIDTH * martensite_cmath::tan(half_tilt_deg.to_radians());
    let prism = prism_from_polygon(
        &[
            (0.0, 0.0),
            (2.0 * ROOF_HALF_WIDTH, 0.0),
            (2.0 * ROOF_HALF_WIDTH, ROOF_WALL_HEIGHT),
            (ROOF_HALF_WIDTH, ridge_y),
            (0.0, ROOF_WALL_HEIGHT),
        ],
        ROOF_LENGTH,
    );
    let ridges: Vec<Edge> = unique_edges(&prism)
        .into_iter()
        .filter(|e| is_vertical_edge_at(e, ROOF_HALF_WIDTH, ridge_y))
        .collect();
    assert_eq!(ridges.len(), 1, "expected exactly one roof ridge edge");
    (prism, ridges.into_iter().next().unwrap())
}

fn roof_ridge_closed_form(half_tilt_deg: f64, radius: f64) -> (f64, f64) {
    let alpha = half_tilt_deg.to_radians();
    let tan_a = martensite_cmath::tan(alpha);
    let cos_a = martensite_cmath::cos(alpha);
    let base_area =
        2.0 * ROOF_HALF_WIDTH * ROOF_WALL_HEIGHT + ROOF_HALF_WIDTH * ROOF_HALF_WIDTH * tan_a;
    let base_perim = 2.0 * ROOF_HALF_WIDTH + 2.0 * ROOF_WALL_HEIGHT + 2.0 * ROOF_HALF_WIDTH / cos_a;
    let fillet_delta_area = radius * radius * (tan_a - alpha);
    let fillet_delta_perim = 2.0 * radius * (tan_a - alpha);
    let area_section = base_area - fillet_delta_area;
    let volume = area_section * ROOF_LENGTH;
    let surface_area = 2.0 * area_section + (base_perim - fillet_delta_perim) * ROOF_LENGTH;
    (volume, surface_area)
}

fn l_prism_shape() -> Shape {
    prism_from_polygon(
        &[
            (0.0, 0.0),
            (9.0, 0.0),
            (9.0, 3.0),
            (3.0, 3.0),
            (3.0, 7.0),
            (0.0, 7.0),
        ],
        L_PRISM_HEIGHT,
    )
}

fn l_prism_closed_form(radius: f64) -> (f64, f64) {
    let (a0, p0, h, r) = (39.0, 32.0, L_PRISM_HEIGHT, radius);
    let straight_len = 2.0 * (p0 - 10.0 * r) + 5.0 * (h - 2.0 * r);
    let vol_edges = straight_len * (1.0 - FRAC_PI_4) * r * r;
    let vol_convex_corners = 10.0 * (1.0 - PI / 6.0) * r * r * r;
    let vol_horn_corners = 2.0 * FRAC_PI_4 * (5.0 / 3.0 - FRAC_PI_2) * r * r * r;
    let volume = a0 * h - vol_edges - vol_convex_corners - vol_horn_corners;
    let flat_top = a0 - (p0 - 10.0 * r) * r - 5.0 * r * r - FRAC_PI_4 * r * r;
    let flat_sides = (p0 - 10.0 * r) * (h - 2.0 * r);
    let area_cyls = straight_len * FRAC_PI_2 * r;
    let area_spheres = 10.0 * FRAC_PI_2 * r * r;
    let area_horns = 2.0 * FRAC_PI_2 * (FRAC_PI_2 - 1.0) * r * r;
    let surface_area = 2.0 * flat_top + flat_sides + area_cyls + area_spheres + area_horns;
    (volume, surface_area)
}

fn unique_edges(shape: &Shape) -> Vec<Edge> {
    let mut map = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(shape, ShapeEnum::Edge, &mut map).unwrap();
    (1..=map.extent())
        .map(|i| topods::edge(map.find_key(i).unwrap()).unwrap())
        .collect()
}

fn unique_faces(shape: &Shape) -> Vec<Face> {
    let mut map = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(shape, ShapeEnum::Face, &mut map).unwrap();
    (1..=map.extent())
        .map(|i| topods::face(map.find_key(i).unwrap()).unwrap())
        .collect()
}

fn unique_vertices(shape: &Shape) -> Vec<Vertex> {
    let mut map = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(shape, ShapeEnum::Vertex, &mut map).unwrap();
    (1..=map.extent())
        .map(|i| topods::vertex(map.find_key(i).unwrap()).unwrap())
        .collect()
}

fn edge_endpoints(edge: &Edge) -> (Point3, Point3) {
    let (v1, v2) = topexp::vertices(edge, false);
    (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap())
}

fn is_vertical_edge_at(edge: &Edge, x: f64, y: f64) -> bool {
    let (p1, p2) = edge_endpoints(edge);
    (p1.x() - x).abs() < 1.0e-6
        && (p2.x() - x).abs() < 1.0e-6
        && (p1.y() - y).abs() < 1.0e-6
        && (p2.y() - y).abs() < 1.0e-6
}

fn is_concave_pivot_top_edge(edge: &Edge) -> bool {
    let (p1, p2) = edge_endpoints(edge);
    let on_top =
        (p1.z() - L_PRISM_HEIGHT).abs() < 1.0e-6 && (p2.z() - L_PRISM_HEIGHT).abs() < 1.0e-6;
    let touches_pivot = ((p1.x() - 3.0).abs() < 1.0e-6 && (p1.y() - 3.0).abs() < 1.0e-6)
        || ((p2.x() - 3.0).abs() < 1.0e-6 && (p2.y() - 3.0).abs() < 1.0e-6);
    on_top && touches_pivot
}

fn vertex_at(shape: &Shape, x: f64, y: f64, z: f64) -> Vertex {
    let matches: Vec<Vertex> = unique_vertices(shape)
        .into_iter()
        .filter(|v| {
            let p = BRepTool::pnt(v).unwrap();
            (p.x() - x).abs() < 1.0e-6 && (p.y() - y).abs() < 1.0e-6 && (p.z() - z).abs() < 1.0e-6
        })
        .collect();
    assert_eq!(matches.len(), 1, "expected one vertex at ({x}, {y}, {z})");
    matches.into_iter().next().unwrap()
}

fn volume_and_area_eps(shape: &Shape, eps: f64) -> (f64, f64) {
    let mut vprops = GProps::new();
    let verr = BRepGProp::volume_properties_eps(shape, &mut vprops, eps, false, false).unwrap();
    let mut sprops = GProps::new();
    let serr = BRepGProp::surface_properties_eps(shape, &mut sprops, eps, false).unwrap();
    assert!(
        verr.is_finite() && verr <= eps * 100.0,
        "volume error {verr:.3e}"
    );
    assert!(
        serr.is_finite() && serr <= eps * 100.0,
        "area error {serr:.3e}"
    );
    (vprops.mass(), sprops.mass())
}

fn assert_entity_tolerances_and_trims(shape: &Shape, max_tol: f64) {
    let valid = BRepCheckAnalyzer::new(shape, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap();
    assert!(valid, "filleted solid must pass BRepCheckAnalyzer");
    for face in unique_faces(shape) {
        let ftol = BRepTool::face_tolerance(&face).unwrap();
        assert!(ftol <= max_tol, "face tolerance {ftol:.3e} > {max_tol:.3e}");
        assert_face_edge_trims(&face, max_tol);
    }
    for vtx in unique_vertices(shape) {
        let vtol = BRepTool::vertex_tolerance(&vtx).unwrap();
        assert!(
            vtol <= max_tol,
            "vertex tolerance {vtol:.3e} > {max_tol:.3e}"
        );
    }
}

fn assert_face_edge_trims(face: &Face, max_tol: f64) {
    for edge in unique_edges(face.as_ref()) {
        let etol = BRepTool::edge_tolerance(&edge).unwrap();
        assert!(etol <= max_tol, "edge tolerance {etol:.3e} > {max_tol:.3e}");
        let pc = BRepTool::curve_on_face(&edge, face).unwrap();
        assert!(
            !pc.pcurve.is_null() && pc.last > pc.first,
            "invalid face trim pcurve"
        );
        if !BRepTool::degenerated(&edge).unwrap() {
            let (first, last) = BRepTool::range(&edge).unwrap();
            assert!(last > first, "non-degenerated edge has empty 3D range");
        }
    }
}

fn assert_closed_form_match(shape: &Shape, (expected_vol, expected_area): (f64, f64)) {
    let (vol, area) = volume_and_area_eps(shape, 1.0e-7);
    let rel_vol = (vol - expected_vol).abs() / expected_vol;
    let rel_area = (area - expected_area).abs() / expected_area;
    assert!(
        rel_vol < 1.0e-6,
        "volume {vol} diverged from closed-form {expected_vol} (rel={rel_vol:.3e})"
    );
    assert!(
        rel_area < 1.0e-6,
        "area {area} diverged from closed-form {expected_area} (rel={rel_area:.3e})"
    );
}

fn assert_generated_cylindrical_ridge(
    maker: &mut BRepFilletAPIMakeFillet,
    ridge: &Edge,
    radius: f64,
) {
    let generated: Vec<Shape> = maker
        .generated(ridge.as_ref())
        .unwrap()
        .iter()
        .cloned()
        .collect();
    assert_eq!(
        generated.len(),
        1,
        "ridge edge must generate one fillet face"
    );
    let face = topods::face(&generated[0]).unwrap();
    let surf = BRepAdaptorSurface::with_face(&face, true).unwrap();
    assert_eq!(surf.get_type().unwrap(), SurfaceType::Cylinder);
    let got_r = surf.cylinder().unwrap().radius();
    assert!(
        (got_r - radius).abs() < 1.0e-6,
        "cylinder radius {got_r} != {radius}"
    );
}

fn assert_generated_horn_torus(maker: &mut BRepFilletAPIMakeFillet, vertex: &Vertex, radius: f64) {
    let generated: Vec<Shape> = maker
        .generated(vertex.as_ref())
        .unwrap()
        .iter()
        .cloned()
        .collect();
    assert_eq!(
        generated.len(),
        1,
        "concave pivot vertex must generate one horn torus"
    );
    let face = topods::face(&generated[0]).unwrap();
    let surf = BRepAdaptorSurface::with_face(&face, true).unwrap();
    assert_eq!(surf.get_type().unwrap(), SurfaceType::Torus);
    let torus = surf.torus().unwrap();
    assert!((torus.major_radius() - radius).abs() < 1.0e-6);
    assert!((torus.minor_radius() - radius).abs() < 1.0e-6);
}

#[test]
fn nearly_flat_ridge_179_deg_fillets_accurately() {
    let (prism, ridge) = roof_prism_and_ridge(0.5);
    let mut maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    maker.add_with_radius(180.0, &ridge).unwrap();
    maker.build(&ProgressRange::default()).unwrap();
    assert!(maker.is_done(), "179.0 deg roof ridge fillet must succeed");
    let out = maker.shape().unwrap().clone();
    assert_entity_tolerances_and_trims(&out, 1.0e-3);
    assert_generated_cylindrical_ridge(&mut maker, &ridge, 180.0);
    assert_closed_form_match(&out, roof_ridge_closed_form(0.5, 180.0));
}

#[test]
fn nearly_flat_ridge_179_5_deg_fillets_accurately() {
    let (prism, ridge) = roof_prism_and_ridge(0.25);
    let mut maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    maker.add_with_radius(180.0, &ridge).unwrap();
    maker.build(&ProgressRange::default()).unwrap();
    assert!(maker.is_done(), "179.5 deg roof ridge fillet must succeed");
    let out = maker.shape().unwrap().clone();
    assert_entity_tolerances_and_trims(&out, 1.0e-3);
    assert_generated_cylindrical_ridge(&mut maker, &ridge, 180.0);
    assert_closed_form_match(&out, roof_ridge_closed_form(0.25, 180.0));
}

#[test]
fn tangent_ridge_below_angular_tolerance_is_skipped() {
    let (prism, ridge) = roof_prism_and_ridge(0.025);
    let mut default_maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    default_maker.add_with_radius(6000.0, &ridge).unwrap();
    assert_eq!(
        default_maker.nb_contours(),
        0,
        "179.95 deg ridge must be skipped by default"
    );

    let mut tight_maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    tight_maker.set_params(1.0e-4, 1.0e-5, 1.0e-6, 1.0e-5, 1.0e-6, 1.0e-4);
    tight_maker.add_with_radius(6000.0, &ridge).unwrap();
    assert_eq!(
        tight_maker.nb_contours(),
        1,
        "tightened angular tolerance must accept 179.95 deg"
    );
    tight_maker.build(&ProgressRange::default()).unwrap();
    assert!(
        tight_maker.is_done(),
        "tightened 179.95 deg roof ridge fillet must succeed"
    );
    let out = tight_maker.shape().unwrap().clone();
    assert_entity_tolerances_and_trims(&out, 1.0e-3);
    assert_generated_cylindrical_ridge(&mut tight_maker, &ridge, 6000.0);
    assert_closed_form_match(&out, roof_ridge_closed_form(0.025, 6000.0));
}

#[test]
fn l_prism_convex_edges_builds_horn_torus_with_exact_volume_area_and_history() {
    let prism = l_prism_shape();
    let convex_edges: Vec<Edge> = unique_edges(&prism)
        .into_iter()
        .filter(|edge| !is_vertical_edge_at(edge, 3.0, 3.0))
        .collect();
    assert_eq!(convex_edges.len(), 17, "expected 17 convex L-prism edges");
    let mut maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Rational).unwrap();
    for edge in &convex_edges {
        maker.add_with_radius(1.0, edge).unwrap();
    }
    maker.build(&ProgressRange::default()).unwrap();
    assert!(maker.is_done(), "L-prism convex-edge fillet must succeed");
    let out = maker.shape().unwrap().clone();
    assert_entity_tolerances_and_trims(&out, 1.0e-3);
    assert_generated_horn_torus(
        &mut maker,
        &vertex_at(&prism, 3.0, 3.0, L_PRISM_HEIGHT),
        1.0,
    );
    assert_generated_horn_torus(&mut maker, &vertex_at(&prism, 3.0, 3.0, 0.0), 1.0);
    assert_closed_form_match(&out, l_prism_closed_form(1.0));
}

#[test]
fn l_prism_conic_convex_edges_does_not_miter_at_concave_pivot() {
    let prism = l_prism_shape();
    let pivot_edges: Vec<Edge> = unique_edges(&prism)
        .into_iter()
        .filter(is_concave_pivot_top_edge)
        .collect();
    assert_eq!(
        pivot_edges.len(),
        2,
        "expected two top convex edges at concave pivot"
    );
    let mut maker = BRepFilletAPIMakeFillet::new(&prism, FilletShape::Polynomial).unwrap();
    for edge in &pivot_edges {
        maker.add_with_radius(1.0, edge).unwrap();
    }
    for ic in 1..=maker.nb_contours() {
        maker
            .set_section_law(SectionLaw::Conic(ConicRho::new(0.5).unwrap()), ic)
            .unwrap();
    }
    maker.build(&ProgressRange::default()).unwrap();
    assert!(
        maker.is_done(),
        "conic convex edges at concave pivot must succeed"
    );
    assert_conic_filled_corner(&mut maker, &prism);
}

fn assert_conic_filled_corner(maker: &mut BRepFilletAPIMakeFillet, prism: &Shape) {
    let out = maker.shape().unwrap().clone();
    assert_entity_tolerances_and_trims(&out, 1.0e-2);
    let pivot_vtx = vertex_at(prism, 3.0, 3.0, L_PRISM_HEIGHT);
    let generated: Vec<Shape> = maker
        .generated(pivot_vtx.as_ref())
        .unwrap()
        .iter()
        .cloned()
        .collect();
    assert_eq!(
        generated.len(),
        1,
        "concave pivot must generate a filled corner patch, not miter"
    );
    let corner_surf =
        BRepAdaptorSurface::with_face(&topods::face(&generated[0]).unwrap(), true).unwrap();
    assert_eq!(corner_surf.get_type().unwrap(), SurfaceType::BSplineSurface);
    let types: Vec<SurfaceType> = unique_faces(&out)
        .into_iter()
        .map(|f| {
            BRepAdaptorSurface::with_face(&f, true)
                .unwrap()
                .get_type()
                .unwrap()
        })
        .collect();
    assert!(
        !types.contains(&SurfaceType::Torus),
        "conic law must not emit circular horn torus"
    );
    assert_eq!(
        types.iter().filter(|&&t| t != SurfaceType::Plane).count(),
        3
    );
    let (vol, _) = volume_and_area_eps(&out, 1.0e-6);
    let straight_limit = 39.0 * L_PRISM_HEIGHT - 10.0 / 6.0;
    assert!(
        vol < straight_limit && vol > straight_limit - 0.25,
        "unexpected conic volume {vol}"
    );
}
