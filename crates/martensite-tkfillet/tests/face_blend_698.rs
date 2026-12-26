//! Face-face blends (#698): a rolling-ball blend between two faces that share no edge,
//! checked against the closed-form cylinder of two planes.
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::Handle;
use martensite_tkfillet::blend_func::{ConicRho, SectionLaw};
use martensite_tkfillet::brep_fillet_api::{
    BRepFilletAPIMakeFaceBlend, BallSide, FACE_BLEND_DECLINE, FaceBlend, FaceBlendOptions,
};
use martensite_tkg3d::geom::{GeomCylindricalSurface, GeomGeometry, GeomPlane, GeomSurface};
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::gp::{Axis3, Direction3, Point3, Vector3};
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
    assert!(b.tolerance() < 1e-3, "tol = {}", b.tolerance());
    let contacts = b.contacts().unwrap();
    assert!(contacts[0].get().is_some() && contacts[1].get().is_some());
    let surf = b.surface().unwrap();
    let s = surf.get().unwrap();
    let (u0, u1, v0, v1) = s.bounds();
    let before = s.value(u0, v0).unwrap();
    for (u, v) in [(u0, v0), (u1, v1), (0.5 * (u0 + u1), 0.5 * (v0 + v1))] {
        let p = s.value(u, v).unwrap();
        let d = (martensite_cmath::powi(p.x() - axis_x(0.), 2)
            + martensite_cmath::powi(p.z() - R, 2))
        .sqrt();
        assert!((d - R).abs() < 1e-3, "{p:?} at {d}");
    }
    // Mutating the returned copy must not disturb the published blend.
    s.translate(Vector3::new(100., 0., 0.)).unwrap();
    let fresh = b.surface().unwrap();
    assert!(
        fresh
            .get()
            .unwrap()
            .value(u0, v0)
            .unwrap()
            .distance(&before)
            < 1e-12
    );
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
fn the_range_ends_where_the_contacts_leave_the_shorter_face() {
    // The wall covers y in [2, 8] of the floor's [0, 10]: the projections of the face
    // vertices span [0, 10], but the ball touches both faces only over [2, 8].
    let (s, c) = martensite_cmath::sincos(0.);
    let n = Direction3::new(-c, 0., s).unwrap();
    let wall = plane_face(
        Point3::new(12. + s, 0., c),
        n,
        Direction3::Y,
        (2., 8., -12., 0.),
    );
    let b = FaceBlend::compute(&floor(), &wall, R, FaceBlendOptions::default()).unwrap();
    let expected = std::f64::consts::FRAC_PI_2 * R * 6.;
    let got = area(&b.face().unwrap());
    assert!((got - expected).abs() < 1e-3, "{got} vs {expected}");
}

#[test]
fn plate_and_half_cylinder_selects_the_covered_offset_guide() {
    // Plate z = 0 over x in [5, 16], y in [0, 10] and an upper-right cylindrical arc of
    // radius 5 about the Y axis (u in [0, 1.45]): the offset plane z = 2 meets the offset
    // cylinder x^2 + z^2 = 49 in two parallel lines x = +/- sqrt(45), and only the +x
    // guide is covered by the two trimmed faces.
    let plate = plane_face(
        Point3::new(5., 0., 0.),
        Direction3::Z,
        Direction3::X,
        (0., 11., 0., LENGTH),
    );
    let cyl_frame = Axis3::new(Point3::default(), Direction3::Y, Direction3::Z).unwrap();
    let cyl_surf: Handle<dyn GeomSurface> =
        Handle::new(GeomCylindricalSurface::new(cyl_frame, 5.).unwrap()).into_upcast();
    let half_cyl =
        BRepBuilderAPIMakeFace::from_surface_bounds(&cyl_surf, (0., 1.45, 0., LENGTH), 1e-7)
            .unwrap()
            .face()
            .unwrap();
    let b = FaceBlend::compute(&plate, &half_cyl, R, FaceBlendOptions::default()).unwrap();
    let expected = R * martensite_cmath::acos(2. / 7.) * LENGTH;
    let got = area(&b.face().unwrap());
    assert!((got - expected).abs() < 1e-3, "{got} vs {expected}");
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

/// Face-face blends put into solids, and the solid fixtures the other face-blend tests share.
pub mod in_a_solid {
    use super::*;
    use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
    use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
    use martensite_tkbrep::topexp::Explorer;
    use martensite_tkbrep::topods::{self, Shape};
    use martensite_tkernel::message::ProgressRange;
    use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeChamfer;
    use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
    use martensite_tkg3d::top_abs::ShapeEnum;
    use martensite_tkmath::geom_abs::SurfaceType;
    use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
    use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
    use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;

    /// The box between the corners `a` and `b`.
    pub fn cuboid(a: (f64, f64, f64), b: (f64, f64, f64)) -> Shape {
        BRepPrimAPIMakeBox::from_points(Point3::new(a.0, a.1, a.2), Point3::new(b.0, b.1, b.2))
            .unwrap()
            .shape()
            .unwrap()
            .clone()
    }

    /// The volume of `s`.
    pub fn volume(s: &Shape) -> f64 {
        let mut p = GProps::new();
        BRepGProp::volume_properties(s, &mut p, false, false, false).unwrap();
        p.mass()
    }

    /// Number of shells inside `s` (1 for a solid without trapped internal void cavities).
    pub fn nb_shells(s: &Shape) -> usize {
        let mut count = 0;
        let mut ex = Explorer::new(s, ShapeEnum::Shell, ShapeEnum::Shape).unwrap();
        while ex.more() {
            count += 1;
            ex.next().unwrap();
        }
        count
    }

    /// The largest planar face of `s` whose plane passes through `p` with the normal
    /// `n` (a coplanar face can be split by the booleans that make the solid).
    pub fn face_at(s: &Shape, p: Point3, n: (f64, f64, f64)) -> Face {
        let mut best: Option<(f64, Face)> = None;
        let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
        while ex.more() {
            let f = topods::face(ex.current()).unwrap();
            let a = BRepAdaptorSurface::with_face(&f, true).unwrap();
            if a.get_type().unwrap() == SurfaceType::Plane {
                let pl = a.plane().unwrap();
                let d = pl.axis().direction();
                let o = pl.location();
                let parallel = (d.x() * n.0 + d.y() * n.1 + d.z() * n.2).abs() > 1. - 1e-9;
                let on =
                    ((p.x() - o.x()) * d.x() + (p.y() - o.y()) * d.y() + (p.z() - o.z()) * d.z())
                        .abs()
                        < 1e-9;
                let a = area(&f);
                if parallel && on && best.as_ref().is_none_or(|b| a > b.0) {
                    best = Some((a, f));
                }
            }
            ex.next().unwrap();
        }
        best.map(|b| b.1)
            .unwrap_or_else(|| panic!("no face through {p:?}"))
    }

    /// A floor slab and a wall block with an open through-groove between them, so the floor
    /// top (z = 0, x <= 11.5) and the wall face (x = 12, z >= -1) share no edge.
    fn floor_groove_wall() -> Shape {
        let slab = cuboid((0., 0., -5.), (12., LENGTH, 0.));
        let wall = cuboid((12., 0., -5.), (15., LENGTH, 10.));
        let joined = BRepAlgoAPIFuse::from_shapes(&slab, &wall)
            .unwrap()
            .shape()
            .to_shape();
        let groove = cuboid((11.5, 0., -1.), (12., LENGTH, 0.));
        BRepAlgoAPICut::from_shapes(&joined, &groove)
            .unwrap()
            .shape()
            .to_shape()
    }

    /// Whether `s` passes BRepCheck.
    pub fn valid(s: &Shape) -> bool {
        BRepCheckAnalyzer::new(s, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    }

    #[test]
    fn outside_ball_adds_the_region_between_the_quarter_cylinder_and_the_corner() {
        let s = floor_groove_wall();
        let floor = face_at(&s, Point3::new(5., 5., 0.), (0., 0., 1.));
        let wall = face_at(&s, Point3::new(12., 5., 5.), (1., 0., 0.));
        let made =
            BRepFilletAPIMakeFaceBlend::new(&s, &floor, &wall, R, FaceBlendOptions::default())
                .unwrap();
        assert!(valid(made.shape()));
        assert_eq!(nb_shells(made.shape()), 1);
        assert!(made.blend().tolerance() < 1e-3);
        assert!(!made.modified(&floor).unwrap().is_empty());
        assert!(!made.modified(&wall).unwrap().is_empty());
        assert!(!made.is_deleted(&floor).unwrap());
        assert!(made.generated(&floor).is_ok());
        let added = (1. - std::f64::consts::FRAC_PI_4) * R * R * LENGTH;
        let got = volume(made.shape()) - volume(&s);
        assert!((got - added).abs() < 1e-3, "{got} vs {added}");
    }

    #[test]
    fn g2_and_conic_face_blends_build_valid_solids() {
        let s = floor_groove_wall();
        let floor = face_at(&s, Point3::new(5., 5., 0.), (0., 0., 1.));
        let wall = face_at(&s, Point3::new(12., 5., 5.), (1., 0., 0.));

        let g2_opts = FaceBlendOptions {
            law: SectionLaw::CurvatureContinuous,
            continuity: Continuity::G2,
            ..FaceBlendOptions::default()
        };
        let g2 = BRepFilletAPIMakeFaceBlend::new(&s, &floor, &wall, R, g2_opts).unwrap();
        assert!(valid(g2.shape()) && nb_shells(g2.shape()) == 1);
        // Flat-face quartic G2 section spandrel area is exactly R^2 / 10.
        let g2_expected = 0.1 * R * R * LENGTH;
        let g2_got = volume(g2.shape()) - volume(&s);
        assert!(
            (g2_got - g2_expected).abs() < 1e-3,
            "{g2_got} vs {g2_expected}"
        );

        let conic_opts = FaceBlendOptions {
            law: SectionLaw::Conic(ConicRho::new(0.5).unwrap()),
            continuity: Continuity::G1,
            ..FaceBlendOptions::default()
        };
        let conic = BRepFilletAPIMakeFaceBlend::new(&s, &floor, &wall, R, conic_opts).unwrap();
        assert!(valid(conic.shape()) && nb_shells(conic.shape()) == 1);
        // Parabolic conic (rho = 0.5) spandrel area is exactly R^2 / 6.
        let conic_expected = (R * R / 6.) * LENGTH;
        let conic_got = volume(conic.shape()) - volume(&s);
        assert!(
            (conic_got - conic_expected).abs() < 1e-3,
            "{conic_got} vs {conic_expected}"
        );
    }

    #[test]
    fn inside_ball_removes_the_corner_beyond_a_chamfer() {
        // A 12 x 10 x 12 block with a 1 mm chamfer on the edge x = 12, z = 12: the top and
        // the side share no edge. A 3 mm ball inside removes the square corner of side 3
        // minus the quarter disk, less the chamfer triangle already gone.
        let block = cuboid((0., 0., 0.), (12., LENGTH, 12.));
        let mut ch = BRepFilletAPIMakeChamfer::new(&block).unwrap();
        let mut ex = Explorer::new(&block, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
        while ex.more() {
            let e = topods::edge(ex.current()).unwrap();
            let c = martensite_tkbrep::brep_adaptor::BRepAdaptorCurve::with_edge(&e).unwrap();
            use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
            let m = c
                .value(0.5 * (c.first_parameter().unwrap() + c.last_parameter().unwrap()))
                .unwrap();
            if (m.x() - 12.).abs() < 1e-9 && (m.z() - 12.).abs() < 1e-9 {
                ch.add_with_dist(1., &e).unwrap();
            }
            ex.next().unwrap();
        }
        ch.build(&ProgressRange::default()).unwrap();
        let s = ch.shape().unwrap().clone();
        let top = face_at(&s, Point3::new(5., 5., 12.), (0., 0., 1.));
        let side = face_at(&s, Point3::new(12., 5., 5.), (1., 0., 0.));
        let options = FaceBlendOptions {
            side: BallSide::Inside,
            ..FaceBlendOptions::default()
        };
        let made = BRepFilletAPIMakeFaceBlend::new(&s, &top, &side, 3., options).unwrap();
        assert!(valid(made.shape()) && nb_shells(made.shape()) == 1);
        assert!(!made.modified(&top).unwrap().is_empty());
        assert!(!made.modified(&side).unwrap().is_empty());
        let removed = ((1. - std::f64::consts::FRAC_PI_4) * 9. - 0.5) * LENGTH;
        let got = volume(&s) - volume(made.shape());
        assert!((got - removed).abs() < 1e-3, "{got} vs {removed}");
    }

    /// A cylinder of radius `r` about Z from `z0` to `z1`.
    pub fn z_cylinder(r: f64, z0: f64, z1: f64) -> Shape {
        let frame =
            martensite_tkmath::gp::Axis2::new(Point3::new(0., 0., z0), Direction3::Z).unwrap();
        martensite_tkprim::brep_prim_api::BRepPrimAPIMakeCylinder::with_axes(frame, r, z1 - z0)
            .shape()
            .unwrap()
            .clone()
    }

    /// A round plate (radius 20, top z = 0) and a coaxial boss (radius 5) with a ring
    /// groove between them (r in [5, 5.5], depth 1), so the plate top and the boss side
    /// share no edge.
    fn plate_groove_boss() -> Shape {
        let plate = z_cylinder(20., -5., 0.);
        let boss = z_cylinder(5., -5., 10.);
        let joined = BRepAlgoAPIFuse::from_shapes(&plate, &boss)
            .unwrap()
            .shape()
            .to_shape();
        let ring = BRepAlgoAPICut::from_shapes(&z_cylinder(5.5, -1., 0.), &z_cylinder(5., -2., 1.))
            .unwrap()
            .shape()
            .to_shape();
        BRepAlgoAPICut::from_shapes(&joined, &ring)
            .unwrap()
            .shape()
            .to_shape()
    }

    /// The largest face of `s` of type `kind`: a plane at z = 0 or a cylinder of radius 5.
    pub fn largest_of(s: &Shape, kind: SurfaceType) -> Face {
        let mut best: Option<(f64, Face)> = None;
        let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
        while ex.more() {
            let f = topods::face(ex.current()).unwrap();
            let a = BRepAdaptorSurface::with_face(&f, true).unwrap();
            let same = a.get_type().unwrap() == kind;
            let up = !same
                || match kind {
                    SurfaceType::Plane => a.plane().unwrap().location().z().abs() < 1e-9,
                    _ => (a.cylinder().unwrap().radius() - 5.).abs() < 1e-9,
                };
            let ar = area(&f);
            if same && up && best.as_ref().is_none_or(|b| ar > b.0) {
                best = Some((ar, f));
            }
            ex.next().unwrap();
        }
        best.unwrap().1
    }

    #[test]
    fn plate_and_coaxial_boss_gain_the_torus_spandrel_and_fill_the_closed_groove() {
        let s = plate_groove_boss();
        let plate = largest_of(&s, SurfaceType::Plane);
        let boss = largest_of(&s, SurfaceType::Cylinder);
        let groove_floor = face_at(&s, Point3::new(5.25, 0., -1.), (0., 0., 1.));
        let made =
            BRepFilletAPIMakeFaceBlend::new(&s, &plate, &boss, R, FaceBlendOptions::default())
                .unwrap();
        assert!(valid(made.shape()));
        assert_eq!(nb_shells(made.shape()), 1);
        assert!(made.is_deleted(&groove_floor).unwrap());
        assert!(!made.modified(&plate).unwrap().is_empty());
        assert!(!made.modified(&boss).unwrap().is_empty());
        // The closed ring groove is filled solid (no trapped cavity), plus the Pappus
        // spandrel between the arc and the corner revolved about Z from r = 5.
        let pi = std::f64::consts::PI;
        let centroid = 5. + R * (10. - 3. * pi) / (12. - 3. * pi);
        let spandrel = R * R * (1. - pi / 4.) * 2. * pi * centroid;
        let groove = pi * (5.5 * 5.5 - 5. * 5.) * 1.;
        let added = spandrel + groove;
        let got = volume(made.shape()) - volume(&s);
        assert!((got - added).abs() < 1e-3, "{got} vs {added}");
    }
}
