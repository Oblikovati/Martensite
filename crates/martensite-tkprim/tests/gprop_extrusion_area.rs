//! Areas of faces on linear-extrusion surfaces against independent closed forms (#700).
//!
//! The side of a prism has the area `height * L`, `L` the length of the swept curve. Each
//! `L` here is computed without Martensite: the ellipse perimeter by the Gauss AGM series,
//! the B-spline length by composite Gauss-Legendre quadrature of the exact segment
//! polynomials. The volumes are `height * A` with `A` the exact enclosed area.
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{
    GeomBSplineCurve, GeomCurve, GeomEllipse, GeomSurfaceOfLinearExtrusion,
};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Direction3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakePrism;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_gprop::BRepGProp;
use std::f64::consts::PI;

fn sq(x: f64) -> f64 {
    x * x
}

const HEIGHT: f64 = 6.;
/// The control polygon of the brep-bench `spline-boss-rim` bean.
const BEAN: [(f64, f64); 8] = [
    (-10., -5.),
    (0., -7.),
    (10., -5.),
    (12., 4.),
    (4., 7.),
    (0., 3.),
    (-4., 7.),
    (-12., 4.),
];
/// The exact area the bean encloses (brep-bench `spline-boss-rim`).
const BEAN_AREA: f64 = 6463. / 30.;

/// The perimeter of an ellipse by the AGM series
/// `P = 2 pi / M(a, b) * (a^2 - sum_n 2^(n-1) c_n^2)`, quadratically convergent.
fn ellipse_perimeter(a: f64, b: f64) -> f64 {
    let (mut an, mut bn) = (a, b);
    let (mut sum, mut weight) = (0.5 * (a * a - b * b), 0.5);
    for _ in 0..8 {
        let c = 0.5 * (an - bn);
        (an, bn) = (0.5 * (an + bn), (an * bn).sqrt());
        weight *= 2.;
        sum += weight * c * c;
    }
    2. * PI / an * (a * a - sum)
}

#[test]
fn ellipse_perimeter_series_matches_the_circle_and_a_known_value() {
    assert!((ellipse_perimeter(5., 5.) - 10. * PI).abs() < 1e-13);
    // Ramanujan's second approximation is good to ~1e-10 relative for b/a = 0.6.
    let h: f64 = sq(4.0_f64 / 16.);
    let ramanujan = PI * 16. * (1. + 3. * h / (10. + (4. - 3. * h).sqrt()));
    assert!((ellipse_perimeter(10., 6.) - ramanujan).abs() < 1e-8 * ramanujan);
}

/// The Gauss-Legendre nodes and weights of order `n` on [-1, 1], by Newton's method on
/// the Legendre recurrence.
fn gauss_legendre(n: usize) -> Vec<(f64, f64)> {
    (1..=n)
        .map(|i| {
            let mut z = martensite_cmath::cos(PI * (i as f64 - 0.25) / (n as f64 + 0.5));
            let mut slope = 1.;
            for _ in 0..100 {
                let (p, dp) = legendre(n, z);
                slope = dp;
                z -= p / dp;
            }
            (z, 2. / ((1. - z * z) * slope * slope))
        })
        .collect()
}

fn legendre(n: usize, z: f64) -> (f64, f64) {
    let (mut p0, mut p1) = (1., z);
    for k in 2..=n {
        let k = k as f64;
        (p0, p1) = (p1, ((2. * k - 1.) * z * p1 - (k - 1.) * p0) / k);
    }
    (p1, n as f64 * (z * p1 - p0) / (z * z - 1.))
}

#[test]
fn gauss_legendre_integrates_degree_2n_minus_1_exactly() {
    let rule = gauss_legendre(5);
    let integral: f64 = rule.iter().map(|(x, w)| w * sq(sq(sq(*x)))).sum();
    assert!((integral - 2. / 9.).abs() < 1e-14);
}

/// The control points `i..i + 3` (cyclic) of segment `i` of the periodic bean.
fn segment_poles(i: usize) -> [(f64, f64); 4] {
    std::array::from_fn(|k| BEAN[(i + k) % BEAN.len()])
}

/// The derivative of a uniform cubic B-spline segment at `t` in [0, 1].
fn segment_derivative(poles: &[(f64, f64); 4], t: f64) -> (f64, f64) {
    let basis = [
        -0.5 * sq(1. - t),
        0.5 * (3. * t * t - 4. * t),
        0.5 * (-3. * t * t + 2. * t + 1.),
        0.5 * t * t,
    ];
    let dx = poles.iter().zip(basis).map(|(p, b)| p.0 * b).sum();
    let dy = poles.iter().zip(basis).map(|(p, b)| p.1 * b).sum();
    (dx, dy)
}

/// `int |C'(t)| dt` over the closed bean: 64 sub-intervals of 20 points per segment.
fn bean_length() -> f64 {
    let rule = gauss_legendre(20);
    let pieces = 64;
    let half = 0.5 / pieces as f64;
    let mut length = 0.;
    for segment in 0..BEAN.len() {
        let poles = segment_poles(segment);
        for piece in 0..pieces {
            let mid = (2 * piece + 1) as f64 * half;
            for (x, w) in &rule {
                let (dx, dy) = segment_derivative(&poles, mid + half * x);
                length += w * half * (dx * dx + dy * dy).sqrt();
            }
        }
    }
    length
}

#[test]
fn bean_length_converges_and_matches_the_brep_bench_value() {
    // brep-bench spline-boss-rim: L = 56.673090177080546.
    assert!((bean_length() - 56.673090177080546).abs() < 1e-11);
}

fn prism_of_curve(curve: Handle<dyn GeomCurve>) -> Shape {
    let edge = BRepBuilderAPIMakeEdge::from_curve(&curve)
        .unwrap()
        .edge()
        .unwrap();
    let wire = BRepBuilderAPIMakeWire::from_edge(&edge)
        .unwrap()
        .wire()
        .unwrap();
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap();
    let mut prism =
        BRepPrimAPIMakePrism::new(&face, Vector3::new(0., 0., HEIGHT), false, true).unwrap();
    prism.shape().unwrap().clone()
}

fn ellipse_prism(a: f64, b: f64) -> Shape {
    let frame = Axis2::new(
        Point3::new(0., 0., 0.),
        Direction3::new(0., 0., 1.).unwrap(),
    )
    .unwrap();
    prism_of_curve(Handle::new(GeomEllipse::new(frame, a, b).unwrap()).into_upcast())
}

fn bean_prism() -> Shape {
    let mut poles = Array1::with_bounds(1, 8).unwrap();
    for (i, (x, y)) in (1..).zip(BEAN) {
        poles.set_value(i, Point3::new(x, y, 0.)).unwrap();
    }
    let mut knots = Array1::with_bounds(1, 9).unwrap();
    let mut mults = Array1::with_bounds(1, 9).unwrap();
    for i in 1..=9 {
        knots.set_value(i, f64::from(i - 1)).unwrap();
        mults.set_value(i, 1).unwrap();
    }
    let curve = GeomBSplineCurve::new(&poles, &knots, &mults, 3, true).unwrap();
    prism_of_curve(Handle::new(curve).into_upcast())
}

/// The summed area of the faces of `shape` on linear-extrusion surfaces.
fn extrusion_side_area(shape: &Shape, eps: Option<f64>) -> f64 {
    let mut explorer = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut area = 0.;
    while explorer.more() {
        let face = topods::face(explorer.current()).unwrap();
        let (surface, _) = BRepTool::surface_with_location(&face).unwrap();
        if surface
            .downcast_ref::<GeomSurfaceOfLinearExtrusion>()
            .is_some()
        {
            area += face_area(&face.into_shape(), eps);
        }
        explorer.next().unwrap();
    }
    area
}

fn face_area(shape: &Shape, eps: Option<f64>) -> f64 {
    let mut props = GProps::new();
    match eps {
        None => BRepGProp::surface_properties(shape, &mut props, false, false).unwrap(),
        Some(eps) => {
            BRepGProp::surface_properties_eps(shape, &mut props, eps, false).unwrap();
        }
    }
    props.mass()
}

fn volume(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::volume_properties(shape, &mut props, false, false, false).unwrap();
    props.mass()
}

fn volume_eps(shape: &Shape, eps: f64) -> (f64, f64) {
    let mut props = GProps::new();
    let error = BRepGProp::volume_properties_eps(shape, &mut props, eps, false, false).unwrap();
    (props.mass(), error)
}

fn assert_relative(observed: f64, expected: f64, target: f64, what: &str) {
    let error = (observed - expected).abs() / expected.abs();
    assert!(
        error <= target,
        "{what}: {observed}, expected {expected}, relative error {error}; expected <= {target}"
    );
}

// #700: the default surface properties gave 305.224 for 306.323986...
#[test]
fn elliptic_prism_side_area_is_height_times_perimeter() {
    let prism = ellipse_prism(10., 6.);
    let side = HEIGHT * ellipse_perimeter(10., 6.);
    assert_relative(
        extrusion_side_area(&prism, None),
        side,
        1e-5,
        "default side area",
    );
    for eps in [1e-7, 1e-9] {
        assert_relative(
            extrusion_side_area(&prism, Some(eps)),
            side,
            eps,
            "adaptive side area",
        );
    }
    let total = side + 2. * PI * 10. * 6.;
    assert_relative(face_area(&prism, Some(1e-9)), total, 1e-9, "prism area");
    assert_relative(volume(&prism), HEIGHT * PI * 60., 1e-9, "prism volume");
    for eps in [1e-6, 1e-9] {
        let (vol, err) = volume_eps(&prism, eps);
        assert!(err.is_finite() && err <= eps, "elliptic vol err {err}");
        assert_relative(vol, HEIGHT * PI * 60., eps, "adaptive elliptic volume");
    }
}

// #700 / #718: the brep-bench spline prism gave a wrong area (#700) and a wrong
// `volume_properties_eps` volume (1279.191 for 1292.6, #718).
#[test]
fn spline_prism_area_follows_greens_theorem_and_its_length() {
    let prism = bean_prism();
    let side = HEIGHT * bean_length();
    assert_relative(
        extrusion_side_area(&prism, None),
        side,
        1e-5,
        "default side area",
    );
    assert_relative(
        extrusion_side_area(&prism, Some(1e-9)),
        side,
        1e-9,
        "adaptive side area",
    );
    let total = side + 2. * BEAN_AREA;
    assert_relative(face_area(&prism, Some(1e-9)), total, 1e-9, "prism area");
    assert_relative(volume(&prism), HEIGHT * BEAN_AREA, 1e-9, "prism volume");
    for eps in [1e-6, 1e-9] {
        let (vol, err) = volume_eps(&prism, eps);
        assert!(err.is_finite() && err <= eps, "bean vol err {err}");
        assert_relative(vol, HEIGHT * BEAN_AREA, eps, "adaptive bean volume");
    }
}
