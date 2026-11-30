// SPDX-License-Identifier: GPL-2.0-only
//! V6 shares integration loans, published regions and old replay selection.
use super::*;
fn geometric(cap: u64) -> PlanarProofVersion {
    PlanarProofVersion::GeometricCompositeV6 {
        max_components: 64,
        max_total_subintervals: cap,
    }
}
#[test]
fn geometric_v6_publishes_the_same_rectangle_with_its_actual_program_loan() {
    let source = profile();
    let result = build(&source, geometric(1024), 17).unwrap();
    assert_eq!(result.requested_proof_version(), geometric(1024));
    assert_eq!(result.proof_version(), geometric(17));
    let evidence = result.integral_program_evidence().unwrap();
    assert!(evidence.matches_profile(&source));
    assert_eq!(evidence.granted_subintervals(), 17);
    assert_eq!(result.regions().len(), 1);
    assert!(result.regions()[0].area().encloses(2.));
}
#[test]
fn geometric_v6_never_widens_a_zero_integral_loan() {
    assert_zero_loan(build(&profile(), geometric(1024), 0));
}

#[test]
fn separately_issued_programs_accept_the_same_profile_but_only_clones_share_issuance() {
    let source = profile();
    let first = build(&source, geometric(1024), 17).unwrap();
    let second = build(&source, geometric(1024), 17).unwrap();
    let first = first.integral_program_evidence().unwrap();
    let second = second.integral_program_evidence().unwrap();
    assert!(first.shares_issuance(&first.clone()));
    assert!(first.matches_profile(&source) && second.matches_profile(&source));
    assert!(!first.shares_issuance(second));
}

fn rotated_stadium_profile() -> SketchProfile {
    let (s, c) = martensite_cmath::sincos(0.4014);
    let xform = |p: [f64; 2]| [p[0] * c - p[1] * s + 1.23, p[0] * s + p[1] * c - 2.71];
    let pts = [[-20., -10.], [20., -10.], [20., 10.], [-20., 10.]];
    let vertices = pts
        .iter()
        .enumerate()
        .map(|(i, p)| ProfileVertex {
            id: ProfileVertexId(i as u64),
            point: xform(*p),
        })
        .collect();
    let curves = stadium_curves(xform([20., 0.]), xform([-20., 0.]));
    SketchProfile {
        plane: ProfilePlane::world_xy(),
        vertices,
        curves,
    }
}

fn stadium_curves(right_center: [f64; 2], left_center: [f64; 2]) -> Vec<ProfileCurve> {
    let line = |id, start, end| ProfileCurve::Line {
        id: ProfileCurveId(id),
        start: ProfileVertexId(start),
        end: ProfileVertexId(end),
    };
    let arc = |id, start, end, center| ProfileCurve::Arc {
        id: ProfileCurveId(id),
        start: ProfileVertexId(start),
        end: ProfileVertexId(end),
        center,
        sense: ArcSense::CounterClockwise,
    };
    vec![
        line(1, 0, 1),
        arc(2, 1, 2, right_center),
        line(3, 2, 3),
        arc(4, 3, 0, left_center),
    ]
}

#[test]
fn geometric_v6_certifies_rotated_line_arc_profile_without_pair_bisections() {
    let source = rotated_stadium_profile();
    let result = build(&source, geometric(65536), 65536).unwrap();
    assert_eq!(result.regions().len(), 1);
    assert_eq!(result.proof_work().consumed_pair_bisections, 0);
    let expected_area = 40. * 20. + std::f64::consts::PI * 100.;
    assert!(result.regions()[0].area().encloses(expected_area));
}
