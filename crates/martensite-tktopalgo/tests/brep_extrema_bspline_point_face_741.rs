//! Regression and benchmark tests for `BRepExtremaExtPF` and `BRepExtremaDistShapeShape` on B-spline faces (#741).
use martensite_cmath::{cos, sin};
use martensite_tkbrep::topods::{Face, Shape, Vertex};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{GeomBSplineCurve, GeomBSplineSurface};
use martensite_tkgeombase::extrema::{ExtAlgo, ExtFlag};
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeVertex,
};
use martensite_tktopalgo::brep_extrema::{
    BRepExtremaDistShapeShape, BRepExtremaExtPC, BRepExtremaExtPF,
};
use std::time::Instant;

fn make_bicubic_bspline_face_741() -> (Handle<GeomBSplineSurface>, Face) {
    let mut poles = Array2::with_bounds(1, 9, 1, 9).unwrap();
    for index in 0..81 {
        let (u, v) = (index / 9, index % 9);
        let (x, y) = (1.25 * f64::from(u), 1.25 * f64::from(v));
        let pole = Point3::new(x, y, sin(1.3 * x) * cos(0.9 * y));
        poles.set_value(u + 1, v + 1, pole).unwrap();
    }
    let knots = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let counts = [4, 1, 1, 1, 1, 1, 4];
    let (knots, counts) = (
        Array1::from_shared(&knots, 1),
        Array1::from_shared(&counts, 1),
    );
    let side = (&knots, &counts);
    let surface =
        Handle::new(GeomBSplineSurface::new(&poles, side, side, (3, 3), (false, false)).unwrap());
    let face = BRepBuilderAPIMakeFace::from_surface(&surface.clone().cast(), 1.0e-6)
        .unwrap()
        .face()
        .unwrap();
    (surface, face)
}

fn query_points_741(limit: i32) -> Vec<Point3> {
    (0..limit)
        .map(|i| {
            let at = |n: i32| (f64::from(n) + 0.37) / 10.0;
            Point3::new(
                1.0 + 8.0 * at(i % 10),
                1.0 + 8.0 * at(i / 10 % 10),
                -2.0 + 4.0 * at(i / 100),
            )
        })
        .collect()
}

fn make_vertex(point: Point3) -> Vertex {
    BRepBuilderAPIMakeVertex::new(point)
        .unwrap()
        .vertex()
        .unwrap()
}

fn min_ext_pf_distance(ext: &BRepExtremaExtPF) -> f64 {
    (1..=ext.nb_ext())
        .map(|n| ext.square_distance(n).unwrap())
        .fold(f64::INFINITY, f64::min)
        .sqrt()
}

#[test]
fn bspline_face_point_queries_741_preserve_exact_distances_and_live_reload() {
    let (surface, face) = make_bicubic_bspline_face_741();
    let shape: Shape = face.clone().into();
    let points: Vec<Point3> = query_points_741(1000).into_iter().step_by(25).collect();
    let mut kept_s2 = BRepExtremaDistShapeShape::new();
    kept_s2.load_s2(&shape).unwrap();
    let mut kept_s1 = BRepExtremaDistShapeShape::new();
    kept_s1.load_s1(&shape).unwrap();
    let mut ext_minmax = BRepExtremaExtPF::new();
    ext_minmax
        .initialize(&face, ExtFlag::MinMax, ExtAlgo::Grad)
        .unwrap();
    let mut ext_min = BRepExtremaExtPF::new();
    ext_min
        .initialize(&face, ExtFlag::Min, ExtAlgo::Grad)
        .unwrap();
    for point in &points {
        let v = make_vertex(*point);
        let vs: Shape = v.clone().into();
        let fresh = BRepExtremaDistShapeShape::with_shapes(&vs, &shape, Default::default())
            .unwrap()
            .value()
            .unwrap();
        kept_s2.load_s1(&vs).unwrap();
        assert!(kept_s2.perform(&ProgressRange::default()).unwrap());
        kept_s1.load_s2(&vs).unwrap();
        assert!(kept_s1.perform(&ProgressRange::default()).unwrap());
        assert!((kept_s2.value().unwrap() - fresh).abs() <= 1.0e-12);
        assert!((kept_s1.value().unwrap() - fresh).abs() <= 1.0e-12);
        ext_minmax.perform(&v, &face).unwrap();
        ext_min.perform(&v, &face).unwrap();
        assert!(
            (min_ext_pf_distance(&ext_minmax) - min_ext_pf_distance(&ext_min)).abs() <= 1.0e-12
        );
    }
    assert_live_surface_mutation_and_reload_741(&surface, &face, &mut kept_s2);
    assert_multithread_and_clone_parity_741(&shape, &points[..8]);
    assert_live_edge_curve_mutation_741();
}

fn assert_live_surface_mutation_and_reload_741(
    surface: &Handle<GeomBSplineSurface>,
    face: &Face,
    kept_s2: &mut BRepExtremaDistShapeShape,
) {
    let probe = make_vertex(Point3::new(5.0, 5.0, 4.0));
    let probe_shape: Shape = probe.clone().into();
    let mut ext = BRepExtremaExtPF::new();
    ext.initialize(face, ExtFlag::Min, ExtAlgo::Grad).unwrap();
    ext.perform(&probe, face).unwrap();
    kept_s2.load_s1(&probe_shape).unwrap();
    assert!(kept_s2.perform(&ProgressRange::default()).unwrap());
    let before = min_ext_pf_distance(&ext);
    let dist_before = kept_s2.value().unwrap();
    surface
        .get()
        .unwrap()
        .set_pole(5, 5, Point3::new(5.0, 5.0, 3.5))
        .unwrap();
    ext.perform(&probe, face).unwrap();
    assert!(kept_s2.perform(&ProgressRange::default()).unwrap());
    let after = min_ext_pf_distance(&ext);
    let dist_after = kept_s2.value().unwrap();
    assert!(
        after < before - 0.5,
        "live pole update missed: {before} -> {after}"
    );
    assert!(
        dist_after < dist_before - 0.5,
        "pooled face update missed: {dist_before} -> {dist_after}"
    );
    let shifted_vertex: Shape = make_vertex(Point3::new(5.0, 5.0, 10.0)).into();
    kept_s2.load_s2(&shifted_vertex).unwrap();
    kept_s2.load_s1(&probe_shape).unwrap();
    assert!(kept_s2.perform(&ProgressRange::default()).unwrap());
    assert!((kept_s2.value().unwrap() - 6.0).abs() <= 1.0e-12);
}

fn assert_multithread_and_clone_parity_741(shape: &Shape, points: &[Point3]) {
    let mut mt = BRepExtremaDistShapeShape::new();
    mt.set_multi_thread(true);
    mt.load_s2(shape).unwrap();
    let mut cloned = mt.clone();
    for point in points {
        let vs: Shape = make_vertex(*point).into();
        let expected = BRepExtremaDistShapeShape::with_shapes(&vs, shape, Default::default())
            .unwrap()
            .value()
            .unwrap();
        mt.load_s1(&vs).unwrap();
        assert!(mt.perform(&ProgressRange::default()).unwrap());
        cloned.load_s1(&vs).unwrap();
        assert!(cloned.perform(&ProgressRange::default()).unwrap());
        assert_eq!(mt.value().unwrap().to_bits(), expected.to_bits());
        assert_eq!(cloned.value().unwrap().to_bits(), expected.to_bits());
    }
}

fn assert_live_edge_curve_mutation_741() {
    let poles_arr = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.5),
        Point3::new(4.0, 0.0, 0.5),
        Point3::new(6.0, 0.0, 0.0),
    ];
    let knots = [0.0, 1.0];
    let mults = [4, 4];
    let poles = Array1::from_shared(&poles_arr, 1);
    let (k, m) = (
        Array1::from_shared(&knots, 1),
        Array1::from_shared(&mults, 1),
    );
    let curve = Handle::new(GeomBSplineCurve::new(&poles, &k, &m, 3, false).unwrap());
    let edge = BRepBuilderAPIMakeEdge::from_curve(&curve.clone().cast())
        .unwrap()
        .edge()
        .unwrap();
    verify_edge_live_update_741(&curve, &edge);
}

fn verify_edge_live_update_741(
    curve: &Handle<GeomBSplineCurve>,
    edge: &martensite_tkbrep::topods::Edge,
) {
    let probe = make_vertex(Point3::new(3.0, 0.0, 3.0));
    let mut ext_pc = BRepExtremaExtPC::new();
    ext_pc.initialize(edge).unwrap();
    ext_pc.perform(&probe).unwrap();
    let before = ext_pc.square_distance(1).unwrap().sqrt();
    let mut dist = BRepExtremaDistShapeShape::new();
    dist.load_s2(&edge.clone().into()).unwrap();
    dist.load_s1(&probe.clone().into()).unwrap();
    assert!(dist.perform(&ProgressRange::default()).unwrap());
    curve
        .get()
        .unwrap()
        .set_pole(2, Point3::new(2.0, 0.0, 2.5))
        .unwrap();
    curve
        .get()
        .unwrap()
        .set_pole(3, Point3::new(4.0, 0.0, 2.5))
        .unwrap();
    ext_pc.perform(&probe).unwrap();
    assert!(dist.perform(&ProgressRange::default()).unwrap());
    let after = ext_pc.square_distance(1).unwrap().sqrt();
    assert!(
        after < before - 1.0,
        "live curve pole update missed: {before} -> {after}"
    );
    assert!((dist.value().unwrap() - after).abs() <= 1.0e-12);
}

#[test]
#[ignore = "release benchmark for issue #741 (1000 points on 9x9 bicubic B-spline face)"]
fn bspline_point_face_741_benchmark() {
    let (_, face) = make_bicubic_bspline_face_741();
    let shape: Shape = face.clone().into();
    let vertices: Vec<Vertex> = query_points_741(1000)
        .into_iter()
        .map(make_vertex)
        .collect();
    let expected_sum = 945.427_338_153;
    run_bench_741("DistShapeShape, new each point", expected_sum, || {
        vertices
            .iter()
            .map(|v| {
                BRepExtremaDistShapeShape::with_shapes(
                    &v.clone().into(),
                    &shape,
                    Default::default(),
                )
                .unwrap()
                .value()
                .unwrap()
            })
            .sum()
    });
    run_bench_741("DistShapeShape, face loaded once", expected_sum, || {
        let mut kept = BRepExtremaDistShapeShape::new();
        kept.load_s2(&shape).unwrap();
        vertices
            .iter()
            .map(|v| {
                kept.load_s1(&v.clone().into()).unwrap();
                kept.perform(&ProgressRange::default()).unwrap();
                kept.value().unwrap()
            })
            .sum()
    });
    for (label, flag) in [
        ("ExtPF MINMAX, init once", ExtFlag::MinMax),
        ("ExtPF MIN, init once", ExtFlag::Min),
    ] {
        run_bench_741(label, expected_sum, || {
            let mut ext = BRepExtremaExtPF::new();
            ext.initialize(&face, flag, ExtAlgo::Grad).unwrap();
            vertices
                .iter()
                .map(|v| {
                    ext.perform(v, &face).unwrap();
                    min_ext_pf_distance(&ext)
                })
                .sum()
        });
    }
}

fn run_bench_741(label: &str, expected_sum: f64, mut f: impl FnMut() -> f64) {
    let mut samples_us = [0.0_f64; 3];
    let mut sum = 0.0;
    for sample in &mut samples_us {
        let start = Instant::now();
        sum = f();
        *sample = start.elapsed().as_secs_f64() * 1e3;
        assert!(
            (sum - expected_sum).abs() <= 1.0e-8,
            "{label}: sum {sum:.9} != {expected_sum:.9}"
        );
    }
    samples_us.sort_by(f64::total_cmp);
    println!(
        "{label:<34} min {:>7.2} us/pt  med {:>7.2} us/pt  sum {sum:.9}",
        samples_us[0], samples_us[1]
    );
}
