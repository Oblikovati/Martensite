//! Face-face blends between a plate and a coaxial cone, sphere, or torus (#698). The
//! added volume is checked by Pappus against the area moment of the meridian section of
//! the rolling-ball region (plus the filled closed groove), integrated from its definition.
use super::face_blend_698::in_a_solid::{nb_shells, valid, volume, z_cylinder};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape};
use martensite_tkfillet::face_blend::{BRepFilletAPIMakeFaceBlend, FaceBlend, FaceBlendOptions};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Axis2, Direction3, Point3};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeCone, BRepPrimAPIMakeSphere, BRepPrimAPIMakeTorus,
};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_gprop::BRepGProp;

const R: f64 = 2.;
const PI: f64 = std::f64::consts::PI;

/// The boss in the meridian half-plane (r, z) above the plate z = 0.
#[derive(Clone, Copy)]
enum Boss {
    /// A cone of radius `r0` at z = 0 that narrows upward with the half angle `alpha`.
    Cone { r0: f64, alpha: f64 },
    /// A sphere of radius `radius` about the point (0, `zc`) of the axis.
    Sphere { zc: f64, radius: f64 },
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    martensite_cmath::hypot(a[0] - b[0], a[1] - b[1])
}

impl Boss {
    /// The signed distance of `p` from the boss surface, positive outside the boss.
    fn clearance(self, p: [f64; 2]) -> f64 {
        match self {
            Boss::Cone { r0, alpha } => {
                let (s, c) = martensite_cmath::sincos(alpha);
                (p[0] - r0) * c + p[1] * s
            }
            Boss::Sphere { zc, radius } => dist(p, [0., zc]) - radius,
        }
    }

    /// The nearest point to `p` where the clearance is R.
    fn offset_foot(self, p: [f64; 2]) -> [f64; 2] {
        match self {
            Boss::Cone { alpha, .. } => {
                let (s, c) = martensite_cmath::sincos(alpha);
                let k = R - self.clearance(p);
                [p[0] + k * c, p[1] + k * s]
            }
            Boss::Sphere { zc, radius } => {
                let d = dist(p, [0., zc]);
                let k = (radius + R) / d;
                [p[0] * k, zc + (p[1] - zc) * k]
            }
        }
    }

    /// The corner of the ball centers: clearance R at the height R.
    fn center_corner(self) -> [f64; 2] {
        match self {
            Boss::Cone { r0, alpha } => {
                let (s, c) = martensite_cmath::sincos(alpha);
                [r0 + (R - R * s) / c, R]
            }
            Boss::Sphere { zc, radius } => [
                (martensite_cmath::powi(radius + R, 2) - martensite_cmath::powi(R - zc, 2)).sqrt(),
                R,
            ],
        }
    }

    /// The radii where the height of the region has a kink: the boss contact of the
    /// last ball, the radius where the floor changes from the boss to the plate, and
    /// the plate contact of the last ball (below the corner of the centers).
    fn kinks(self) -> [f64; 3] {
        let c = self.center_corner();
        let (normal, foot) = match self {
            Boss::Cone { r0, alpha } => {
                let (s, k) = martensite_cmath::sincos(alpha);
                ([k, s], r0)
            }
            Boss::Sphere { zc, radius } => {
                let d = dist(c, [0., zc]);
                (
                    [c[0] / d, (c[1] - zc) / d],
                    (radius * radius - zc * zc).sqrt(),
                )
            }
        };
        [c[0] - R * normal[0], foot, c[0]]
    }

    /// The lowest height of the region at the radius `r`: the plate, or the boss above it.
    fn floor(self, r: f64) -> f64 {
        let above = match self {
            Boss::Cone { r0, alpha } => {
                (r0 - r) / martensite_cmath::tan(alpha).max(f64::MIN_POSITIVE)
            }
            Boss::Sphere { zc, radius } if r < radius => zc + (radius * radius - r * r).sqrt(),
            Boss::Sphere { .. } => 0.,
        };
        above.max(0.)
    }
}

/// Whether `p` is in a ball of radius R that fits in the corner: its center at least R
/// above the plate and at the clearance R from the boss. The nearest center is the foot
/// on the height R, the foot on the clearance R, or their corner.
fn in_a_ball(boss: Boss, p: [f64; 2]) -> bool {
    let fits = |c: [f64; 2]| c[1] >= R && boss.clearance(c) >= R - 1e-12;
    if fits(p) {
        return true;
    }
    let up = [p[0], R];
    if fits(up) && (R - p[1]).abs() < R {
        return true;
    }
    let side = boss.offset_foot(p);
    if side[1] >= R && dist(p, side) < R {
        return true;
    }
    dist(p, boss.center_corner()) < R
}

fn in_region(boss: Boss, p: [f64; 2]) -> bool {
    p[1] >= 0. && boss.clearance(p) >= 0. && !in_a_ball(boss, p)
}

/// The height of the region at the radius `r`, by bisection above its floor.
fn height(boss: Boss, r: f64) -> f64 {
    let z0 = boss.floor(r);
    if !in_region(boss, [r, z0 + 1e-9]) {
        return 0.;
    }
    let (mut lo, mut hi) = (z0, z0 + 3. * R);
    for _ in 0..55 {
        let mid = 0.5 * (lo + hi);
        if in_region(boss, [r, mid]) {
            lo = mid
        } else {
            hi = mid
        }
    }
    lo - z0
}

/// The 16-point Gauss-Legendre rule on [-1, 1], shared with the tilted face-blend test.
pub(super) fn gauss_legendre() -> Vec<(f64, f64)> {
    let n = 16;
    (1..=n)
        .map(|i| {
            let mut x = martensite_cmath::cos(PI * (f64::from(i) - 0.25) / (f64::from(n) + 0.5));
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

/// The moment about the axis of the meridian section over `[a, b]` in r, by composite
/// Gauss-Legendre with `r = a + (b - a) s^2`, which removes the square root of the
/// height where the arc meets a vertical boss at `a`.
fn moment_over(boss: Boss, (a, b): (f64, f64), rule: &[(f64, f64)]) -> f64 {
    let (panels, l) = (16, b - a);
    let mut moment = 0.;
    for k in 0..panels {
        let (s0, s1) = (
            f64::from(k) / f64::from(panels),
            f64::from(k + 1) / f64::from(panels),
        );
        for &(x, w) in rule {
            let s = 0.5 * (s0 + s1) + 0.5 * (s1 - s0) * x;
            let r = a + l * s * s;
            moment += 0.5 * (s1 - s0) * w * r * height(boss, r) * 2. * l * s;
        }
    }
    moment
}

/// The volume of the region by Pappus: 2 pi times the moment of its meridian section
/// about the axis, split at the kinks of its height so that each piece is smooth.
fn region_volume(boss: Boss) -> f64 {
    let rule = gauss_legendre();
    let [inner, foot, outer] = boss.kinks();
    let (a, b) = (inner.min(foot), inner.max(foot));
    2. * PI * (moment_over(boss, (a, b), &rule) + moment_over(boss, (b, outer), &rule))
}

/// The largest face of `s` of type `kind`, with a plane only at z = 0.
fn largest(s: &Shape, kind: SurfaceType) -> Face {
    let mut best: Option<(f64, Face)> = None;
    let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let f = topods::face(ex.current()).unwrap();
        ex.next().unwrap();
        let a = BRepAdaptorSurface::with_face(&f, true).unwrap();
        let level =
            kind != SurfaceType::Plane || a.plane().is_ok_and(|p| p.location().z().abs() < 1e-9);
        let mut p = GProps::new();
        BRepGProp::surface_properties(&f, &mut p, false, false).unwrap();
        if a.get_type().unwrap() == kind && level && best.as_ref().is_none_or(|b| p.mass() > b.0) {
            best = Some((p.mass(), f));
        }
    }
    best.unwrap().1
}

/// A round plate (top z = 0) with a hole of radius `hole` down to z = -3, and `boss`
/// fused in it, so the plate top and the boss share no edge.
fn plate_with(boss: &Shape, hole: f64) -> Shape {
    let plate = BRepAlgoAPICut::from_shapes(&z_cylinder(20., -5., 0.), &z_cylinder(hole, -3., 1.))
        .unwrap()
        .shape()
        .to_shape();
    BRepAlgoAPIFuse::from_shapes(&plate, boss)
        .unwrap()
        .shape()
        .to_shape()
}

/// The volume the blend of R between the plate top and the boss face of `kind` adds.
fn added_volume(s: &Shape, kind: SurfaceType) -> f64 {
    let (plate, boss) = (largest(s, SurfaceType::Plane), largest(s, kind));
    let made =
        BRepFilletAPIMakeFaceBlend::new(s, &plate, &boss, R, FaceBlendOptions::default()).unwrap();
    assert!(valid(made.shape()));
    assert_eq!(nb_shells(made.shape()), 1);
    volume(made.shape()) - volume(s)
}

#[test]
fn the_meridian_quadrature_gives_the_pappus_spandrel_of_a_cylinder() {
    // A cone without angle is the cylinder of radius 5, whose spandrel has a closed form.
    let boss = Boss::Cone { r0: 5., alpha: 0. };
    let centroid = 5. + R * (10. - 3. * PI) / (12. - 3. * PI);
    let pappus = R * R * (1. - PI / 4.) * 2. * PI * centroid;
    let got = region_volume(boss);
    assert!((got - pappus).abs() < 1e-5, "{got} vs {pappus}");
}

/// The plate with a hole of radius 6.2 and a cone boss of radius `r0` at z = 0 that
/// narrows upward with the half angle `alpha`, from z = -4 to z = 8.
fn plate_and_cone(r0: f64, alpha: f64) -> Shape {
    let t = martensite_cmath::tan(alpha);
    let frame = Axis2::new(Point3::new(0., 0., -4.), Direction3::Z).unwrap();
    let cone = BRepPrimAPIMakeCone::with_axes(frame, r0 + 4. * t, r0 - 8. * t, 12.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    plate_with(&cone, 6.2)
}

#[test]
fn plate_and_coaxial_cone_blend_has_the_pappus_area_of_its_arc() {
    // The arc of the section turns by pi/2 - alpha about the center at the radius rc,
    // so by Pappus the blend face has the area 2 pi R (rc (pi/2 - alpha) + R (sin - 1)).
    let (r0, alpha) = (5., 0.3);
    let s = plate_and_cone(r0, alpha);
    let (plate, boss) = (
        largest(&s, SurfaceType::Plane),
        largest(&s, SurfaceType::Cone),
    );
    let blend = FaceBlend::compute(&plate, &boss, R, FaceBlendOptions::default()).unwrap();
    let (sn, cs) = martensite_cmath::sincos(alpha);
    let rc = r0 + R * (1. - sn) / cs;
    let expected = 2. * PI * R * (rc * (PI / 2. - alpha) + R * (sn - 1.));
    let mut p = GProps::new();
    BRepGProp::surface_properties(&blend.face().unwrap(), &mut p, false, false).unwrap();
    assert!(
        (p.mass() - expected).abs() < 1e-3,
        "{} vs {expected}",
        p.mass()
    );
}

#[test]
fn plate_and_coaxial_cone_gain_the_revolved_spandrel_and_fill_the_closed_groove() {
    let (r0, alpha) = (5., 0.3);
    let s = plate_and_cone(r0, alpha);
    let r_bot = r0 + 3. * martensite_cmath::tan(alpha);
    let groove = PI * 3. * (6.2 * 6.2 - (r0 * r0 + r0 * r_bot + r_bot * r_bot) / 3.);
    let expected = region_volume(Boss::Cone { r0, alpha }) + groove;
    let got = added_volume(&s, SurfaceType::Cone);
    assert!((got - expected).abs() < 1e-3, "{got} vs {expected}");
}

#[test]
fn plate_and_sphere_on_the_axis_gain_the_revolved_spandrel_and_fill_the_closed_groove() {
    let (zc, radius) = (-2., 6.);
    let sphere = BRepPrimAPIMakeSphere::at_center(Point3::new(0., 0., zc), radius)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let s = plate_with(&sphere, 6.3);
    let (u0, u1) = (-3. - zc, 0. - zc);
    let sphere_zone = PI * (radius * radius * (u1 - u0) - (u1 * u1 * u1 - u0 * u0 * u0) / 3.);
    let groove = PI * 3. * 6.3 * 6.3 - sphere_zone;
    let expected = region_volume(Boss::Sphere { zc, radius }) + groove;
    let got = added_volume(&s, SurfaceType::Sphere);
    assert!((got - expected).abs() < 1e-3, "{got} vs {expected}");
}

#[test]
fn plate_and_coaxial_torus_selects_the_outer_offset_guide() {
    // A plate annulus (r in [11.5, 20], z = 0) and a coaxial torus (R1 = 8, R2 = 3, z = 0):
    // the offset plane z = 2 meets the offset torus (R1 = 8, R2 = 5) in two concentric
    // circles r = 8 +/- sqrt(21); only the outer circle has its plate contact on the annulus.
    let plate_solid =
        BRepAlgoAPICut::from_shapes(&z_cylinder(20., -5., 0.), &z_cylinder(11.5, -3., 1.))
            .unwrap()
            .shape()
            .to_shape();
    let torus_solid = BRepPrimAPIMakeTorus::with_axes(
        Axis2::new(Point3::default(), Direction3::Z).unwrap(),
        8.,
        3.,
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone();
    let plate = largest(&plate_solid, SurfaceType::Plane);
    let torus = largest(&torus_solid, SurfaceType::Torus);
    let blend = FaceBlend::compute(&plate, &torus, R, FaceBlendOptions::default()).unwrap();
    let rc = 8. + 21.0_f64.sqrt();
    let sin_a = 2. / 5.;
    let alpha = martensite_cmath::asin(sin_a);
    let expected = 2. * PI * R * (rc * (PI / 2. - alpha) + R * (sin_a - 1.));
    let mut p = GProps::new();
    BRepGProp::surface_properties(&blend.face().unwrap(), &mut p, false, false).unwrap();
    assert!(
        (p.mass() - expected).abs() < 1e-3,
        "{} vs {expected}",
        p.mass()
    );
}
