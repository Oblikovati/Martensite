//! ChFi3dFilBuilder on boxes, checked against closed forms: a constant-radius fillet
//! on an edge of a cube removes `(r^2 - pi r^2 / 4) L` of volume and replaces two strips
//! of width `r` by a quarter cylinder; the result passes BRepCheck.
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkfillet::chfi3d::{ChFi3dFilBuilder, FilletShape};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use std::f64::consts::PI;

fn cube(side: f64) -> Shape {
    BRepPrimAPIMakeBox::from_sizes(side, side, side)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn first_edge(s: &Shape) -> topods::Edge {
    topods::edge(
        Explorer::new(s, ShapeEnum::Edge, ShapeEnum::Shape)
            .unwrap()
            .current(),
    )
    .unwrap()
}

fn volume(s: &Shape) -> f64 {
    let mut p = GProps::new();
    // The native bit fixtures use the fixed Gauss rule of the boolean overload.
    BRepGProp::volume_properties_eps(s, &mut p, 1.0, false, false).unwrap();
    p.mass()
}

fn area(s: &Shape) -> f64 {
    let mut p = GProps::new();
    // Eps1.0 selects that rule; it does not relax the assertion tolerance below.
    BRepGProp::surface_properties_eps(s, &mut p, 1.0, false).unwrap();
    p.mass()
}

#[test]
fn a_constant_fillet_on_a_cube_edge_has_the_quarter_cylinder_volume_and_area() {
    let (side, r) = (10., 2.);
    let solid = cube(side);
    let mut b = ChFi3dFilBuilder::new(&solid, FilletShape::Rational, 1.0e-2).unwrap();
    b.add_with_radius(r, &first_edge(&solid)).unwrap();
    assert_eq!(b.builder_base().nb_elements(), 1);
    b.compute().unwrap();
    assert!(b.builder_base().is_done());
    let result = b.builder_base().shape().unwrap();
    let lost = (r * r - PI * r * r / 4.) * side;
    let expected_volume = martensite_cmath::powi(side, 3) - lost;
    let expected_area =
        6. * side * side - 2. * r * side - 2. * (r * r - PI * r * r / 4.) + PI * r / 2. * side;
    let v = volume(&result);
    let a = area(&result);
    assert!(
        (v - expected_volume).abs() < 1.0e-3 * expected_volume,
        "volume {v} expected {expected_volume}"
    );
    assert!(
        (a - expected_area).abs() < 1.0e-3 * expected_area,
        "area {a} expected {expected_area}"
    );
    let check = BRepCheckAnalyzer::new(&result, true, false, false).unwrap();
    assert!(check.is_valid().unwrap());
}

fn all_edges(s: &Shape) -> Vec<topods::Edge> {
    let mut ex = Explorer::new(s, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    let mut out: Vec<topods::Edge> = Vec::new();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        if !out.iter().any(|o| o.is_same(&e)) {
            out.push(e);
        }
        ex.next().unwrap();
    }
    out
}

#[test]
fn constant_fillets_on_all_cube_edges_give_the_rounded_cube() {
    // Rounded cube: the inner cube, six slabs, twelve quarter cylinders, eight sphere
    // octants.
    let (a, r) = (10., 1.);
    let solid = cube(a);
    let mut b = ChFi3dFilBuilder::new(&solid, FilletShape::Rational, 1.0e-2).unwrap();
    for e in all_edges(&solid) {
        b.add_with_radius(r, &e).unwrap();
    }
    b.compute().unwrap();
    assert!(b.builder_base().is_done());
    let result = b.builder_base().shape().unwrap();
    let c = a - 2. * r;
    let expected_volume = martensite_cmath::powi(c, 3)
        + 6. * c * c * r
        + 3. * PI * r * r * c
        + 4. / 3. * PI * martensite_cmath::powi(r, 3);
    let expected_area = 6. * c * c + 6. * PI * r * c + 4. * PI * r * r;
    let (v, s) = (volume(&result), area(&result));
    let mut ex = Explorer::new(&result, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut nb_faces = 0;
    while ex.more() {
        nb_faces += 1;
        ex.next().unwrap();
    }
    // Six planes, twelve quarter cylinders, eight sphere octants.
    assert_eq!(nb_faces, 26);
    assert!(
        (v - expected_volume).abs() < 1.0e-3 * expected_volume,
        "volume {v} expected {expected_volume}"
    );
    assert!(
        (s - expected_area).abs() < 1.0e-3 * expected_area,
        "area {s} expected {expected_area}"
    );
    let check = BRepCheckAnalyzer::new(&result, true, false, false).unwrap();
    assert!(check.is_valid().unwrap());
}

#[test]
fn a_symmetric_chamfer_on_a_cube_edge_removes_the_right_prism() {
    // The chamfer of distance d cuts a right isosceles prism of section d^2 / 2 and
    // replaces two strips of width d by a plane of width d sqrt(2).
    let (side, d) = (10., 2.);
    let solid = cube(side);
    let mut b = martensite_tkfillet::chfi3d::ChFi3dChBuilder::new(&solid, 1.0e-2).unwrap();
    b.add_with_dist(d, &first_edge(&solid)).unwrap();
    b.compute().unwrap();
    assert!(b.builder_base().is_done());
    let result = b.builder_base().shape().unwrap();
    let expected_volume = martensite_cmath::powi(side, 3) - d * d / 2. * side;
    let expected_area = 6. * side * side - 2. * d * side - d * d + d * 2f64.sqrt() * side;
    let (v, a) = (volume(&result), area(&result));
    assert!(
        (v - expected_volume).abs() < 1.0e-6 * expected_volume,
        "volume {v} expected {expected_volume}"
    );
    assert!(
        (a - expected_area).abs() < 1.0e-6 * expected_area,
        "area {a} expected {expected_area}"
    );
    assert!(
        BRepCheckAnalyzer::new(&result, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    );
}

#[test]
fn a_fillet_on_an_edge_to_a_four_edge_apex_matches_the_pinned_kernel() {
    // A lateral edge of a pyramid ends at an apex with four edges: the end of the fillet
    // is cut by the two other faces (PerformIntersectionAtEnd); the volume and area are
    // those of the pinned kernel (the recorded capture, solid 1, edge 2).
    let (solid, edges) = pyramid();
    let mut b = ChFi3dFilBuilder::new(&solid, FilletShape::Rational, 1.0e-2).unwrap();
    b.add_with_radius(0.5, &edges[1]).unwrap();
    b.compute().unwrap();
    assert!(b.builder_base().is_done());
    assert_native(
        &b.builder_base().shape().unwrap(),
        (4644564690667318038, 4644370541254930459),
    );
}

/// The pyramid of a wedge 10 10 10 to its apex (5, 5) and its edges in map order.
fn pyramid() -> (Shape, Vec<topods::Edge>) {
    use martensite_tkbrep::topexp;
    use martensite_tkbrep::toptools::IndexedMapOfShape;
    use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeWedge;
    let mut w = BRepPrimAPIMakeWedge::with_limits(10., 10., 10., [5., 5., 5., 5.]).unwrap();
    let solid = w.shape().unwrap().clone();
    let mut edges = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(&solid, ShapeEnum::Edge, &mut edges).unwrap();
    let edges = (1..=edges.extent())
        .map(|i| topods::edge(edges.find_key(i).unwrap()).unwrap())
        .collect();
    (solid, edges)
}

/// The volume and area of the result agree with the pinned kernel (bits of the
/// the recorded capture output), and it is valid.
fn assert_native(result: &Shape, (volume_bits, area_bits): (u64, u64)) {
    let (v, a) = (volume(result), area(result));
    let (native_v, native_a) = (f64::from_bits(volume_bits), f64::from_bits(area_bits));
    assert!(
        (v - native_v).abs() <= 1.0e-12 * native_v,
        "volume {v} native {native_v}"
    );
    assert!(
        (a - native_a).abs() <= 1.0e-12 * native_a,
        "area {a} native {native_a}"
    );
    assert!(
        BRepCheckAnalyzer::new(result, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    );
}

#[test]
fn fillets_on_all_edges_of_a_pyramid_close_the_apex_with_a_sphere() {
    // Baseline updated for #699: constant-radius circular rounding of all edges of a
    // strictly convex polyhedron now uses the exact morphological `(P ⊖ B_R) ⊕ B_R`
    // construction (analytic spherical apex cap instead of GeomPlate approximation).
    // Exact Steiner closed form for the 10x10x10 square pyramid at r = 0.5 is
    // V = 326.05612727407299, A = 292.72112574580092 (previous OCCT GeomPlate baseline
    // was V = 326.05917910713208, A = 292.73377640633339, a +9.4e-6 volume error).
    let (solid, edges) = pyramid();
    let mut b = ChFi3dFilBuilder::new(&solid, FilletShape::Rational, 1.0e-2).unwrap();
    for e in &edges {
        b.add_with_radius(0.5, e).unwrap();
    }
    b.compute().unwrap();
    assert!(b.builder_base().is_done());
    let shape = b.builder_base().shape().unwrap();
    let (v, a) = (volume(&shape), area(&shape));
    let (exact_v, exact_a) = (326.056_127_274_073, 292.721_125_745_800_9);
    assert!(
        (v - exact_v).abs() <= 1.0e-9 * exact_v,
        "volume {v} exact {exact_v}"
    );
    assert!(
        (a - exact_a).abs() <= 1.0e-9 * exact_a,
        "area {a} exact {exact_a}"
    );
    assert!(
        BRepCheckAnalyzer::new(&shape, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    );
}

#[test]
fn chamfers_on_all_edges_of_a_pyramid_close_the_apex_with_a_plate() {
    let (solid, edges) = pyramid();
    let mut b = martensite_tkfillet::chfi3d::ChFi3dChBuilder::new(&solid, 1.0e-2).unwrap();
    for e in &edges {
        b.add_with_dist(0.5, e).unwrap();
    }
    b.compute().unwrap();
    assert!(b.builder_base().is_done());
    // Baseline updated for #663: `plate_store::approximate` tightened the GeomPlate G0
    // approximation threshold from `10 * g0_error` to `1.5 * g0_error + tol` (nbmax = 16),
    // removing the apex-cap approximation sag (volume 323.4384 -> 323.4637, BRepCheck-valid).
    assert_native(
        &b.builder_base().shape().unwrap(),
        (4644398050460841308, 4643853473438978947),
    );
}

#[test]
fn evolving_fillets_on_all_edges_of_a_notched_box_match_the_pinned_kernel() {
    // The box 10 10 5 without its corner box from (5, 5): three contours meet at the
    // corners of the notch, where the face of the pivot comes from a failed search of
    // the fillets in front of each other (solid 4, every edge, radii 0.3 to 0.6).
    use martensite_tkbo::brep_algo_api::BRepAlgoAPICut;
    use martensite_tkbrep::topexp;
    use martensite_tkbrep::toptools::IndexedMapOfShape;
    use martensite_tkernel::message::ProgressRange;
    use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
    use martensite_tkmath::gp::Point3;
    let bx = |c: (f64, f64, f64), s: (f64, f64, f64)| {
        BRepPrimAPIMakeBox::at_point(Point3::new(c.0, c.1, c.2), s.0, s.1, s.2)
            .unwrap()
            .shape()
            .unwrap()
            .clone()
    };
    let notch = BRepAlgoAPICut::from_shapes(
        &bx((0., 0., 0.), (10., 10., 5.)),
        &bx((5., 5., -1.), (10., 10., 7.)),
    )
    .unwrap()
    .shape()
    .clone();
    let mut edges = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(&notch, ShapeEnum::Edge, &mut edges).unwrap();
    let mut api = BRepFilletAPIMakeFillet::new(&notch, FilletShape::Rational).unwrap();
    for i in 1..=edges.extent() {
        api.add_with_radii(0.3, 0.6, &topods::edge(edges.find_key(i).unwrap()).unwrap())
            .unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done());
    let result = api.shape().unwrap().clone();
    // Baseline updated for #699: two-point open variable-radius edges (`add_with_radii`)
    // now build an exact linear ramp (`LawLinear`) rather than a zero-end-slope cubic
    // Hermite S-curve, increasing volume from 370.5887 to 370.6571 (area 328.5068 ->
    // 328.5308, BRepCheck-valid).
    assert_native(&result, (4645228284545217071, 4644487190885397975));
}
