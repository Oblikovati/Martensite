//! Section laws of the edge blend (#698): circular, conic of fullness rho and curvature
//! continuous (G2), checked on a 20 mm box with a 5 mm blend against closed-form areas
//! and the border curvature.
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Face, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::blend_func::{ConicRho, SECTION_LAW_DECLINE, SectionLaw};
use martensite_tkfillet::brep_fillet_api::{BRepFilletAPILocalOperation, BRepFilletAPIMakeFillet};
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::{Shape as Continuity, SurfaceType};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

const SIDE: f64 = 20.;
const RADIUS: f64 = 5.;

fn cube() -> Shape {
    BRepPrimAPIMakeBox::from_sizes(SIDE, SIDE, SIDE)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn faces_of(s: &Shape) -> Vec<Face> {
    let mut out = Vec::new();
    let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        out.push(topods::face(ex.current()).unwrap());
        ex.next().unwrap();
    }
    out
}

fn first_edge(s: &Shape) -> Edge {
    let ex = Explorer::new(s, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    topods::edge(ex.current()).unwrap()
}

/// The blend of one edge of the cube with `law`, Polynomial sections and G2 internal
/// continuity, as in the reproduction of #698.
fn blended(law: SectionLaw) -> Shape {
    let s = cube();
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Polynomial).unwrap();
    api.set_continuity(Continuity::G2, 1e-2);
    api.add_with_radius(RADIUS, &first_edge(&s)).unwrap();
    api.set_section_law(law.clone(), 1).unwrap();
    api.build(&ProgressRange::default()).unwrap();
    assert!(
        api.is_done(),
        "blend of {law:?} not done: {:?} faulty {}",
        api.stripe_status(1),
        api.nb_faulty_contours()
    );
    api.shape().unwrap().clone()
}

fn volume(s: &Shape) -> f64 {
    let mut p = GProps::new();
    BRepGProp::volume_properties(s, &mut p, false, false, false).unwrap();
    p.mass()
}

fn is_valid(s: &Shape) -> bool {
    BRepCheckAnalyzer::new(s, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap()
}

/// The area between a planar quartic Bezier curve and the corner at the origin,
/// `1/2 \int (x y' - y x') dt` by 5-point Gauss-Legendre (exact for degree 9).
fn quartic_corner_area(b: [(f64, f64); 5]) -> f64 {
    const NODES: [(f64, f64); 5] = [
        (0., 0.568_888_888_888_888_9),
        (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
        (0.906_179_845_938_664, 0.236_926_885_056_189_1),
    ];
    let bern = |t: f64| {
        [
            martensite_cmath::powi(1. - t, 4),
            4. * t * martensite_cmath::powi(1. - t, 3),
            6. * t * t * martensite_cmath::powi(1. - t, 2),
            4. * martensite_cmath::powi(t, 3) * (1. - t),
            martensite_cmath::powi(t, 4),
        ]
    };
    let dbern = |t: f64| {
        [
            -4. * martensite_cmath::powi(1. - t, 3),
            4. * martensite_cmath::powi(1. - t, 2) * (1. - 4. * t),
            12. * t * (1. - t) * (1. - 2. * t),
            4. * t * t * (3. - 4. * t),
            4. * martensite_cmath::powi(t, 3),
        ]
    };
    let mut area = 0.;
    for (x, w) in NODES {
        let t = 0.5 * (x + 1.);
        let (p, d) = (bern(t), dbern(t));
        let at = |c: [f64; 5]| -> f64 { c.iter().zip(b).map(|(k, q)| k * q.0).sum() };
        let bt = |c: [f64; 5]| -> f64 { c.iter().zip(b).map(|(k, q)| k * q.1).sum() };
        area += 0.5 * w * 0.5 * (at(p) * bt(d) - bt(p) * at(d));
    }
    area.abs()
}

/// The blend faces of `s`: the faces that are not planes.
fn blend_faces(s: &Shape) -> Vec<BRepAdaptorSurface> {
    faces_of(s)
        .into_iter()
        .map(|f| BRepAdaptorSurface::with_face(&f, true).unwrap())
        .filter(|a| a.get_type().unwrap() != SurfaceType::Plane)
        .collect()
}

/// The principal curvatures at `(u, v)`, `(H - s, H + s)` in absolute value, sorted.
fn abs_principal_curvatures(a: &BRepAdaptorSurface, u: f64, v: f64) -> [f64; 2] {
    let d = a.d2(u, v).unwrap();
    let n = d.d1u.crossed(d.d1v).normalized().unwrap();
    let (e, f, g) = (d.d1u.dot(d.d1u), d.d1u.dot(d.d1v), d.d1v.dot(d.d1v));
    let (l, m, nn) = (d.d2u.dot(n), d.d2uv.dot(n), d.d2v.dot(n));
    let den = e * g - f * f;
    let (k, h) = (
        (l * nn - m * m) / den,
        (e * nn - 2. * f * m + g * l) / (2. * den),
    );
    let s = (h * h - k).max(0.).sqrt();
    let mut out = [(h - s).abs(), (h + s).abs()];
    out.sort_by(f64::total_cmp);
    out
}

/// The curvature at the middle of each border of `a` where the blend is tangent to a
/// face of the cube (its normal is along an axis).
fn tangent_border_curvatures(a: &BRepAdaptorSurface) -> Vec<f64> {
    let (u0, u1) = (
        a.first_u_parameter().unwrap(),
        a.last_u_parameter().unwrap(),
    );
    let (v0, v1) = (
        a.first_v_parameter().unwrap(),
        a.last_v_parameter().unwrap(),
    );
    let (um, vm) = (0.5 * (u0 + u1), 0.5 * (v0 + v1));
    let mut out = Vec::new();
    for (u, v) in [(u0, vm), (u1, vm), (um, v0), (um, v1)] {
        let d = a.d1(u, v).unwrap();
        let n = d.d1u.crossed(d.d1v).normalized().unwrap();
        let along_axis = [n.x(), n.y(), n.z()].iter().any(|c| c.abs() > 1. - 1e-9);
        if along_axis {
            out.push(abs_principal_curvatures(a, u, v)[1]);
        }
    }
    out
}

#[test]
fn circular_blend_border_has_the_curvature_of_the_radius() {
    let s = blended(SectionLaw::Circular);
    let faces = blend_faces(&s);
    let ks: Vec<f64> = faces.iter().flat_map(tangent_border_curvatures).collect();
    assert_eq!(ks.len(), 2, "{ks:?}");
    assert!(ks.iter().all(|k| (k - 1. / RADIUS).abs() < 1e-6), "{ks:?}");
    let removed = (1. - std::f64::consts::FRAC_PI_4) * RADIUS * RADIUS * SIDE;
    assert!(
        (volume(&s) - (martensite_cmath::powi(SIDE, 3) - removed)).abs() < 1e-6,
        "{}",
        volume(&s)
    );
}

#[test]
fn curvature_continuous_blend_is_flat_at_its_planar_borders() {
    let s = blended(SectionLaw::CurvatureContinuous);
    assert!(is_valid(&s));
    let faces = blend_faces(&s);
    assert_eq!(faces.len(), 1);
    let ks = tangent_border_curvatures(&faces[0]);
    assert_eq!(ks.len(), 2, "{ks:?}");
    assert!(ks.iter().all(|k| k.abs() < 1e-6), "{ks:?}");
    let poles = [
        (RADIUS, 0.),
        (RADIUS / 2., 0.),
        (0., 0.),
        (0., RADIUS / 2.),
        (0., RADIUS),
    ];
    let removed = quartic_corner_area(poles) * SIDE;
    let got = volume(&s);
    assert!(
        (got - (martensite_cmath::powi(SIDE, 3) - removed)).abs() < 1e-3,
        "{got} vs {}",
        martensite_cmath::powi(SIDE, 3) - removed
    );
}

#[test]
fn parabolic_conic_blend_removes_a_third_of_the_corner_triangle() {
    let s = blended(SectionLaw::Conic(ConicRho::new(0.5).unwrap()));
    assert!(is_valid(&s));
    // The parabolic segment is 2/3 of the tangent triangle, so 1/3 of it is removed.
    let removed = RADIUS * RADIUS / 2. / 3. * SIDE;
    let got = volume(&s);
    assert!(
        (got - (martensite_cmath::powi(SIDE, 3) - removed)).abs() < 1e-3,
        "{got}"
    );
}

#[test]
fn fuller_conic_removes_less_than_a_flatter_one() {
    let full = volume(&blended(SectionLaw::Conic(ConicRho::new(0.8).unwrap())));
    let flat = volume(&blended(SectionLaw::Conic(ConicRho::new(0.2).unwrap())));
    assert!(full > flat, "{full} {flat}");
}

#[test]
fn a_law_on_a_missing_contour_is_out_of_range() {
    let s = cube();
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Rational).unwrap();
    let error = api
        .set_section_law(SectionLaw::CurvatureContinuous, 1)
        .unwrap_err();
    assert!(format!("{error:?}").contains("contour 1"), "{error:?}");
    assert!(SECTION_LAW_DECLINE.starts_with("ChFi3d_"));
}

/// `set_continuity(G2)` asked for a continuity the sweep approximation does not know
/// (it knows C0, C1 and C2), so every walked blend failed; it now means C2, which
/// implies G2 (#698, step 1 of the reproduction).
#[test]
fn geometric_internal_continuity_walks_as_its_parametric_counterpart() {
    for conti in [Continuity::G1, Continuity::G2] {
        let s = cube();
        let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Polynomial).unwrap();
        api.set_continuity(conti, 1e-2);
        api.add_with_radii(4., 5., &first_edge(&s)).unwrap();
        api.build(&ProgressRange::default()).unwrap();
        assert!(api.is_done(), "{conti:?}: {:?}", api.stripe_status(1));
        assert!(is_valid(api.shape().unwrap()));
    }
}

/// Half of a sphere of radius 10 with its true equator edge (circle parallel to the XY
/// plane, excluding the meridian seam circle whose start point also sits at `z = 0`, #702).
fn hemisphere_and_equator(upper: bool) -> (Shape, Edge) {
    use martensite_tkprim::brep_prim::BRepPrimOneAxis;
    let (v1, v2) = if upper {
        (0., std::f64::consts::FRAC_PI_2)
    } else {
        (-std::f64::consts::FRAC_PI_2, 0.)
    };
    let mut maker =
        martensite_tkprim::brep_prim_api::BRepPrimAPIMakeSphere::with_latitudes(10., v1, v2)
            .unwrap();
    let equator = if upper {
        maker.sphere().bottom_edge().unwrap()
    } else {
        maker.sphere().top_edge().unwrap()
    };
    (maker.shape().unwrap().clone(), equator)
}

#[test]
fn curvature_continuous_blend_takes_the_sphere_curvature_at_its_border() {
    for upper in [false, true] {
        let (s, equator) = hemisphere_and_equator(upper);
        let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Polynomial).unwrap();
        api.add_with_radius(2., &equator).unwrap();
        assert_eq!(api.nb_contours(), 1, "upper={upper}");
        api.set_section_law(SectionLaw::CurvatureContinuous, 1)
            .unwrap();
        api.build(&ProgressRange::default()).unwrap();
        assert!(api.is_done(), "upper={upper}: {:?}", api.stripe_status(1));
        let out = api.shape().unwrap().clone();
        assert!(is_valid(&out), "upper={upper}");
        let blends: Vec<BRepAdaptorSurface> = faces_of(&out)
            .into_iter()
            .map(|f| BRepAdaptorSurface::with_face(&f, true).unwrap())
            .filter(|a| {
                !matches!(
                    a.get_type().unwrap(),
                    SurfaceType::Plane | SurfaceType::Sphere
                )
            })
            .collect();
        assert!(!blends.is_empty(), "upper={upper}");
        let mut borders = Vec::new();
        for a in &blends {
            let (u0, u1) = (
                a.first_u_parameter().unwrap(),
                a.last_u_parameter().unwrap(),
            );
            let (v0, v1) = (
                a.first_v_parameter().unwrap(),
                a.last_v_parameter().unwrap(),
            );
            let (um, vm) = (0.5 * (u0 + u1), 0.5 * (v0 + v1));
            for (u, v) in [(u0, vm), (u1, vm), (um, v0), (um, v1)] {
                let p = a.value(u, v).unwrap();
                let on_sphere = ((martensite_cmath::powi(p.x(), 2)
                    + martensite_cmath::powi(p.y(), 2)
                    + martensite_cmath::powi(p.z(), 2))
                .sqrt()
                    - 10.)
                    .abs()
                    < 1e-4;
                let on_disk = p.z().abs() < 1e-4;
                if on_sphere || on_disk {
                    borders.push((on_sphere, abs_principal_curvatures(a, u, v)));
                }
            }
        }
        assert!(
            borders.iter().any(|b| b.0) && borders.iter().any(|b| !b.0),
            "upper={upper} {borders:?}"
        );
        for (on_sphere, k) in borders {
            let want = if on_sphere { 0.1 } else { 0. };
            assert!(
                k.iter().all(|k| (k - want).abs() < 1e-3),
                "upper={upper} {on_sphere} {k:?}"
            );
        }
    }
}

#[test]
fn new_blend_public_types_are_send_and_sync() {
    use martensite_tkfillet::face_blend::{
        BRepFilletAPIMakeFaceBlend, BallSide, FaceBlend, FaceBlendOptions,
    };
    fn assert_shared<T: Send + Sync>() {}
    assert_shared::<ConicRho>();
    assert_shared::<SectionLaw>();
    assert_shared::<BallSide>();
    assert_shared::<FaceBlendOptions>();
    assert_shared::<FaceBlend>();
    assert_shared::<BRepFilletAPIMakeFaceBlend>();
}

#[test]
fn upper_and_lower_hemisphere_equators_give_symmetric_fillets_and_seam_gives_zero_contours() {
    use martensite_tkprim::brep_prim::BRepPrimOneAxis;
    let mut upper_maker = martensite_tkprim::brep_prim_api::BRepPrimAPIMakeSphere::with_latitudes(
        10.,
        0.,
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    let upper_seam = upper_maker.sphere().end_edge().unwrap();
    let upper_pole = upper_maker.sphere().top_edge().unwrap();
    let upper_shape = upper_maker.shape().unwrap().clone();
    // Regression guard for #702: the meridian seam (`Continuity::CN`) and degenerated pole
    // are not sharp contour edges, while the true equator (`bottom_edge`) gives 1 contour
    // matching the lower hemisphere by reflection symmetry across z = 0.
    let mut seam_api = BRepFilletAPIMakeFillet::new(&upper_shape, FilletShape::Rational).unwrap();
    seam_api.add_with_radius(2., &upper_seam).unwrap();
    seam_api.add_with_radius(2., &upper_pole).unwrap();
    assert_eq!(seam_api.nb_contours(), 0);

    let (lower, lower_eq) = hemisphere_and_equator(false);
    let (upper, upper_eq) = hemisphere_and_equator(true);
    let mut volumes = [0.; 2];
    for (idx, (shape, edge)) in [(&lower, &lower_eq), (&upper, &upper_eq)]
        .into_iter()
        .enumerate()
    {
        let mut api = BRepFilletAPIMakeFillet::new(shape, FilletShape::Rational).unwrap();
        api.add_with_radius(2., edge).unwrap();
        assert_eq!(api.nb_contours(), 1);
        api.build(&ProgressRange::default()).unwrap();
        assert!(api.is_done(), "idx={idx}: {:?}", api.stripe_status(1));
        let out = api.shape().unwrap().clone();
        assert!(is_valid(&out), "idx={idx}");
        volumes[idx] = volume(&out);
    }
    assert!(
        (volumes[0] - volumes[1]).abs() < 1e-4,
        "upper vs lower hemisphere fillet volumes differ: {volumes:?}"
    );
}

#[test]
fn three_curvature_continuous_blends_meet_at_a_filled_corner() {
    use martensite_tkbrep::topexp;
    let s = cube();
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Polynomial).unwrap();
    let ex = Explorer::new(&s, ShapeEnum::Vertex, ShapeEnum::Shape).unwrap();
    let corner = topods::vertex(ex.current()).unwrap();
    let mut ee = Explorer::new(&s, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    let mut nb = 0;
    while ee.more() {
        let e = topods::edge(ee.current()).unwrap();
        let (a, b) = topexp::vertices(&e, false);
        if a.is_same(&corner) || b.is_same(&corner) {
            api.add_with_radius(RADIUS, &e).unwrap();
        }
        ee.next().unwrap();
    }
    for ic in 1..=api.nb_contours() {
        api.set_section_law(SectionLaw::CurvatureContinuous, ic)
            .unwrap();
        nb += 1;
    }
    assert_eq!(nb, 3);
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "{:?}", api.stripe_status(1));
    let out = api.shape().unwrap().clone();
    assert!(is_valid(&out));
    // Each edge loses at most the corner square and keeps at least the blend region.
    let got = volume(&out);
    assert!(
        got < martensite_cmath::powi(SIDE, 3)
            && got > martensite_cmath::powi(SIDE, 3) - 3. * RADIUS * RADIUS * SIDE,
        "{got}"
    );
}

#[test]
fn non_circular_law_hitting_a_restriction_returns_section_law_decline() {
    use martensite_tkbrep::brep::BRepTool;
    use martensite_tkbrep::topexp;
    // A thin slab (height 3) blended on a top horizontal edge with radius 5 overflows the
    // 3 mm vertical side face onto its bottom sharp edge (a restriction), where non-circular
    // section laws must decline explicitly through `build()` (#698).
    let slab = BRepPrimAPIMakeBox::from_sizes(SIDE, SIDE, 3.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let mut ex = Explorer::new(&slab, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    let mut top_edge = None;
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        let (v1, v2) = topexp::vertices(&e, false);
        let (p1, p2) = (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap());
        if (p1.z() - 3.).abs() < 1e-9 && (p2.z() - 3.).abs() < 1e-9 {
            top_edge = Some(e);
            break;
        }
        ex.next().unwrap();
    }
    let edge = top_edge.expect("slab has a top edge at z = 3");
    let mut api = BRepFilletAPIMakeFillet::new(&slab, FilletShape::Polynomial).unwrap();
    api.add_with_radius(RADIUS, &edge).unwrap();
    api.set_section_law(SectionLaw::CurvatureContinuous, 1)
        .unwrap();
    let err = api.build(&ProgressRange::default()).unwrap_err();
    assert_eq!(err.exception_type(), SECTION_LAW_DECLINE, "{err:?}");
    assert!(!api.is_done());
    assert!(!api.builder_of_fillets().builder_base().is_done());
}
