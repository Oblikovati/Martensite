//! Regression and benchmark tests for `IntCurvesFaceShapeIntersector::load` and
//! `perform_nearest` on planar triangle faces (#742).
use martensite_tkbrep::brep_tools;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkg3d::top_abs::{Orientation, State};
use martensite_tkgeomalgo::int_curve_surface::TransitionOnCurve;
use martensite_tkmath::gp::{Axis1, Direction3, Line3, Point3, Transform3, Vector3};
use martensite_tkmath::toploc::Location;
use martensite_tktopalgo::brep_builder_api::{BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon};
use martensite_tktopalgo::int_curves_face::{
    IntCurvesFaceIntersector, IntCurvesFaceShapeIntersector,
};
use std::time::{Duration, Instant};

fn planar_triangle_742(side: usize, index: usize) -> Shape {
    let (x, y) = (0.01 * (index % side) as f64, 0.01 * (index / side) as f64);
    let mut polygon = BRepBuilderAPIMakePolygon::new();
    for (px, py) in [(x, y), (x + 0.01, y), (x, y + 0.01)] {
        polygon.add_point(Point3::new(px, py, 0.0)).unwrap();
    }
    polygon.close().unwrap();
    let wire = polygon.wire().unwrap();
    BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap()
        .into()
}

fn downward_probe_line_742() -> Line3 {
    let down = Direction3::new(0.0, 0.0, -1.0).unwrap();
    Line3::new(Point3::new(0.503, 0.503, 10.0), down)
}

#[test]
fn planar_triangle_grid_load_and_perform_nearest_preserve_hits_and_flags_742() {
    let faces: Vec<Shape> = (0..100).map(|i| planar_triangle_742(10, i)).collect();
    let down = Direction3::new(0.0, 0.0, -1.0).unwrap();
    let line = Line3::new(Point3::new(0.053, 0.053, 10.0), down);
    let mut hits = 0;
    for (idx, face) in faces.iter().enumerate() {
        let mut found = IntCurvesFaceShapeIntersector::new();
        found.load(face, 1e-7).unwrap();
        found.perform_nearest(&line, 0.0, 1e100).unwrap();
        assert!(found.is_done());
        if found.nb_pnt() > 0 {
            assert_eq!(idx, 55);
            assert_eq!(found.nb_pnt(), 1);
            assert_eq!(found.state(1).unwrap(), State::In);
            assert_eq!(found.transition(1).unwrap(), TransitionOnCurve::In);
            assert!((found.w_parameter(1).unwrap() - 10.0).abs() <= 1e-12);
        }
        hits += found.nb_pnt();
    }
    assert_eq!(hits, 1);
    assert_parallel_and_located_planar_triangle_742(&faces[55]);
}

fn assert_parallel_and_located_planar_triangle_742(sample: &Shape) {
    let face = topods::face(sample).unwrap();
    let mut inter = IntCurvesFaceIntersector::new(&face, 1e-7, true, true).unwrap();
    let parallel = Line3::new(
        Point3::new(0.0, 0.0, 1.0),
        Direction3::new(1.0, 0.0, 0.0).unwrap(),
    );
    inter.perform_line(&parallel, -1e100, 1e100).unwrap();
    assert!(inter.is_done() && inter.is_parallel() && inter.nb_pnt() == 0);
    let miss = Line3::new(
        Point3::new(9.0, 9.0, 10.0),
        Direction3::new(0.0, 0.0, -1.0).unwrap(),
    );
    inter.perform_line(&miss, 0.0, 1e100).unwrap();
    assert!(inter.is_done() && !inter.is_parallel() && inter.nb_pnt() == 0);
    assert_located_and_reversed_planar_uv_bounds_742(sample);
}

fn assert_located_and_reversed_planar_uv_bounds_742(sample: &Shape) {
    let mut trsf = Transform3::default();
    let axis = Axis1::new(
        Point3::new(0.0, 0.0, 0.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    );
    trsf.set_rotation(axis, 0.3).unwrap();
    trsf.set_translation_part(Vector3::new(2.0, -3.0, 4.0));
    let located = sample.located(&Location::new(trsf), false).unwrap();
    let loc_face = topods::face(&located).unwrap();
    let rev_face = topods::face(&located.oriented(Orientation::Reversed)).unwrap();
    assert_eq!(
        brep_tools::uv_bounds(&loc_face).unwrap(),
        brep_tools::uv_bounds(&rev_face).unwrap()
    );
    let p_in = Point3::new(0.053, 0.053, 10.0).transformed(trsf);
    let d_in = Direction3::new(0.0, 0.0, -1.0).unwrap().transformed(trsf);
    let ray = Line3::new(p_in, d_in);
    let mut rev_inter = IntCurvesFaceIntersector::new(&rev_face, 1e-7, true, true).unwrap();
    rev_inter.perform_line(&ray, 0.0, 1e100).unwrap();
    assert_eq!(rev_inter.nb_pnt(), 1);
    assert_eq!(rev_inter.transition(1).unwrap(), TransitionOnCurve::Out);
    assert_scaled_planar_triangle_742(sample);
}

fn assert_scaled_planar_triangle_742(sample: &Shape) {
    let mut scale_trsf = Transform3::default();
    scale_trsf.set_scale(Point3::default(), 0.001).unwrap();
    let scaled = sample.moved(&Location::new(scale_trsf), false).unwrap();
    let mut scaled_inter = IntCurvesFaceShapeIntersector::new();
    scaled_inter.load(&scaled, 1e-10).unwrap();
    let scaled_ray = Line3::new(
        Point3::new(0.000053, 0.000053, 1.0),
        Direction3::new(0.0, 0.0, -1.0).unwrap(),
    );
    scaled_inter
        .perform_nearest(&scaled_ray, 0.0, 10.0)
        .unwrap();
    assert_eq!(scaled_inter.nb_pnt(), 1);
}

#[test]
#[ignore = "release benchmark for issue #742 (10,000 plane triangle faces, load + perform_nearest)"]
fn int_curves_face_planar_742_benchmark() {
    const SIDE: usize = 100;
    let faces: Vec<Shape> = (0..SIDE * SIDE)
        .map(|i| planar_triangle_742(SIDE, i))
        .collect();
    let line = downward_probe_line_742();
    for run in 1..=3 {
        let (mut load, mut nearest, mut hits) = (Duration::ZERO, Duration::ZERO, 0);
        for face in &faces {
            let start = Instant::now();
            let mut found = IntCurvesFaceShapeIntersector::new();
            found.load(face, 1e-7).unwrap();
            load += start.elapsed();
            let start = Instant::now();
            found.perform_nearest(&line, 0.0, 1e100).unwrap();
            nearest += start.elapsed();
            hits += found.nb_pnt();
        }
        assert_eq!(hits, 1);
        let each = |t: Duration| t.as_secs_f64() * 1e6 / faces.len() as f64;
        println!(
            "run {run}: load {:.2} us, perform_nearest {:.2} us for each face, {hits} hit",
            each(load),
            each(nearest)
        );
    }
}
