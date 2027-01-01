//! Regression and angular-deflection scaling benchmark tests for `BRepMeshIncrementalMesh` (#740).
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::{Point3, Transform3};
use martensite_tkmath::toploc::Location;
use martensite_tkmesh::brep_mesh::{BRepMeshDiscretRoot, BRepMeshIncrementalMesh};
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakeCylinder, BRepPrimAPIMakeSphere};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use std::time::Instant;

const CYLINDER_CASES_740: [(f64, i32); 5] = [
    (10.0, 284),
    (5.0, 572),
    (3.0, 956),
    (2.0, 1436),
    (1.0, 2512),
];

const BALL_CASES_740: [(f64, i32); 5] = [
    (10.0, 2648),
    (5.0, 10600),
    (3.0, 29396),
    (2.0, 66280),
    (1.0, 265084),
];

fn make_cylinder_740() -> Shape {
    BRepPrimAPIMakeCylinder::new(1.0, 2.0)
        .shape()
        .unwrap()
        .clone()
}

fn make_ball_740() -> Shape {
    BRepPrimAPIMakeSphere::new(1.0)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn count_triangles(shape: &Shape) -> i32 {
    let mut faces = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut total = 0;
    while faces.more() {
        let face = topods::face(faces.current()).unwrap();
        let (mesh, _) = BRepTool::triangulation(&face, 0).unwrap();
        let tri = mesh.get().unwrap();
        assert!(tri.deflection() <= 0.105, "deflection {}", tri.deflection());
        total += tri.nb_triangles();
        faces.next().unwrap();
    }
    total
}

fn mesh_and_count_740(shape: &Shape, deg: f64) -> i32 {
    let mesher =
        BRepMeshIncrementalMesh::with_shape(shape, 0.1, false, deg.to_radians(), false).unwrap();
    assert!(mesher.is_done());
    count_triangles(shape)
}

fn best_seconds_per_triangle(deg: f64, expected: i32, make_shape: impl Fn() -> Shape) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..2 {
        let shape = make_shape();
        let start = Instant::now();
        let tris = mesh_and_count_740(&shape, deg);
        best = best.min(start.elapsed().as_secs_f64() / f64::from(tris));
        assert_eq!(tris, expected, "deg {deg}");
    }
    best
}

#[test]
fn cylinder_and_sphere_fine_angular_deflection_preserve_triangle_counts_740() {
    for (deg, expected) in CYLINDER_CASES_740 {
        let shape = make_cylinder_740();
        assert_eq!(mesh_and_count_740(&shape, deg), expected, "cylinder {deg}");
    }
    for (deg, expected) in [(10.0, 2648), (5.0, 10600), (3.0, 29396)] {
        let shape = make_ball_740();
        assert_eq!(mesh_and_count_740(&shape, deg), expected, "ball {deg}");
    }
}

#[test]
fn scaled_location_cylinder_deflection_stays_in_world_units_740() {
    let raw = BRepPrimAPIMakeCylinder::new(1000.0, 2000.0)
        .shape()
        .unwrap()
        .clone();
    let mut scale_trsf = Transform3::default();
    scale_trsf.set_scale(Point3::default(), 0.001).unwrap();
    let scaled = raw.moved(&Location::new(scale_trsf), false).unwrap();
    let mesher =
        BRepMeshIncrementalMesh::with_shape(&scaled, 0.1, false, 10.0_f64.to_radians(), false)
            .unwrap();
    assert!(mesher.is_done());
    for face_shape in Explorer::new(&scaled, ShapeEnum::Face, ShapeEnum::Shape).unwrap() {
        let face = topods::face(&face_shape).unwrap();
        let (mesh, _) = BRepTool::triangulation(&face, 0).unwrap();
        let defl = mesh.get().unwrap().deflection();
        assert!(defl <= 1.05, "unscaled deflection leaked: {defl}");
    }
}

#[test]
fn angular_deflection_time_per_triangle_stays_near_linear_740() {
    let cyl_5 = best_seconds_per_triangle(5.0, 572, make_cylinder_740);
    let cyl_1 = best_seconds_per_triangle(1.0, 2512, make_cylinder_740);
    assert!(
        cyl_1 <= cyl_5 * 4.0,
        "cylinder us/tri grew superlinearly: 5 deg={:.3} us, 1 deg={:.3} us",
        cyl_5 * 1e6,
        cyl_1 * 1e6
    );
    let ball_10 = best_seconds_per_triangle(10.0, 2648, make_ball_740);
    let ball_3 = best_seconds_per_triangle(3.0, 29396, make_ball_740);
    assert!(
        ball_3 <= ball_10 * 3.5,
        "ball us/tri grew superlinearly: 10 deg={:.3} us, 3 deg={:.3} us",
        ball_10 * 1e6,
        ball_3 * 1e6
    );
}

#[test]
#[ignore = "release benchmark for issue #740 (ball and cylinder 10..1 deg angular deflection)"]
fn brep_mesh_angular_deflection_740_benchmark() {
    for (deg, expected) in BALL_CASES_740 {
        measure_mesh_740("ball", deg, expected, make_ball_740);
    }
    for (deg, expected) in CYLINDER_CASES_740 {
        measure_mesh_740("cylinder", deg, expected, make_cylinder_740);
    }
}

fn measure_mesh_740(name: &str, deg: f64, expected_tris: i32, make_shape: impl Fn() -> Shape) {
    let mut samples_s = [0.0_f64; 3];
    for sample in &mut samples_s {
        let shape = make_shape();
        let start = Instant::now();
        let tris = mesh_and_count_740(&shape, deg);
        *sample = start.elapsed().as_secs_f64();
        assert_eq!(tris, expected_tris, "{name} {deg} deg");
    }
    samples_s.sort_by(f64::total_cmp);
    print_benchmark_row_740(name, deg, expected_tris, samples_s);
}

fn print_benchmark_row_740(name: &str, deg: f64, tris: i32, samples_s: [f64; 3]) {
    println!(
        "{name:<10} {deg:>4.1} deg {:>8} tris  min {:>8.4} s  med {:>8.4} s  ({:>6.3} us/tri)",
        tris,
        samples_s[0],
        samples_s[1],
        samples_s[1] * 1e6 / f64::from(tris)
    );
}
