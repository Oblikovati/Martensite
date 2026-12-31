//! Behavior tests of BRepBuilderAPI_Sewing on a box built with BRep_Builder by the
//! shape record reader (the record of `tests/solid_records`).
#[allow(dead_code)]
#[path = "common/face.rs"]
mod face;
#[path = "common/numeric_tokens.rs"]
mod print;
#[allow(dead_code)]
#[path = "common/shape.rs"]
mod shape;
#[allow(dead_code)]
#[path = "common/shape_geometry.rs"]
mod shape_geometry;
mod solid_records;

use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Shape, Shell};
use martensite_tkernel::{message::ProgressRange, precision, standard::Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::{
    gp::Point3,
    poly::{Triangle, Triangulation},
};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeShape, BRepBuilderAPIMakeShapeOnMesh, BRepBuilderAPISewing,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use print::Reader;
use solid_records::BOX10;

/// The faces of the box [0, 10]^3 in explorer order.
fn box_faces() -> Vec<Shape> {
    let solid = shape::tp_shape(&mut Reader::new(&BOX10)).expect("box record");
    Explorer::new(&solid.shape, ShapeEnum::Face, ShapeEnum::Shape)
        .expect("explorer")
        .collect()
}

/// The sewing of the first two faces of the box.
fn sew_two_faces() -> BRepBuilderAPISewing {
    let faces = box_faces();
    let mut sewing = BRepBuilderAPISewing::default();
    sewing.add(&faces[0]).unwrap();
    sewing.add(&faces[1]).unwrap();
    sewing.perform(&ProgressRange::default()).unwrap();
    sewing
}

// BRepBuilderAPI_SewingTest.SewTwoFaces
#[test]
fn sew_two_faces_gives_a_shape() {
    assert!(!sew_two_faces().sewed_shape().is_null());
}

// BRepBuilderAPI_SewingTest.NbFreeEdges
#[test]
fn two_faces_have_free_edges() {
    assert!(sew_two_faces().nb_free_edges() > 0);
}

// BRepBuilderAPI_SewingTest.NbDegeneratedShapes
#[test]
fn planar_faces_have_no_degenerated_shape() {
    assert_eq!(sew_two_faces().nb_degenerated_shapes(), 0);
}

// BRepBuilderAPI_SewingTest.SetTolerance
#[test]
fn set_tolerance_is_read_back() {
    let mut sewing = BRepBuilderAPISewing::default();
    let tol = 0.01;
    sewing.set_tolerance(tol);
    assert!((sewing.tolerance() - tol).abs() <= precision::confusion());
}

// BRepBuilderAPI_SewingTest.SewAllBoxFaces
#[test]
fn all_box_faces_have_no_free_edge() {
    let mut sewing = BRepBuilderAPISewing::default();
    for face in box_faces() {
        sewing.add(&face).unwrap();
    }
    sewing.perform(&ProgressRange::default()).unwrap();
    assert!(!sewing.sewed_shape().is_null());
    assert_eq!(sewing.nb_free_edges(), 0);
}

fn mesh_faces_733(points: &[[f64; 3]], corners: &[[i32; 3]]) -> Vec<Shape> {
    let mesh =
        Triangulation::with_sizes(points.len() as i32, corners.len() as i32, false, false).unwrap();
    for (index, [x, y, z]) in (1..).zip(points) {
        mesh.set_node(index, Point3::new(*x, *y, *z)).unwrap();
    }
    for (index, [a, b, c]) in (1..).zip(corners) {
        mesh.set_triangle(index, Triangle::new(*a, *b, *c)).unwrap();
    }
    let mut maker = BRepBuilderAPIMakeShapeOnMesh::new(&Handle::new(mesh));
    let built = maker.shape().unwrap().clone();
    Explorer::new(&built, ShapeEnum::Face, ShapeEnum::Shape)
        .unwrap()
        .collect()
}

fn flat_grid_733(cells: i32) -> (Vec<[f64; 3]>, Vec<[i32; 3]>) {
    let points: Vec<_> = (0..=cells)
        .flat_map(|i| (0..=cells).map(move |j| [f64::from(i), f64::from(j), 0.0]))
        .collect();
    let node = |i: i32, j: i32| i * (cells + 1) + j + 1;
    let corners: Vec<_> = (0..cells * cells)
        .flat_map(|cell| {
            let (i, j) = (cell / cells, cell % cells);
            let [a, b, c, d] = [
                node(i, j),
                node(i + 1, j),
                node(i + 1, j + 1),
                node(i, j + 1),
            ];
            [[a, b, c], [a, c, d]]
        })
        .collect();
    (points, corners)
}

fn measure_sew_733(cells: i32, points: &[[f64; 3]], corners: &[[i32; 3]]) -> f64 {
    let mut sewing = BRepBuilderAPISewing::new(1e-5, true, true, true, false);
    for corner in corners {
        let own = corner.map(|node| points[node as usize - 1]);
        for face in mesh_faces_733(&own, &[[1, 2, 3]]) {
            sewing.add(&face).unwrap();
        }
    }
    let t0 = std::time::Instant::now();
    sewing.perform(&ProgressRange::default()).unwrap();
    let sew_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(sewing.nb_free_edges(), 4 * cells);
    sew_ms
}

fn measure_check_733(points: &[[f64; 3]], corners: &[[i32; 3]]) -> f64 {
    let builder = BRepBuilder::default();
    let mut shell = Shell::default();
    builder.make_shell(&mut shell);
    for face in mesh_faces_733(points, corners) {
        builder.add(&mut shell, &face).unwrap();
    }
    let shape = shell.into_shape();
    let t0 = std::time::Instant::now();
    let valid = BRepCheckAnalyzer::new(&shape, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap();
    let check_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(valid);
    check_ms
}

#[test]
#[ignore = "manual performance benchmark for #733"]
fn sewing_and_check_flat_triangles_733_benchmark() {
    for cells in [20_i32, 40, 80] {
        let (points, corners) = flat_grid_733(cells);
        let tris = f64::from(2 * cells * cells);
        let sew_ms = measure_sew_733(cells, &points, &corners);
        let check_ms = measure_check_733(&points, &corners);
        println!(
            "cells={cells} tris={tris:.0} sew={sew_ms:.2}ms ({:.1}us/tri) check={check_ms:.2}ms ({:.1}us/tri)",
            sew_ms * 1000.0 / tris,
            check_ms * 1000.0 / tris
        );
    }
}
