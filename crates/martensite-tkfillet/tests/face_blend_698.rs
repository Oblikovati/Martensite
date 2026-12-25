//! Face-face blends (#698): a rolling-ball blend between two faces that share no edge,
//! checked against the closed-form cylinder of two planes.
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::Handle;
use martensite_tkfillet::blend_func::SectionLaw;
use martensite_tkfillet::face_blend::{FACE_BLEND_DECLINE, FaceBlend, FaceBlendOptions};
use martensite_tkg3d::geom::{GeomPlane, GeomSurface};
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis3, Direction3, Point3};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeFace;
use martensite_tktopalgo::brep_gprop::BRepGProp;

const R: f64 = 2.;
const LENGTH: f64 = 10.;

/// A planar face of normal `n` and X direction `x` through `origin`, on `bounds`.
fn plane_face(origin: Point3, n: Direction3, x: Direction3, bounds: (f64, f64, f64, f64)) -> Face {
    let frame = Axis3::new(origin, n, x).unwrap();
    let s: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(frame)).into_upcast();
    BRepBuilderAPIMakeFace::from_surface_bounds(&s, bounds, 1e-7)
        .unwrap()
        .face()
        .unwrap()
}

/// The floor `z = 0`, `x in [0, 12]`, `y in [0, 10]`, normal +Z.
fn floor() -> Face {
    plane_face(
        Point3::default(),
        Direction3::Z,
        Direction3::X,
        (0., 12., 0., LENGTH),
    )
}

/// A wall through `x = 12` leaning by `tilt` from the vertical, facing the floor, that
/// starts 1 above it: it shares no edge (and no point) with the floor.
fn wall(tilt: f64) -> Face {
    let (s, c) = martensite_cmath::sincos(tilt);
    // Normal (-cos, 0, sin): the wall leans away from the floor by `tilt`.
    let n = Direction3::new(-c, 0., s).unwrap();
    let origin = Point3::new(12. + s, 0., c);
    // V runs along n x Y, down the wall, so the wall spans v in [-12, 0].
    plane_face(origin, n, Direction3::Y, (0., LENGTH, -12., 0.))
}

fn area(face: &Face) -> f64 {
    let mut p = GProps::new();
    BRepGProp::surface_properties(face, &mut p, false, false).unwrap();
    p.mass()
}

/// The ball center of a floor and a wall leaning by `tilt`: at height R, at distance R
/// from the wall plane (closed form).
fn axis_x(tilt: f64) -> f64 {
    let (s, c) = martensite_cmath::sincos(tilt);
    // The wall plane: -c (x - 12) + s z = 0, offset by R toward the floor side.
    12. + (s * R - R) / c
}

fn blend(tilt: f64, law: SectionLaw) -> FaceBlend {
    let options = FaceBlendOptions {
        law,
        ..FaceBlendOptions::default()
    };
    FaceBlend::compute(&floor(), &wall(tilt), R, options).unwrap()
}

#[test]
fn vertical_wall_gives_a_quarter_cylinder_of_the_radius() {
    let b = blend(0., SectionLaw::Circular);
    let face = b.face().unwrap();
    let expected = std::f64::consts::FRAC_PI_2 * R * LENGTH;
    assert!(
        (area(&face) - expected).abs() < 1e-3,
        "{} vs {expected}",
        area(&face)
    );
    let s = b.surface.get().unwrap();
    let (u0, u1, v0, v1) = s.bounds();
    for (u, v) in [(u0, v0), (u1, v1), (0.5 * (u0 + u1), 0.5 * (v0 + v1))] {
        let p = s.value(u, v).unwrap();
        let d = (martensite_cmath::powi(p.x() - axis_x(0.), 2)
            + martensite_cmath::powi(p.z() - R, 2))
        .sqrt();
        assert!((d - R).abs() < 1e-3, "{p:?} at {d}");
    }
}

#[test]
fn leaning_wall_gives_the_arc_of_the_opening_angle() {
    let tilt = 0.3;
    let b = blend(tilt, SectionLaw::Circular);
    // The faces open by pi/2 + tilt, so the arc spans pi - (pi/2 + tilt).
    let expected = (std::f64::consts::FRAC_PI_2 - tilt) * R * LENGTH;
    let got = area(&b.face().unwrap());
    assert!((got - expected).abs() < 1e-3, "{got} vs {expected}");
}

#[test]
fn curvature_continuous_face_blend_walks_the_same_guide() {
    let b = blend(0., SectionLaw::CurvatureContinuous);
    let got = area(&b.face().unwrap());
    // A G2 section is longer than the arc it replaces and shorter than the two legs.
    assert!(
        got > std::f64::consts::FRAC_PI_2 * R * LENGTH && got < 2. * R * LENGTH,
        "{got}"
    );
}

#[test]
fn parallel_faces_too_far_apart_are_declined_by_name() {
    let top = plane_face(
        Point3::new(0., 0., 10.),
        Direction3::new(0., 0., -1.).unwrap(),
        Direction3::X,
        (0., 12., 0., LENGTH),
    );
    let error = FaceBlend::compute(&floor(), &top, R, FaceBlendOptions::default()).unwrap_err();
    assert!(
        format!("{error:?}").contains(FACE_BLEND_DECLINE),
        "{error:?}"
    );
    let error =
        FaceBlend::compute(&floor(), &wall(0.), -1., FaceBlendOptions::default()).unwrap_err();
    assert!(
        format!("{error:?}").contains(FACE_BLEND_DECLINE),
        "{error:?}"
    );
}
