// SPDX-License-Identifier: GPL-2.0-only
use super::*;
use crate::predicates::roots::metric_bounds::{
    CylindricalStorageLimits, CylindricalStorageQuery, MetricBezier, certify_cylindrical_storage,
    certify_cylindrical_trim,
};

const NEAR: [[f64; 3]; 3] = [[2.0, 0.0, 1.0], [2.0, 0.25, 1.25], [1.96, 0.4, 1.5]];
const FAR: [[f64; 3]; 3] = [[2.1, 0.0, 1.0], [2.1, 0.2625, 1.25], [2.058, 0.42, 1.5]];
const WEIGHTS: [f64; 3] = [1.0, 0.992_187_5, 1.0];
const AUTHORED: [[f64; 2]; 2] = [[0.0, 1.0], [0.4, 1.5]];
const CAP_UV: [[f64; 2]; 2] = [[0.0, 1.0], [0.2, 1.5]];

#[test]
fn workspace_matches_standalone_receipts_and_reversed_spans_bit_for_bit() {
    let mut ws = CylindricalSpanWorkspace::default();
    assert_full_span_parity(&mut ws, (&NEAR, &FAR, &WEIGHTS), (&AUTHORED, &CAP_UV));
    let rev_near = [NEAR[2], NEAR[1], NEAR[0]].map(|[x, y, z]| [x, y, z + 0.5]);
    let rev_far = [FAR[2], FAR[1], FAR[0]].map(|[x, y, z]| [x, y, z + 0.5]);
    let rev_w = [WEIGHTS[2], WEIGHTS[1], WEIGHTS[0]];
    let rev_auth = [[0.4, 2.0], [0.0, 1.5]];
    let rev_uv = [[0.2, 2.0], [0.0, 1.5]];
    assert_full_span_parity(&mut ws, (&rev_near, &rev_far, &rev_w), (&rev_auth, &rev_uv));
}

fn assert_full_span_parity(
    ws: &mut CylindricalSpanWorkspace,
    (near_poles, far_poles, weights): (&[[f64; 3]; 3], &[[f64; 3]; 3], &[f64; 3]),
    (authored, cap_uv): (&[[f64; 2]; 2], &[[f64; 2]; 2]),
) {
    let near = MetricBezier {
        poles: near_poles,
        weights: Some(weights),
    };
    let far = MetricBezier {
        poles: far_poles,
        weights: Some(weights),
    };
    check_storage(ws, [near, far]);
    check_profile(ws, near, authored, 2.0);
    check_trim(ws, near, cap_uv, 2.0);
    check_trim(ws, far, cap_uv, 2.1);
    check_profile(ws, near, cap_uv, 1.0);
}

fn check_storage(ws: &mut CylindricalSpanWorkspace, curves: [MetricBezier<'_, 3>; 2]) {
    let query = CylindricalStorageQuery {
        curves,
        radii: [2.0, 2.1],
        limits: CylindricalStorageLimits::uniform(0.5),
        options: Default::default(),
    };
    let (mut p_direct, mut p_cached) = (0u32, 0u32);
    let direct = certify_cylindrical_storage(query, || count(&mut p_direct)).unwrap();
    let cached = ws.certify_storage(query, || count(&mut p_cached)).unwrap();
    assert_eq!(
        (cached.operations(), p_cached),
        (direct.operations(), p_direct)
    );
    assert_eq!(storage_bits(&cached), storage_bits(&direct));
}

fn storage_bits(proof: &CertifiedCylindricalStorage) -> ([u64; 2], u64) {
    (
        proof.radial_distance_bounds().map(f64::to_bits),
        proof.normal_sweep_error_bound().to_bits(),
    )
}

fn check_profile(
    ws: &mut CylindricalSpanWorkspace,
    stored: MetricBezier<'_, 3>,
    authored: &[[f64; 2]],
    support_radius: f64,
) {
    let query = profile_query(stored, authored, support_radius);
    let (mut p_direct, mut p_cached) = (0u32, 0u32);
    let direct = certify_cylindrical_profile(query, || count(&mut p_direct)).unwrap();
    let cached = ws.certify_profile(query, || count(&mut p_cached)).unwrap();
    assert_eq!(
        (cached.operations(), p_cached),
        (direct.operations(), p_direct)
    );
    assert_eq!(profile_bits(&cached), profile_bits(&direct));
}

fn profile_query<'a>(
    stored: MetricBezier<'a, 3>,
    authored: &'a [[f64; 2]],
    support_radius: f64,
) -> CylindricalProfileQuery<'a> {
    CylindricalProfileQuery {
        authored,
        stored,
        interval: CylindricalProfileInterval::new(0, 0).unwrap(),
        support_radius,
        stored_radius: 2.0,
        angular_origin: 0.0,
        spatial_limit: 0.5,
        options: Default::default(),
    }
}

fn profile_bits(proof: &CertifiedCylindricalProfile) -> [u64; 6] {
    [
        proof.angular_position_bound().to_bits(),
        proof.height_position_bound().to_bits(),
        proof.developed_position_bound().to_bits(),
        proof.angular_derivative_bound().to_bits(),
        proof.height_derivative_bound().to_bits(),
        proof.developed_derivative_bound().to_bits(),
    ]
}

fn check_trim(
    ws: &mut CylindricalSpanWorkspace,
    curve: MetricBezier<'_, 3>,
    pcurve: &[[f64; 2]],
    radius: f64,
) {
    let query = CylindricalTrimQuery {
        curve,
        pcurve,
        radius,
        spatial_limit: 0.5,
        options: Default::default(),
    };
    let (mut p_direct, mut p_cached) = (0u32, 0u32);
    let direct = certify_cylindrical_trim(query, || count(&mut p_direct)).unwrap();
    let cached = ws.certify_trim(query, || count(&mut p_cached)).unwrap();
    assert_eq!(
        (cached.operations(), p_cached),
        (direct.operations(), p_direct)
    );
    assert_eq!(trim_bits(&cached), trim_bits(&direct));
}

fn trim_bits(proof: &CertifiedCylindricalTrim) -> [u64; 3] {
    [
        proof.xy_residual_bound().to_bits(),
        proof.height_residual_bound().to_bits(),
        proof.spatial_residual_bound().to_bits(),
    ]
}

fn count(polls: &mut u32) -> bool {
    *polls += 1;
    false
}
