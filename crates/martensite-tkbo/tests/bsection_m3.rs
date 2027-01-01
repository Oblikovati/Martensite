//! Seeded face-intersection regression for the M3 section fixture.
use super::*;
use martensite_tkbo::{brep_algo_api::BRepAlgoAPISection, int_tools::FaceFace};
use martensite_tkbrep::{brep::BRepTool, topexp::Explorer, topods};
use martensite_tkernel::{
    ncollection::{Array1, Array2},
    standard::Handle,
};
use martensite_tkg3d::{
    geom::{GeomBSplineSurface, GeomSurface},
    top_abs::ShapeEnum,
};
use martensite_tkgeomalgo::{geom_api::ProjectPointOnSurf, int_surf::IntSurfPntOn2S};
use martensite_tkgeombase::extrema::ExtAlgo;

const SOURCE: &str = "tests/boolean/bsection/M3";
const SOURCE_TOLERANCE: f64 = 2.831_249_850_021_027e-7;

fn source_seed() -> IntSurfPntOn2S {
    let mut seed = IntSurfPntOn2S::default();
    seed.set_parameters(
        0.206_392_063_395_452_24,
        0.692_608_328_433_853,
        0.0,
        0.017_002_507_022_347_624,
    );
    seed
}

fn seeded_face_intersection(first: &Shape, second: &Shape) -> FaceFace {
    let mut intersection = FaceFace::default();
    intersection.set_parameters(true, true, true, 1e-7);
    intersection.set_list(&[source_seed()]);
    intersection
        .perform(
            &topods::face(first).expect("M3 first fixture member is a face"),
            &topods::face(second).expect("M3 second fixture member is a face"),
            false,
        )
        .expect("M3 bopcurves intersection");
    intersection
        .prepare_lines_3d(false)
        .expect("M3 bopcurves preparation");
    intersection
}

fn max_curve_tolerance(intersection: &FaceFace) -> f64 {
    intersection
        .lines()
        .expect("M3 bopcurves completed")
        .iter()
        .map(|curve| curve.tolerance())
        .fold(0.0, f64::max)
}

fn exploded_faces(fixture: &Shape) -> Vec<Shape> {
    Explorer::new(fixture, ShapeEnum::Face, ShapeEnum::Shape)
        .expect("M3 face exploration")
        .collect()
}

fn section_length(first: &Shape, second: &Shape) -> f64 {
    let section = BRepAlgoAPISection::from_shapes(first, second, None, true).expect("M3 bsection");
    assert!(section.is_done(), "{SOURCE}: bsection incomplete");
    let mut properties = GProps::default();
    BRepGProp::linear_properties(section.shape(), &mut properties, false, false)
        .expect("M3 section length");
    properties.mass()
}

#[test]
fn BSection__M3() {
    let fixture = restored_shape(include_bytes!(
        "../../../external/martensite-test-data/dataset-7.9.0/brep/GEN758_nofog.rle"
    ));
    let faces = exploded_faces(&fixture);
    assert_eq!(faces.len(), 2, "{SOURCE}: expected two direct faces");
    let curves = seeded_face_intersection(&faces[0], &faces[1]);
    assert_eq!(
        curves.lines().expect("M3 bopcurves completed").len(),
        1,
        "{SOURCE}: source expects one curve"
    );
    let tolerance = max_curve_tolerance(&curves);
    assert!(
        (tolerance - SOURCE_TOLERANCE).abs() <= SOURCE_TOLERANCE * 0.01,
        "{SOURCE}: tolerance {tolerance}; expected {SOURCE_TOLERANCE} within 1%"
    );
    let length = section_length(&faces[0], &faces[1]);
    assert!(
        (length - 22.2575).abs() / 22.2575 <= 0.01,
        "{SOURCE}: length {length}; expected 22.2575 within 1%"
    );
}

fn sinusoidal_poles_735(spans: i32) -> Array2<'static, Point3> {
    let n = spans + 3;
    let mut poles = Array2::<Point3>::with_bounds(1, n, 1, n).unwrap();
    for i in 1..=n {
        for j in 1..=n {
            let x = 10.0 * f64::from(i - 1) / f64::from(n - 1);
            let y = 10.0 * f64::from(j - 1) / f64::from(n - 1);
            let z = martensite_cmath::sin(x * 0.7) * martensite_cmath::cos(y * 0.5);
            poles.set_value(i, j, Point3::new(x, y, z)).unwrap();
        }
    }
    poles
}

fn sinusoidal_bspline_face_735(spans: i32) -> (Handle<dyn GeomSurface>, Shape) {
    let poles = sinusoidal_poles_735(spans);
    let mut knots = Array1::<f64>::with_bounds(1, spans + 1).unwrap();
    let mut mults = Array1::<i32>::with_bounds(1, spans + 1).unwrap();
    for k in 1..=spans + 1 {
        knots[k] = f64::from(k - 1);
        mults[k] = if k == 1 || k == spans + 1 { 4 } else { 1 };
    }
    let km = (&knots, &mults);
    let surf = GeomBSplineSurface::new(&poles, km, km, (3, 3), (false, false)).unwrap();
    let surf: Handle<dyn GeomSurface> = Handle::new(surf).cast();
    let mut maker = BRepBuilderAPIMakeFace::from_surface(&surf, 1e-7).unwrap();
    let face = BRepBuilderAPIMakeShape::shape(&mut maker).unwrap().clone();
    (surf, face)
}

fn verify_section_edges_735(
    shape: &Shape,
    surface: &Handle<dyn GeomSurface>,
    (plane_x, approx): (f64, bool),
) {
    let check = BRepCheckAnalyzer::new(shape, true, false, false).unwrap();
    assert!(
        check.is_valid().unwrap(),
        "invalid section shape at x = {plane_x}"
    );
    let edges: Vec<Shape> = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape)
        .unwrap()
        .collect();
    assert!(!edges.is_empty(), "empty section edges at x = {plane_x}");
    let max_allowed = if approx { 1e-4 } else { 5e-2 };
    for edge_shape in &edges {
        let edge = topods::edge(edge_shape).unwrap();
        let edge_tol = BRepTool::edge_tolerance(&edge).unwrap();
        assert!((1e-7..=max_allowed).contains(&edge_tol));
        verify_edge_sampling_735(&edge, surface, plane_x, edge_tol);
    }
}

fn verify_edge_sampling_735(
    edge: &topods::Edge,
    surface: &Handle<dyn GeomSurface>,
    plane_x: f64,
    edge_tol: f64,
) {
    let (curve, first, last) = BRepTool::curve(edge).unwrap();
    let mut proj = ProjectPointOnSurf::new();
    proj.init_surface(surface, surface.bounds(), ExtAlgo::Grad)
        .unwrap();
    for step in 0..=16 {
        let t = first + (last - first) * f64::from(step) / 16.0;
        let p = curve.value(t).unwrap();
        assert!((p.x() - plane_x).abs() <= edge_tol + 1e-7);
        proj.perform(p).unwrap();
        assert!(proj.lower_distance().unwrap() <= edge_tol + 1e-7);
    }
}

#[test]
fn bsection_sinusoidal_bspline_planes_735_produce_valid_tight_tolerances() {
    let normal = Direction3::new(1.0, 0.0, 0.0).unwrap();
    for spans in [1_i32, 6, 16] {
        let (surface, face) = sinusoidal_bspline_face_735(spans);
        for approx in [false, true] {
            for run in [0, 3, 6] {
                let plane_x = 3.1 + 0.4 * f64::from(run);
                let plane = Plane3::new(Point3::new(plane_x, 0.0, 0.0), normal).unwrap();
                let mut section =
                    BRepAlgoAPISection::from_shape_plane(&face, plane, false).unwrap();
                section.approximation(approx);
                section.build().unwrap();
                assert!(section.is_done());
                verify_section_edges_735(section.shape(), &surface, (plane_x, approx));
            }
        }
    }
}

fn bench_section_case_735(spans: i32, face: &Shape, approx: bool, normal: Direction3) {
    let mut times = Vec::with_capacity(7);
    for run in 0..7 {
        let plane = Plane3::new(Point3::new(3.1 + 0.4 * f64::from(run), 0.0, 0.0), normal).unwrap();
        let start = std::time::Instant::now();
        let mut section = BRepAlgoAPISection::from_shape_plane(face, plane, false).unwrap();
        section.approximation(approx);
        section.build().unwrap();
        times.push(start.elapsed());
    }
    times.sort();
    println!(
        "TIME spans {spans} approximation {approx}: least {:?} middle {:?} most {:?}",
        times[0], times[3], times[6]
    );
}

#[test]
#[ignore = "7-run median benchmark helper for issue #735"]
fn bsection_sinusoidal_bspline_planes_735_benchmark() {
    let normal = Direction3::new(1.0, 0.0, 0.0).unwrap();
    for spans in [1_i32, 6, 16] {
        let (_, face) = sinusoidal_bspline_face_735(spans);
        for approx in [false, true] {
            bench_section_case_735(spans, &face, approx, normal);
        }
    }
}

fn near_collinear_corner_face_735() -> Shape {
    let rows = [
        [
            (183.375, 21.5, 1.5),
            (187.4525, 21.5, 1.5),
            (191.5300, 21.4511, 1.5),
            (195.6000, 21.2433, 1.5),
        ],
        [
            (185.4976, 21.5, 1.5),
            (188.8671, 21.5050, 1.5530),
            (192.2358, 21.4598, 1.6106),
            (195.6000, 21.3047, 1.6622),
        ],
        [
            (187.2186, 21.5, 1.6316),
            (190.0136, 21.4970, 1.6973),
            (192.8080, 21.4560, 1.7668),
            (195.6000, 21.3510, 1.8299),
        ],
        [
            (189.1250, 21.5, 2.0),
            (191.2839, 21.5, 2.0),
            (193.4427, 21.4642, 2.0),
            (195.6000, 21.3833, 2.0),
        ],
    ];
    build_bezier_bspline_face_735(&rows)
}

fn build_bezier_bspline_face_735(rows: &[[(f64, f64, f64); 4]; 4]) -> Shape {
    let mut poles = Array2::with_bounds(1, 4, 1, 4).unwrap();
    for (u, row) in rows.iter().enumerate() {
        for (v, &(x, y, z)) in row.iter().enumerate() {
            poles
                .set_value(u as i32 + 1, v as i32 + 1, Point3::new(x, y, z))
                .unwrap();
        }
    }
    let (knots, mults) = ([0.0, 1.0], [4, 4]);
    let (uk, vk) = (
        Array1::from_shared(&knots, 1),
        Array1::from_shared(&knots, 1),
    );
    let (um, vm) = (
        Array1::from_shared(&mults, 1),
        Array1::from_shared(&mults, 1),
    );
    let surf =
        GeomBSplineSurface::new(&poles, (&uk, &um), (&vk, &vm), (3, 3), (false, false)).unwrap();
    let handle: Handle<dyn GeomSurface> = Handle::new(surf).into_upcast();
    BRepBuilderAPIMakeFace::from_surface(&handle, 1e-7)
        .unwrap()
        .face()
        .unwrap()
        .into_shape()
}

#[test]
fn bsection_near_collinear_corner_bspline_keeps_edge_without_pcurves_735() {
    let face = near_collinear_corner_face_735();
    let normal = Direction3::new(1.0, 0.0, 0.0).unwrap();
    let plane = Plane3::new(Point3::new(183.6, 0.0, 0.0), normal).unwrap();
    for approx in [true, false] {
        let mut section = BRepAlgoAPISection::from_shape_plane(&face, plane, false).unwrap();
        section.compute_pcurve_on1(false);
        section.compute_pcurve_on2(false);
        section.approximation(approx);
        section.build().unwrap();
        assert!(section.is_done());
        let edges = Explorer::new(section.shape(), ShapeEnum::Edge, ShapeEnum::Shape)
            .unwrap()
            .count();
        assert_eq!(edges, 1, "approx={approx}: expected 1 section edge");
    }
}
