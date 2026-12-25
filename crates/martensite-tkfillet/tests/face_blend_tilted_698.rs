//! A face-face blend between a plate tilted from the axis of a boss and the boss (#698).
//! No closed form gives this region, so the added volume is checked against an
//! independent quadrature of the rolling-ball region, written here from its definition.
use super::face_blend_698::in_a_solid::{cuboid, face_at, largest_of, valid, volume, z_cylinder};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::topods::Shape;
use martensite_tkfillet::face_blend::{BRepFilletAPIMakeFaceBlend, FaceBlendOptions};
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Axis1, Direction3, Point3, Transform3};
use martensite_tktopalgo::brep_builder_api::{BRepBuilderAPIMakeShape, BRepBuilderAPITransform};

const TILT: f64 = 0.2;
/// The number of angle steps of the quadrature of the tilted corner; the integrand is
/// smooth and periodic in the angle, so the trapezoid rule converges fast.
const ANGLE_STEPS: i32 = 24;
const R: f64 = 2.;
const BOSS: f64 = 5.;

/// A plate (top through the origin, normal (sin, 0, cos) of TILT) and a boss of radius
/// BOSS about Z, with a ring groove (r in [5, 5.5], down to z = -3) between them, so the
/// plate top and the boss side share no edge.
fn tilted_plate_groove_boss() -> Shape {
    let slab = cuboid((-20., -20., -5.), (20., 20., 0.));
    let turn = Transform3::rotation(Axis1::new(Point3::default(), Direction3::Y), TILT).unwrap();
    let slab = BRepBuilderAPITransform::with_shape(&slab, turn, false, false)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    // The groove is cut before the boss is added, so that no edge of the cut splits the
    // boss side where the ball touches it.
    let holed = BRepAlgoAPICut::from_shapes(&slab, &z_cylinder(5.5, -3., 3.))
        .unwrap()
        .shape()
        .to_shape();
    let boss = z_cylinder(BOSS, -4., 10.);
    BRepAlgoAPIFuse::from_shapes(&holed, &boss)
        .unwrap()
        .shape()
        .to_shape()
}

/// The corner between a plate of normal (sin, 0, cos) of a tilt through the origin and a
/// boss of radius BOSS about Z, as seen by a ball of radius R.
#[derive(Clone, Copy)]
struct Corner {
    sin: f64,
    cos: f64,
}

impl Corner {
    fn new(tilt: f64) -> Self {
        let (sin, cos) = martensite_cmath::sincos(tilt);
        Self { sin, cos }
    }

    /// The plate normal.
    fn normal(self) -> [f64; 3] {
        [self.sin, 0., self.cos]
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3)
        .map(|i| (a[i] - b[i]) * (a[i] - b[i]))
        .sum::<f64>()
        .sqrt()
}

/// The point at angle `psi` on the edge of the set of ball centers: the circle of
/// radius BOSS + R about Z on the plate offset by R.
fn center_edge(k: Corner, psi: f64) -> [f64; 3] {
    let (sp, cp) = martensite_cmath::sincos(psi);
    let rho = BOSS + R;
    [rho * cp, rho * sp, (R - k.sin * rho * cp) / k.cos]
}

/// The distance from `p` to the edge of the ball centers: the nearest of 13 samples
/// around the angle of `p`, refined by golden section.
fn distance_to_center_edge(k: Corner, p: [f64; 3]) -> f64 {
    let phi = martensite_cmath::atan2(p[1], p[0]);
    let f = |psi: f64| dist(p, center_edge(k, psi));
    let step = 0.1;
    let best = (-6..=6)
        .map(|i| phi + step * f64::from(i))
        .fold(phi, |b, psi| if f(psi) < f(b) { psi } else { b });
    let (mut a, mut b) = (best - step, best + step);
    let g = 0.5 * (5f64.sqrt() - 1.);
    for _ in 0..24 {
        let (x1, x2) = (b - g * (b - a), a + g * (b - a));
        if f(x1) < f(x2) { b = x2 } else { a = x1 }
    }
    f(0.5 * (a + b))
}

/// Whether `p` is in a ball of radius R whose center fits in the corner: at least
/// BOSS + R from the axis and at least R above the plate. The nearest center is the
/// radial foot on the cylinder of the centers, the normal foot on their plane, or a
/// point of their edge; the cheap feet are tried first.
fn in_a_ball(k: Corner, p: [f64; 3]) -> bool {
    let n = k.normal();
    let (rho, above, axis) = (martensite_cmath::hypot(p[0], p[1]), dot(n, p), BOSS + R);
    if rho >= axis && above >= R {
        return true;
    }
    let radial = [p[0] * axis / rho, p[1] * axis / rho, p[2]];
    if rho < axis && dot(n, radial) >= R && axis - rho < R {
        return true;
    }
    let foot = [0, 1, 2].map(|i| p[i] + (R - above) * n[i]);
    if martensite_cmath::hypot(foot[0], foot[1]) >= axis && (R - above).abs() < R {
        return true;
    }
    distance_to_center_edge(k, p) < R
}

/// Whether `p` is in the blend region: in the corner, and in no ball of radius R that
/// fits in it.
fn in_region(k: Corner, p: [f64; 3]) -> bool {
    martensite_cmath::hypot(p[0], p[1]) >= BOSS && dot(k.normal(), p) >= 0. && !in_a_ball(k, p)
}

/// The height of the region above the plate at radius `rho` and angle `phi`.
fn height(k: Corner, rho: f64, phi: f64) -> f64 {
    let (sp, cp) = martensite_cmath::sincos(phi);
    let z0 = -k.sin / k.cos * rho * cp;
    let at = |z: f64| [rho * cp, rho * sp, z];
    let (mut lo, mut hi) = (z0, z0 + 4. * R / k.cos);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if in_region(k, at(mid)) {
            lo = mid
        } else {
            hi = mid
        }
    }
    lo - z0
}

/// The nodes and weights of the 16-point Gauss-Legendre rule on [-1, 1], by Newton on
/// the Legendre polynomial.
fn gauss_legendre() -> Vec<(f64, f64)> {
    let n = 16;
    (1..=n)
        .map(|i| {
            let mut x = martensite_cmath::cos(
                std::f64::consts::PI * (f64::from(i) - 0.25) / (f64::from(n) + 0.5),
            );
            let mut dp = 0.;
            for _ in 0..100 {
                let (mut p0, mut p1) = (1., x);
                for k in 2..=n {
                    let k = f64::from(k);
                    (p0, p1) = (p1, ((2. * k - 1.) * x * p1 - (k - 1.) * p0) / k);
                }
                dp = f64::from(n) * (x * p1 - p0) / (x * x - 1.);
                x -= p1 / dp;
            }
            (x, 2. / ((1. - x * x) * dp * dp))
        })
        .collect()
}

/// The volume of the region: over the angle by the periodic trapezoid rule, over the
/// radius by composite Gauss-Legendre with rho = BOSS + L s^2, which removes the square
/// root of the height at the boss contact.
fn region_volume(k: Corner, n_phi: i32) -> f64 {
    let (panels, l) = (12, 3. * R);
    let rule = gauss_legendre();
    let mut total = 0.;
    for j in 0..n_phi {
        let phi = 2. * std::f64::consts::PI * f64::from(j) / f64::from(n_phi);
        for panel in 0..panels {
            let (s0, s1) = (
                f64::from(panel) / f64::from(panels),
                f64::from(panel + 1) / f64::from(panels),
            );
            for &(x, w) in &rule {
                let s = 0.5 * (s0 + s1) + 0.5 * (s1 - s0) * x;
                let rho = BOSS + l * s * s;
                total += 0.5 * (s1 - s0) * w * rho * height(k, rho, phi) * 2. * l * s;
            }
        }
    }
    total * 2. * std::f64::consts::PI / f64::from(n_phi)
}

#[test]
fn tilted_plate_and_boss_gain_the_rolling_ball_region() {
    let s = tilted_plate_groove_boss();
    let n = Corner::new(TILT).normal();
    let plate = face_at(&s, Point3::default(), (n[0], n[1], n[2]));
    let boss = largest_of(&s, SurfaceType::Cylinder);
    let made =
        BRepFilletAPIMakeFaceBlend::new(&s, &plate, &boss, R, FaceBlendOptions::default()).unwrap();
    assert!(valid(made.shape()));
    let expected = region_volume(Corner::new(TILT), ANGLE_STEPS);
    let got = volume(made.shape()) - volume(&s);
    assert!((got - expected).abs() < 1e-3, "{got} vs {expected}");
}

#[test]
fn the_quadrature_gives_the_pappus_spandrel_of_an_untilted_plate() {
    // Without tilt the region is a revolution, so one angle step is exact, and the
    // quadrature must give the closed form of the spandrel revolved by Pappus.
    let pi = std::f64::consts::PI;
    let centroid = BOSS + R * (10. - 3. * pi) / (12. - 3. * pi);
    let pappus = R * R * (1. - pi / 4.) * 2. * pi * centroid;
    let got = region_volume(Corner::new(0.), 1);
    // The error of the radial rule at the contact kink is about 4e-6, far below the 1e-3
    // the blend test asks of the kernel.
    assert!((got - pappus).abs() < 1e-5, "{got} vs {pappus}");
}
