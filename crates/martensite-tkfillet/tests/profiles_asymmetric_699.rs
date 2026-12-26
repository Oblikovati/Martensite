//! Custom planar polynomial section profiles, asymmetric two-setback fillets, and the
//! exact revolved-ellipse plane-cylinder rim KPart (#699 Slice 4).
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::blend_func::{
    AsymFillet, PlanarSectionProfile, SECTION_LAW_DECLINE, SectionLaw,
};
use martensite_tkfillet::brep_fillet_api::{
    BRepFilletAPILocalOperation, BRepFilletAPIMakeFillet, FaceBlendOptions,
};
use martensite_tkfillet::chfi_ds::FilSpine;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakeBox, BRepPrimAPIMakeCylinder};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

fn volume(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::volume_properties(shape, &mut props, false, false, false).unwrap();
    props.mass()
}

fn area(shape: &Shape) -> f64 {
    let mut props = GProps::new();
    BRepGProp::surface_properties_eps(shape, &mut props, 1.0e-8, false).unwrap();
    props.mass()
}

fn is_valid(shape: &Shape) -> bool {
    BRepCheckAnalyzer::new(shape, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap()
}

fn faces_of(shape: &Shape) -> Vec<Face> {
    let mut out = Vec::new();
    let mut ex = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while ex.more() {
        out.push(topods::face(ex.current()).unwrap());
        ex.next().unwrap();
    }
    out
}

/// Finds the upright edge of `[0, 10] x [0, 8] x [0, 6]` at `(x = 10, y = 0)`.
fn upright_edge_at_10_0(shape: &Shape) -> Edge {
    let mut ex = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        let (v1, v2) = topexp::vertices(&e, false);
        let (p1, p2) = (BRepTool::pnt(&v1).unwrap(), BRepTool::pnt(&v2).unwrap());
        let at_10_0 =
            |p: martensite_tkmath::gp::Point3| (p.x() - 10.).abs() < 1e-9 && p.y().abs() < 1e-9;
        if at_10_0(p1) && at_10_0(p2) && (p1.z() - p2.z()).abs() > 1. {
            return e;
        }
        ex.next().unwrap();
    }
    panic!("upright edge at (10, 0) not found");
}

/// Finds the planar face lying on `y = 0` of the box.
fn face_at_y0(shape: &Shape) -> Face {
    for f in faces_of(shape) {
        let a = BRepAdaptorSurface::with_face(&f, true).unwrap();
        if a.get_type().unwrap() != SurfaceType::Plane {
            continue;
        }
        let pln = a.plane().unwrap();
        let dir = pln.axis().direction();
        let loc = pln.location();
        if dir.y().abs() > 1. - 1e-9 && loc.y().abs() < 1e-9 {
            return f;
        }
    }
    panic!("face at y = 0 not found");
}

/// Finds the top circular rim edge, top plane face (`z = 10`), and lateral cylinder face.
fn cylinder_rim_parts(shape: &Shape) -> (Edge, Face, Face) {
    let mut top_face = None;
    let mut cyl_face = None;
    for f in faces_of(shape) {
        let a = BRepAdaptorSurface::with_face(&f, true).unwrap();
        match a.get_type().unwrap() {
            SurfaceType::Plane if (a.plane().unwrap().location().z() - 10.).abs() < 1e-9 => {
                top_face = Some(f);
            }
            SurfaceType::Cylinder => cyl_face = Some(f),
            _ => {}
        }
    }
    let mut ex = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    let mut rim_edge = None;
    while ex.more() {
        let e = topods::edge(ex.current()).unwrap();
        let c = BRepAdaptorCurve::with_edge(&e).unwrap();
        if c.get_type().unwrap() == CurveType::Circle {
            let circ = c.circle().unwrap();
            if (circ.location().z() - 10.).abs() < 1e-9 {
                rim_edge = Some(e);
                break;
            }
        }
        ex.next().unwrap();
    }
    (
        rim_edge.expect("top rim edge"),
        top_face.expect("top plane face"),
        cyl_face.expect("lateral cylinder face"),
    )
}

/// Principal curvatures in absolute value at `(u, v)`, sorted ascending.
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

/// Curvatures at the midpoints of the two borders where the blend is tangent to box planes.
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
fn polynomial_round_with_zero_end_curvature() {
    let solid = BRepPrimAPIMakeBox::from_sizes(10., 8., 6.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let edge = upright_edge_at_10_0(&solid);
    let face_y0 = face_at_y0(&solid);
    let d1 = 3.0 * 22.0 / 35.0;
    let d2 = 3.0;
    let profile = PlanarSectionProfile::from_power_basis(
        &[0.0, 1.0, 0.0, 0.0, 0.0, -9.0 / 5.0, 2.0, -4.0 / 7.0],
        &[0.0, 0.0, 0.0, 2.0, -1.0],
    )
    .unwrap();
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Polynomial).unwrap();
    api.add_with_setbacks(d1, d2, &edge, &face_y0).unwrap();
    assert_eq!(api.nb_contours(), 1);
    api.set_section_law(SectionLaw::CustomPlanar(profile), 1)
        .unwrap();
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "status: {:?}", api.stripe_status(1));
    let result = api.shape().unwrap().clone();
    assert!(is_valid(&result));

    let exact_vol = 475.6636363636364;
    let exact_area = 369.925974025974;
    let got_vol = volume(&result);
    let got_area = area(&result);
    assert!(
        ((got_vol - exact_vol) / exact_vol).abs() < 1e-6,
        "vol got={got_vol} exact={exact_vol}"
    );
    assert!(
        ((got_area - exact_area) / exact_area).abs() < 1e-6,
        "area got={got_area} exact={exact_area}"
    );

    let blends: Vec<BRepAdaptorSurface> = faces_of(&result)
        .into_iter()
        .map(|f| BRepAdaptorSurface::with_face(&f, true).unwrap())
        .filter(|a| a.get_type().unwrap() != SurfaceType::Plane)
        .collect();
    assert_eq!(blends.len(), 1);
    let ks = tangent_border_curvatures(&blends[0]);
    assert_eq!(ks.len(), 2, "{ks:?}");
    assert!(ks.iter().all(|k| k.abs() < 1e-6), "end curvatures={ks:?}");
}

#[test]
fn elliptic_section_cylinder_rim() {
    let solid = BRepPrimAPIMakeCylinder::new(5., 10.)
        .shape()
        .unwrap()
        .clone();
    let (rim_edge, top_face, cyl_face) = cylinder_rim_parts(&solid);
    let exact_vol = 766.0759734642396;
    let exact_area = 448.13774725142827;

    // Exercise both face-reference orders: plane first (plandab = true) and cylinder first (plandab = false).
    for (label, d1, d2, ref_face) in [
        ("top_face", 1.0, 3.0, &top_face),
        ("cyl_face", 3.0, 1.0, &cyl_face),
    ] {
        let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
        api.add_with_setbacks(d1, d2, &rim_edge, ref_face).unwrap();
        api.build(&ProgressRange::default()).unwrap();
        assert!(api.is_done(), "{label}: {:?}", api.stripe_status(1));
        let result = api.shape().unwrap().clone();
        assert!(is_valid(&result), "{label} invalid B-rep");

        let has_revolution = faces_of(&result).iter().any(|f| {
            BRepAdaptorSurface::with_face(f, true)
                .unwrap()
                .get_type()
                .unwrap()
                == SurfaceType::SurfaceOfRevolution
        });
        assert!(
            has_revolution,
            "{label}: expected exact SurfaceOfRevolution face"
        );

        let got_vol = volume(&result);
        let got_area = area(&result);
        assert!(
            ((got_vol - exact_vol) / exact_vol).abs() < 1e-6,
            "{label}: vol got={got_vol} exact={exact_vol}"
        );
        assert!(
            ((got_area - exact_area) / exact_area).abs() < 1e-6,
            "{label}: area got={got_area} exact={exact_area}"
        );
    }
}

#[test]
fn asymmetric_planar_elliptic_round_matches_closed_form() {
    let solid = BRepPrimAPIMakeBox::from_sizes(10., 8., 6.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let edge = upright_edge_at_10_0(&solid);
    let face_y0 = face_at_y0(&solid);
    let (d1, d2) = (1.0, 3.0);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    api.add_with_setbacks(d1, d2, &edge, &face_y0).unwrap();
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "status: {:?}", api.stripe_status(1));
    let result = api.shape().unwrap().clone();
    assert!(is_valid(&result));

    let exact_vol = 480.0 - 6.0 * (d1 * d2 * (1.0 - std::f64::consts::FRAC_PI_4));
    let got_vol = volume(&result);
    assert!(
        ((got_vol - exact_vol) / exact_vol).abs() < 1e-6,
        "vol got={got_vol} exact={exact_vol}"
    );
}

#[test]
fn invalid_profiles_and_setbacks_are_declined_by_name() {
    let bad_bezier = [
        vec![[0., 0., 1.], [1., 1., 1.]],
        vec![[0.05, 0., 1.], [1., 0., 1.], [1., 1., 1.]],
        vec![[0., 0., 1.], [1., 0., 1.], [0.95, 1., 1.]],
        vec![[0., 0., 1.], [0.4, 0.1, 1.], [1., 0.5, 1.], [1., 1., 1.]],
        vec![[0., 0., 1.], [0.4, 0., 1.], [0.9, 0.5, 1.], [1., 1., 1.]],
        vec![[0., 0., 1.], [1., 0., -0.5], [1., 1., 1.]],
    ];
    for poles in bad_bezier {
        let err = PlanarSectionProfile::from_bezier_poles(poles).unwrap_err();
        assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);
    }

    let bad_power: &[(&[f64], &[f64])] = &[
        (&[], &[0., 0., 1.]),
        (&[0., 1.], &[0., 1.]),
        (&[0.1, 1., 0.], &[0., 0., 1.]),
        (&[0., -1., 0.], &[0., 0., 1.]),
        (&[0., 0., 1.], &[0., 1., 0.]),
    ];
    for &(xc, yc) in bad_power {
        let err = PlanarSectionProfile::from_power_basis(xc, yc).unwrap_err();
        assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);
    }

    let solid = BRepPrimAPIMakeBox::from_sizes(10., 8., 6.)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let edge = upright_edge_at_10_0(&solid);
    let face_y0 = face_at_y0(&solid);
    let mut api = BRepFilletAPIMakeFillet::new(&solid, FilletShape::Rational).unwrap();
    for (d1, d2) in [
        (0., 1.),
        (1., 0.),
        (-1., 2.),
        (f64::NAN, 1.),
        (1., f64::INFINITY),
    ] {
        let err = api.add_with_setbacks(d1, d2, &edge, &face_y0).unwrap_err();
        assert_eq!(err.exception_type(), SECTION_LAW_DECLINE, "({d1}, {d2})");
    }

    let mut spine = FilSpine::new();
    let err = spine.set_setback_distances(-0.5, 1.0).unwrap_err();
    assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);

    // Non-adjacent face returns Standard_DomainError.
    let opposite_face = faces_of(&solid)
        .into_iter()
        .find(|f| {
            let a = BRepAdaptorSurface::with_face(f, true).unwrap();
            let loc = a.plane().unwrap().location();
            let dir = a.plane().unwrap().axis().direction();
            dir.z().abs() > 1. - 1e-9 && loc.z().abs() < 1e-9
        })
        .expect("z = 0 face");
    let err = api
        .add_with_setbacks(1., 2., &edge, &opposite_face)
        .unwrap_err();
    assert_eq!(err.exception_type(), "Standard_DomainError");
}

#[test]
fn slice_4_public_types_are_send_and_sync() {
    fn assert_shared<T: Send + Sync>() {}
    assert_shared::<PlanarSectionProfile>();
    assert_shared::<SectionLaw>();
    assert_shared::<AsymFillet>();
    assert_shared::<FaceBlendOptions>();
}
