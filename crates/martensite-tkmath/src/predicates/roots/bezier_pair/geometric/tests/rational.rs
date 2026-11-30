// SPDX-License-Identifier: GPL-2.0-only
//! Positive-weight rational curves satisfy the same exact geometric leaves (#655).
use super::*;

fn rational_pair(a: (&[Point], &[f64]), b: (&[Point], &[f64])) -> CapturedBezierPair {
    let curve = |(controls, weights)| BezierPairCurve {
        controls,
        weights: Some(weights),
        interval: [0., 1.],
    };
    CapturedBezierPair::capture_pair(curve(a), curve(b)).unwrap()
}

fn quarter_weights() -> [f64; 3] {
    [1., std::f64::consts::FRAC_1_SQRT_2, 1.]
}

#[test]
fn positive_weight_rational_box_and_hull_exclusions_certify_empty() {
    let w = quarter_weights();
    let box_query = rational_pair(
        (&[[0., 0.], [1., 0.], [1., 1.]], &w),
        (&[[3., 0.], [4., 0.], [4., 1.]], &w),
    );
    let box_report = box_query.certify_geometric(policy(), || false);
    assert_eq!(
        box_report.complete().unwrap().kind(),
        BezierPairGeometricKind::BoxExclusion
    );
    assert_eq!(box_report.complete().unwrap().contact_count(), 0);

    let hull_query = rational_pair(
        (&[[0., 2.], [1., 3.], [2., 4.]], &w),
        (&[[2., 0.], [3., 1.], [4., 2.]], &w),
    );
    let hull_report = hull_query.certify_geometric(policy(), || false);
    assert_eq!(
        hull_report.complete().unwrap().kind(),
        BezierPairGeometricKind::HullExclusion
    );
    assert!(hull_report.complete().unwrap().contact().is_none());
}

#[test]
fn positive_weight_rational_monotone_self_and_tangent_endpoint_certify() {
    let w = quarter_weights();
    let arc_a = [[1., 0.], [1., 1.], [0., 1.]];
    let arc_b = [[0., 1.], [-1., 1.], [-1., 0.]];
    let self_query = CapturedBezierPair::self_off_diagonal(&arc_a, Some(&w), [0., 1.]).unwrap();
    let self_report = self_query.certify_geometric(policy(), || false);
    assert_eq!(
        self_report.complete().unwrap().kind(),
        BezierPairGeometricKind::MonotoneSelf
    );

    let tangent_arcs = rational_pair((&arc_a, &w), (&arc_b, &w));
    let report = tangent_arcs.certify_geometric(policy(), || false);
    let proof = report.complete().unwrap();
    assert_eq!(proof.kind(), BezierPairGeometricKind::EndpointSector);
    assert_eq!(proof.contact().unwrap().parameters(), [1, 0]);
    assert_eq!(proof.contact().unwrap().point(), [0., 1.]);
}

#[test]
fn positive_weight_rational_line_arc_tangent_corner_certifies_and_measures() {
    use crate::predicates::roots::metric_bounds::MetricParameterMap;
    let line = BezierPairCurve {
        controls: &[[0., 0.], [1., 0.]],
        weights: None,
        interval: [0., 1.],
    };
    let w = quarter_weights();
    let arc = BezierPairCurve {
        controls: &[[1., 0.], [2., 0.], [2., 1.]],
        weights: Some(&w),
        interval: [0., 1.],
    };
    let query = CapturedBezierPair::capture_pair(line, arc).unwrap();
    let report = query.certify_geometric(policy(), || false);
    let proof = report.complete().unwrap();
    assert_eq!(proof.kind(), BezierPairGeometricKind::EndpointSector);
    let maps = [
        MetricParameterMap::Endpoints([0., 1.]),
        MetricParameterMap::Endpoints([0., std::f64::consts::FRAC_PI_2]),
    ];
    let measured = proof
        .measure_native_parameters(maps, [1., 0.], [0., 0.])
        .unwrap()
        .unwrap();
    assert!(
        measured
            .iter()
            .all(|v| v.decision() == PairParameterDecision::Within)
    );
}

#[test]
fn rational_crossings_self_loops_and_nonpositive_weights_stay_inconclusive() {
    let w = quarter_weights();
    let crossing = rational_pair(
        (&[[0., 0.], [1., 2.], [2., 0.]], &w),
        (&[[0., 1.], [1., -1.], [2., 1.]], &w),
    );
    assert_eq!(
        crossing.certify_geometric(policy(), || false).completion(),
        BezierPairGeometricCompletion::Inconclusive
    );
    let self_loop = CapturedBezierPair::self_off_diagonal(
        &[[3., -9.], [-1., 13.], [-1., -13.], [3., 9.]],
        Some(&[1., 2., 2., 1.]),
        [0., 1.],
    )
    .unwrap();
    assert_eq!(
        self_loop.certify_geometric(policy(), || false).completion(),
        BezierPairGeometricCompletion::Inconclusive
    );
    for bad_weights in [[1., 0., 1.], [1., -0.5, 1.]] {
        let query = rational_pair(
            (&[[0., 0.], [1., 0.], [1., 1.]], &bad_weights),
            (&[[3., 0.], [4., 0.], [4., 1.]], &w),
        );
        assert_eq!(
            query.certify_geometric(policy(), || false).completion(),
            BezierPairGeometricCompletion::Inconclusive
        );
    }
}
