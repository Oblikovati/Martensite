//! Owned regression tests for #699 Slice 3: convex polyhedron exact morphological
//! rounding `(P ⊖ B_R) ⊕ B_R` conditioned fast path, exact inradius decline, history
//! queries, `simulate()` before `build()`, and non-circular law bypass.
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::{self, Explorer};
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
use martensite_tkmath::gp::Point3;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeSolid, BRepBuilderAPISewing,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use martensite_tktopalgo::brep_lib;
use std::f64::consts::PI;

struct FaceCounts {
    planes: usize,
    cylinders: usize,
    spheres: usize,
}

fn polyhedron_solid(vertices: &[[f64; 3]], faces: &[&[usize]]) -> Shape {
    let mut sewing = BRepBuilderAPISewing::new(1.0e-6, true, true, true, false);
    for loop_ids in faces {
        sewing.add(&polygon_face(vertices, loop_ids)).unwrap();
    }
    sewing.perform(&ProgressRange::default()).unwrap();
    let shell = topods::shell(sewing.sewed_shape()).unwrap();
    let mut solid = BRepBuilderAPIMakeSolid::from_shell(&shell)
        .unwrap()
        .solid()
        .unwrap();
    brep_lib::orient_closed_solid(&mut solid).unwrap();
    let shape = solid.into_shape();
    assert!(
        BRepCheckAnalyzer::new(&shape, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    );
    shape
}

fn polygon_face(vertices: &[[f64; 3]], loop_ids: &[usize]) -> Face {
    let mut poly = BRepBuilderAPIMakePolygon::new();
    for &vi in loop_ids {
        let [x, y, z] = vertices[vi];
        poly.add_point(Point3::new(x, y, z)).unwrap();
    }
    poly.close().unwrap();
    let wire = poly.wire().unwrap();
    BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap()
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

fn build_all_edges(shape: &Shape, radius: f64) -> BRepFilletAPIMakeFillet {
    let mut api = BRepFilletAPIMakeFillet::new(shape, FilletShape::Rational).unwrap();
    for edge in &unique_edges(shape) {
        api.add_with_radius(radius, edge).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "MakeFillet must succeed");
    assert_eq!(api.nb_faulty_contours(), 0);
    assert_eq!(api.nb_faulty_vertices(), 0);
    assert!(!api.has_result());
    api
}

fn volume_and_area(shape: &Shape) -> (f64, f64) {
    let mut vp = GProps::new();
    BRepGProp::volume_properties_eps(shape, &mut vp, 1.0e-8, false, false).unwrap();
    let mut sp = GProps::new();
    BRepGProp::surface_properties_eps(shape, &mut sp, 1.0e-8, false).unwrap();
    (vp.mass(), sp.mass())
}

fn inspect_faces(shape: &Shape, expected_radius: f64) -> FaceCounts {
    let mut counts = FaceCounts {
        planes: 0,
        cylinders: 0,
        spheres: 0,
    };
    let mut ex = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let face = topods::face(ex.current()).unwrap();
        let surf = BRepAdaptorSurface::with_face(&face, false).unwrap();
        match surf.get_type().unwrap() {
            SurfaceType::Plane => counts.planes += 1,
            SurfaceType::Cylinder => {
                assert!((surf.cylinder().unwrap().radius() - expected_radius).abs() < 1.0e-9);
                counts.cylinders += 1;
            }
            SurfaceType::Sphere => {
                assert!((surf.sphere().unwrap().radius() - expected_radius).abs() < 1.0e-9);
                counts.spheres += 1;
            }
            other => panic!("unexpected face surface type {other:?}"),
        }
        ex.next().unwrap();
    }
    counts
}

fn assert_tolerances_bounded(name: &str, shape: &Shape, cap: f64) {
    for kind in [ShapeEnum::Vertex, ShapeEnum::Edge, ShapeEnum::Face] {
        let tol = BRepTool::max_tolerance(shape, kind).unwrap();
        assert!(
            tol <= cap,
            "{name}: {kind:?} max tolerance {tol:.3e} > {cap:.3e}"
        );
    }
}

fn assert_rounded_polyhedron(
    name: &str,
    api: &BRepFilletAPIMakeFillet,
    radius: f64,
    (expected_vol, expected_area): (f64, f64),
    (planes, cylinders, spheres): (usize, usize, usize),
) {
    let result = api.builder_of_fillets().builder_base().shape().unwrap();
    assert_eq!(result.shape_type().unwrap(), ShapeEnum::Compound);
    assert!(
        BRepCheckAnalyzer::new(&result, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    );
    let (vol, area) = volume_and_area(&result);
    assert!(
        (vol - expected_vol).abs() / expected_vol < 1.0e-6,
        "{name}: vol {vol} vs {expected_vol}"
    );
    assert!(
        (area - expected_area).abs() / expected_area < 1.0e-6,
        "{name}: area {area} vs {expected_area}"
    );
    let counts = inspect_faces(&result, radius);
    assert_eq!(
        (counts.planes, counts.cylinders, counts.spheres),
        (planes, cylinders, spheres)
    );
    assert_eq!(api.nb_surfaces() as usize, cylinders + spheres);
    assert_tolerances_bounded(name, &result, 1.0e-4);
}

fn assert_face_history(
    api: &mut BRepFilletAPIMakeFillet,
    solid: &Shape,
    expected_surviving: usize,
    expected_deleted: usize,
) {
    let (mut surviving, mut deleted) = (0usize, 0usize);
    for face in &unique_faces(solid) {
        let is_del = api.is_deleted(face.as_ref()).unwrap();
        let mods = api.modified(face.as_ref()).unwrap().len();
        if is_del {
            assert_eq!(mods, 0);
            deleted += 1;
        } else {
            assert_eq!(mods, 1);
            surviving += 1;
        }
    }
    assert_eq!((surviving, deleted), (expected_surviving, expected_deleted));
}

fn assert_intact_edge_vertex_history(api: &mut BRepFilletAPIMakeFillet, solid: &Shape) {
    for edge in &unique_edges(solid) {
        assert_eq!(api.generated(edge.as_ref()).unwrap().len(), 1);
    }
    for vertex in &unique_vertices(solid) {
        assert_eq!(api.generated(vertex.as_ref()).unwrap().len(), 1);
    }
}

/// Exact Steiner formula for an axis-aligned rectangular core `(a, b, c)` expanded by `r`.
fn box_core_steiner(a: f64, b: f64, c: f64, r: f64) -> (f64, f64) {
    let v_q = a * b * c;
    let a_q = 2.0 * (a * b + b * c + c * a);
    let s_edge = 4.0 * (a + b + c) * (0.5 * PI);
    let vol =
        v_q + a_q * r + 0.5 * s_edge * r * r + (4.0 / 3.0) * PI * martensite_cmath::powi(r, 3);
    let area = a_q + s_edge * r + 4.0 * PI * r * r;
    (vol, area)
}

/// Exact Steiner formula for a regular octahedron of circumradius `s` rounded by `r`.
fn octahedron_steiner(s: f64, r: f64) -> (f64, f64) {
    let s3 = 3.0_f64.sqrt();
    let s_q = (1.0 - r * s3 / s) * s;
    let l_q = s_q * 2.0_f64.sqrt();
    let v_q = (4.0 / 3.0) * martensite_cmath::powi(s_q, 3);
    let a_q = 4.0 * s3 * s_q * s_q;
    let s_edge = 12.0 * l_q * martensite_cmath::acos(1.0 / 3.0);
    let vol =
        v_q + a_q * r + 0.5 * s_edge * r * r + (4.0 / 3.0) * PI * martensite_cmath::powi(r, 3);
    let area = a_q + s_edge * r + 4.0 * PI * r * r;
    (vol, area)
}

/// Exact Steiner formula for a rectangular pyramid (`2*hx x 2*hy`, height `h`) rounded by `r`.
fn rect_pyramid_steiner(hx: f64, hy: f64, h: f64, r: f64) -> (f64, f64) {
    let (sx, sy) = (
        martensite_cmath::hypot(h, hx),
        martensite_cmath::hypot(h, hy),
    );
    let zy = h - r * sy / hy;
    let height = zy - r;
    let bx = (h * hx - r * sx - hx * r) / h;
    let by = (h * hy - r * sy - hy * r) / h;
    let rx = (h * hx - r * sx - hx * zy) / h;
    let v_q = (2.0 * height * by / 3.0) * (2.0 * bx + rx);
    let a_q = 4.0 * bx * by + 2.0 * by * height * sx / h + 2.0 * (bx + rx) * height * sy / h;
    let l_hip = ((bx - rx) * (bx - rx) + by * by + height * height).sqrt();
    let s_edge = 4.0 * bx * martensite_cmath::acos(-hy / sy)
        + 4.0 * by * martensite_cmath::acos(-hx / sx)
        + 2.0 * rx * martensite_cmath::acos((hy * hy - h * h) / (sy * sy))
        + 4.0 * l_hip * martensite_cmath::acos((hx * hy) / (sx * sy));
    let vol =
        v_q + a_q * r + 0.5 * s_edge * r * r + (4.0 / 3.0) * PI * martensite_cmath::powi(r, 3);
    let area = a_q + s_edge * r + 4.0 * PI * r * r;
    (vol, area)
}

fn octahedron_solid() -> Shape {
    let verts = [
        [10.0, 0.0, 0.0],
        [-10.0, 0.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, -10.0, 0.0],
        [0.0, 0.0, 10.0],
        [0.0, 0.0, -10.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 2, 4],
        &[2, 1, 4],
        &[1, 3, 4],
        &[3, 0, 4],
        &[2, 0, 5],
        &[1, 2, 5],
        &[3, 1, 5],
        &[0, 3, 5],
    ];
    polyhedron_solid(&verts, faces)
}

fn corner_cut_block() -> Shape {
    let verts = [
        [6.0, 0.0, 0.0],
        [0.0, 4.0, 0.0],
        [0.0, 0.0, 2.0],
        [20.0, 0.0, 0.0],
        [20.0, 14.0, 0.0],
        [0.0, 14.0, 0.0],
        [20.0, 0.0, 10.0],
        [20.0, 14.0, 10.0],
        [0.0, 14.0, 10.0],
        [0.0, 0.0, 10.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 2, 1],
        &[0, 1, 5, 4, 3],
        &[9, 6, 7, 8],
        &[0, 3, 6, 9, 2],
        &[5, 8, 7, 4],
        &[1, 2, 9, 8, 5],
        &[3, 4, 7, 6],
    ];
    polyhedron_solid(&verts, faces)
}

fn tapered_block() -> Shape {
    let t15 = martensite_cmath::tan(15.0 * PI / 180.0);
    let (hx1, hy1) = (12.0 - 20.0 * t15, 8.0 - 20.0 * t15);
    let verts = [
        [-12.0, -8.0, 0.0],
        [12.0, -8.0, 0.0],
        [12.0, 8.0, 0.0],
        [-12.0, 8.0, 0.0],
        [-hx1, -hy1, 20.0],
        [hx1, -hy1, 20.0],
        [hx1, hy1, 20.0],
        [-hx1, hy1, 20.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 3, 2, 1],
        &[4, 5, 6, 7],
        &[0, 1, 5, 4],
        &[1, 2, 6, 5],
        &[2, 3, 7, 6],
        &[3, 0, 4, 7],
    ];
    polyhedron_solid(&verts, faces)
}

#[test]
fn box_all_edges_exact_sanity_and_history() {
    let solid = BRepPrimAPIMakeBox::from_sizes(10.0, 10.0, 10.0)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let mut api = build_all_edges(&solid, 2.0);
    assert_rounded_polyhedron(
        "box-all-edges",
        &api,
        2.0,
        box_core_steiner(6.0, 6.0, 6.0, 2.0),
        (6, 12, 8),
    );
    assert_face_history(&mut api, &solid, 6, 0);
    assert_intact_edge_vertex_history(&mut api, &solid);
}

#[test]
fn octahedron_all_edges() {
    let solid = octahedron_solid();
    let mut api = build_all_edges(&solid, 2.0);
    assert_rounded_polyhedron(
        "octahedron-all-edges",
        &api,
        2.0,
        octahedron_steiner(10.0, 2.0),
        (8, 12, 6),
    );
    assert_face_history(&mut api, &solid, 8, 0);
    assert_intact_edge_vertex_history(&mut api, &solid);
}

#[test]
fn rectangular_pyramid_all_edges() {
    let verts = [
        [-10.0, -6.0, 0.0],
        [10.0, -6.0, 0.0],
        [10.0, 6.0, 0.0],
        [-10.0, 6.0, 0.0],
        [0.0, 0.0, 12.0],
    ];
    let faces: &[&[usize]] = &[
        &[0, 3, 2, 1],
        &[0, 1, 4],
        &[1, 2, 4],
        &[2, 3, 4],
        &[3, 0, 4],
    ];
    let solid = polyhedron_solid(&verts, faces);
    let mut api = build_all_edges(&solid, 1.5);
    let expected = rect_pyramid_steiner(10.0, 6.0, 12.0, 1.5);
    assert_rounded_polyhedron(
        "rectangular-pyramid-all-edges",
        &api,
        1.5,
        expected,
        (5, 9, 6),
    );
    assert_face_history(&mut api, &solid, 5, 0);
}

#[test]
fn corner_cut_block_every_edge_rounded_to_its_cut() {
    let solid = corner_cut_block();
    let mut api = build_all_edges(&solid, 3.0);
    let expected = box_core_steiner(14.0, 8.0, 4.0, 3.0);
    assert_rounded_polyhedron("corner-cut-to-cut", &api, 3.0, expected, (6, 12, 8));
    assert_face_history(&mut api, &solid, 6, 1);
}

#[test]
fn corner_cut_block_every_edge_rounded_past_its_cut() {
    let solid = corner_cut_block();
    let mut api = build_all_edges(&solid, 4.0);
    let expected = box_core_steiner(12.0, 6.0, 2.0, 4.0);
    assert_rounded_polyhedron("corner-cut-past-cut", &api, 4.0, expected, (6, 12, 8));
    assert_face_history(&mut api, &solid, 6, 1);
}

#[test]
fn tapered_block_every_edge_rounded_past_its_top() {
    let solid = tapered_block();
    let mut api = build_all_edges(&solid, 4.0);
    let expected = (3_344.060_329_342_43, 1_201.210_612_340_199_8);
    // Top face vanishes into a ridge edge -> triangular-prism wedge core: 5 planes, 9 cylinders, 6 spheres.
    assert_rounded_polyhedron("tapered-block-past-top", &api, 4.0, expected, (5, 9, 6));
    assert_face_history(&mut api, &solid, 5, 1);
}

#[test]
fn simulate_before_build_keeps_exact_convex_fast_path() {
    let solid = octahedron_solid();
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in &unique_edges(&solid) {
        api.add_with_radius(2.0, edge).unwrap();
    }
    api.simulate(1).unwrap();
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    assert_rounded_polyhedron(
        "octahedron-after-simulate",
        &api,
        2.0,
        octahedron_steiner(10.0, 2.0),
        (8, 12, 6),
    );
}

#[test]
fn radius_just_above_inradius_declines_naming_exact_inradius() {
    let solid = BRepPrimAPIMakeBox::from_sizes(10.0, 10.0, 10.0)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in &unique_edges(&solid) {
        api.add_with_radius(5.0001, edge).unwrap();
    }
    let err = api.build(&ProgressRange::default()).unwrap_err();
    assert_eq!(err.exception_type(), "ChFi3d_ConvexRoundDecline");
    assert!(err.message().contains("5.0001"), "msg: {}", err.message());
    assert!(
        err.message().contains("inradius = 5"),
        "msg: {}",
        err.message()
    );
    assert!(!api.is_done());
}

#[test]
fn non_circular_section_law_bypasses_convex_fast_path() {
    let solid = BRepPrimAPIMakeBox::from_sizes(10.0, 10.0, 10.0)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for edge in &unique_edges(&solid) {
        api.add_with_radius(6.0, edge).unwrap();
    }
    let law = SectionLaw::Conic(ConicRho::new(0.5).unwrap());
    api.set_section_law(law, 1).unwrap();
    if let Err(err) = api.build(&ProgressRange::default()) {
        assert_ne!(err.exception_type(), "ChFi3d_ConvexRoundDecline");
    }
}
