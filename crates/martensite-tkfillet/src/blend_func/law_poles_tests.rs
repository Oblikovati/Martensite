use super::*;
use crate::blend_func::{ConicRho, PlanarSectionProfile};

/// A rotation by `t` about Z of `(x, y, 0)`, with its first two derivatives in `t`.
fn rotating(x: f64, y: f64, t: f64) -> VectorJet {
    let (s, c) = martensite_cmath::sincos(t);
    let v = Vector3::new(c * x - s * y, s * x + c * y, 0.);
    let d1 = Vector3::new(-s * x - c * y, c * x - s * y, 0.);
    VectorJet { v, d1, d2: v * -1. }
}

/// The section of a square corner at `(3, 0)` with radius 5, rotated by `t`.
fn square_corner(t: f64) -> LawEnds {
    LawEnds {
        p1: rotating(8., 0., t),
        p2: rotating(3., 5., t),
        center: rotating(8., 5., t),
        curvature: [0., 0.],
    }
}

fn close(a: Vector3, b: Vector3) -> bool {
    (a - b).magnitude() < 1e-12
}

#[test]
fn apex_and_its_jet_follow_the_rotated_corner() {
    let t = 0.4;
    let apex = apex(&square_corner(t)).unwrap();
    let expected = rotating(3., 0., t);
    assert!(close(apex.v, expected.v), "{:?}", apex.v);
    assert!(close(apex.d1, expected.d1), "{:?}", apex.d1);
    assert!(close(apex.d2, expected.d2), "{:?}", apex.d2);
}

#[test]
fn degree_and_weights_follow_the_law() {
    let conic = SectionLaw::Conic(ConicRho::new(0.5).unwrap());
    let prof = PlanarSectionProfile::from_power_basis(
        &[0., 1., 0., 0., 0., -9. / 5., 2., -4. / 7.],
        &[0., 0., 0., 2., -1.],
    )
    .unwrap();
    let custom = SectionLaw::CustomPlanar(prof);
    assert_eq!(law_degree(&SectionLaw::Circular), None);
    assert_eq!(
        (law_degree(&conic), law_weights(&conic)),
        (Some(2), vec![1.; 3])
    );
    assert_eq!(law_weights(&SectionLaw::CurvatureContinuous).len(), 5);
    assert_eq!(
        (law_degree(&custom), law_weights(&custom)),
        (Some(7), vec![1.; 8])
    );
    assert!(law_weights(&SectionLaw::Circular).is_empty());
}

#[test]
fn tangent_faces_are_declined_by_name() {
    let ends = LawEnds {
        p1: VectorJet::constant(Vector3::new(-5., 0., 0.)),
        p2: VectorJet::constant(Vector3::new(5., 0., 0.)),
        ..LawEnds::default()
    };
    let error = apex(&ends).unwrap_err();
    assert!(format!("{error:?}").contains("ChFi3d_SectionLawDecline"));
}

#[test]
fn conic_poles_are_the_corner_triangle_with_the_apex_weight() {
    let law = SectionLaw::Conic(ConicRho::new(0.25).unwrap());
    let lp = law_poles(&law, &square_corner(0.)).unwrap();
    assert!(close(lp.poles[1].v, Vector3::new(3., 0., 0.)));
    assert_eq!(lp.weights.len(), 3);
    assert!((lp.weights[1] - 1. / 3.).abs() < 1e-15);
    assert!(lp.exact_derivatives);
    assert!(law_poles(&SectionLaw::Circular, &square_corner(0.)).is_err());
}

#[test]
fn flat_quartic_has_its_middle_pole_on_the_apex() {
    let lp = law_poles(&SectionLaw::CurvatureContinuous, &square_corner(0.)).unwrap();
    let p: Vec<Vector3> = lp.poles.iter().map(|j| j.v).collect();
    assert!(close(p[1], Vector3::new(5.5, 0., 0.)));
    assert!(close(p[2], Vector3::new(3., 0., 0.)));
    assert!(close(p[3], Vector3::new(3., 2.5, 0.)));
    assert!(lp.exact_derivatives);
}

#[test]
fn triangle_elliptic_and_custom_planar_poles_match_exact_geometry() {
    let p1 = VectorJet::constant(Vector3::new(8., 0., 0.));
    let t = VectorJet::constant(Vector3::new(10., 0., 0.));
    let p2 = VectorJet::constant(Vector3::new(10., 3., 0.));
    let ell = law_poles_from_triangle(&SectionLaw::Circular, p1, t, p2).unwrap();
    assert!((ell.weights[1] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-15);
    assert!(close(ell.poles[0].v, p1.v) && close(ell.poles[2].v, p2.v));

    let prof = PlanarSectionProfile::from_power_basis(
        &[0., 1., 0., 0., 0., -9. / 5., 2., -4. / 7.],
        &[0., 0., 0., 2., -1.],
    )
    .unwrap();
    let custom = law_poles_from_triangle(&SectionLaw::CustomPlanar(prof), p1, t, p2).unwrap();
    assert_eq!(custom.poles.len(), 8);
    assert!(close(custom.poles[0].v, p1.v) && close(custom.poles[7].v, p2.v));
    // Zero end curvature: first three poles lie on y = 0, last three on x = 10.
    assert!(custom.poles[0..3].iter().all(|q| q.v.y().abs() < 1e-12));
    assert!(
        custom.poles[5..8]
            .iter()
            .all(|q| (q.v.x() - 10.).abs() < 1e-12)
    );
}

/// The signed curvature at the start of a quartic Bezier curve from its own derivatives
/// `C'(0) = 4 (B1 - B0)`, `C''(0) = 12 (B2 - 2 B1 + B0)`, positive toward `toward`.
fn start_curvature(b: [Vector3; 3], toward: Vector3) -> f64 {
    let d1 = (b[1] - b[0]) * 4.;
    let d2 = (b[2] - b[1] * 2. + b[0]) * 12.;
    let k = d1.crossed(d2).magnitude() / martensite_cmath::powi(d1.magnitude(), 3);
    if d2.dot(toward) < 0. { -k } else { k }
}

#[test]
fn curved_quartic_matches_both_face_curvatures() {
    let mut ends = square_corner(0.2);
    ends.curvature = [0.1, -0.05];
    let lp = law_poles(&SectionLaw::CurvatureContinuous, &ends).unwrap();
    let p: Vec<Vector3> = lp.poles.iter().map(|j| j.v).collect();
    let (c, (p1, p2)) = (ends.center.v, (ends.p1.v, ends.p2.v));
    let k1 = start_curvature([p[0], p[1], p[2]], c - p1);
    let k2 = start_curvature([p[4], p[3], p[2]], c - p2);
    assert!((k1 - 0.1).abs() < 1e-12, "{k1}");
    assert!((k2 + 0.05).abs() < 1e-12, "{k2}");
    assert!(!lp.exact_derivatives);
}

#[test]
fn writers_fill_poles_weights_and_derivatives() {
    let lp = law_poles(&SectionLaw::CurvatureContinuous, &square_corner(0.3)).unwrap();
    let (mut p, mut dp, mut w, mut dw) = (
        [Point3::default(); 5],
        [Vector3::default(); 5],
        [0.; 5],
        [9.; 5],
    );
    let (mut d2p, mut d2w) = ([Vector3::default(); 5], [9.; 5]);
    let arc = ArcPolesD2 {
        d1: ArcPolesD1 {
            poles: &mut Array1::from_slice(&mut p),
            d_poles: &mut Array1::from_slice(&mut dp),
            weights: &mut Array1::from_slice(&mut w),
            d_weights: &mut Array1::from_slice(&mut dw),
        },
        d2_poles: &mut Array1::from_slice(&mut d2p),
        d2_weights: &mut Array1::from_slice(&mut d2w),
    };
    assert!(write_d2(&lp, arc).unwrap());
    assert_eq!((w, dw, d2w), ([1.; 5], [0.; 5], [0.; 5]));
    assert!(close(from_origin(p[2]), lp.poles[2].v));
    assert!(close(dp[0], lp.poles[0].d1) && close(d2p[4], lp.poles[4].d2));
}
