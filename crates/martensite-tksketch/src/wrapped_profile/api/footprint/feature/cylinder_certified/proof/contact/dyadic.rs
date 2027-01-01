// SPDX-License-Identifier: GPL-2.0-only
//! Dyadic 128-bit fallback evaluation for radial slices and contact prefix bounds.
use super::*;
use martensite_tkmath::predicates::roots::metric_bounds::{
    CertifiedCylindricalContactPrefix, CylindricalSliceQuery, certify_cylindrical_contact_prefix,
    certify_cylindrical_slice_with_joins,
};

pub(super) struct TubeContext<'a> {
    pub(super) attempt: Attempt,
    pub(super) source: HistorySource,
    pub(super) tube: &'a Tube<'a>,
    pub(super) inward: bool,
    pub(super) motion: f64,
    pub(super) contact: f64,
}

pub(super) fn verify_dyadic_ends(
    ctx: TubeContext<'_>,
    pre_cancelled: bool,
    cancelled: &mut CancelPoll<'_>,
) -> Checked<[EndBounds; 2]> {
    let mut replay = pre_cancelled;
    let mut poll = || std::mem::take(&mut replay) || cancelled();
    let upgraded;
    let sweeps = match &ctx.tube.sweeps {
        SweepAuthority::Dyadic(sweeps) => sweeps,
        SweepAuthority::FastRange {
            slice_sense,
            chart_radius,
            allowance,
            ..
        } => {
            upgraded = upgrade_sweeps(&ctx, (*chart_radius, *slice_sense, *allowance), &mut poll)?;
            &upgraded
        }
    };
    let a = verify_end(&ctx, 0, &sweeps[0], &mut poll)?;
    let b = verify_end(&ctx, 1, &sweeps[1], &mut poll)?;
    Ok([a, b])
}

fn upgrade_sweeps(
    ctx: &TubeContext<'_>,
    chart: (f64, CylindricalRadialSense, [f64; 2]),
    cancelled: &mut CancelPoll<'_>,
) -> Checked<[CertifiedCylindricalRadialSweep; 2]> {
    let rails = ctx.tube.caps.map(|trace| trace.query.curve);
    prove_dyadic_sweeps(
        ctx.attempt,
        chart,
        rails,
        (ctx.source, ctx.tube.storage, ctx.tube.directions),
        cancelled,
    )
}

pub(in super::super) fn prove_dyadic_sweeps(
    attempt: Attempt,
    (chart_radius, sense, allowance): (f64, CylindricalRadialSense, [f64; 2]),
    rails: [MetricBezier<'_, 3>; 2],
    (source, storage, directions): (HistorySource, &CertifiedCylindricalStorage, &[[f64; 2]]),
    cancelled: &mut CancelPoll<'_>,
) -> Checked<[CertifiedCylindricalRadialSweep; 2]> {
    let &[direction, incoming, outgoing] = directions else {
        return Err(missing(
            attempt,
            VALIDATION,
            "one side and both oriented adjacent join directions",
        ));
    };
    let slice = CylindricalSliceQuery {
        rails,
        sense,
        chart_radius,
        direction,
        depth: SLICE_DEPTH,
        options: Default::default(),
    };
    certify_dyadic_slice_and_cover(
        attempt,
        slice,
        [incoming, outgoing],
        (source, storage, allowance),
        cancelled,
    )
}

fn certify_dyadic_slice_and_cover(
    attempt: Attempt,
    slice: CylindricalSliceQuery<'_>,
    joins: [[f64; 2]; 2],
    (source, storage, allowance): (HistorySource, &CertifiedCylindricalStorage, [f64; 2]),
    cancelled: &mut CancelPoll<'_>,
) -> Checked<[CertifiedCylindricalRadialSweep; 2]> {
    let [slope, _, _] = certify_slice_joins(attempt, slice, joins, source, cancelled)?;
    certify_radial_cover(
        attempt,
        &slope,
        slice,
        (source, storage, allowance),
        cancelled,
    )?;
    slope.unit_radial_sweeps(slice).ok_or_else(|| {
        missing(
            attempt,
            VALIDATION,
            "the same whole-depth signed radial bound in both directions",
        )
    })
}

fn certify_slice_joins(
    attempt: Attempt,
    slice: CylindricalSliceQuery<'_>,
    joins: [[f64; 2]; 2],
    source: HistorySource,
    cancelled: &mut CancelPoll<'_>,
) -> Checked<[martensite_tkmath::predicates::roots::metric_bounds::CertifiedCylindricalSlice; 3]> {
    certify_cancellable(
        attempt,
        VALIDATION,
        "actual fixed-radius side and joined trim projections",
        [source],
        cancelled,
        |poll| certify_cylindrical_slice_with_joins(slice, joins, poll),
    )
}

fn certify_radial_cover(
    attempt: Attempt,
    slope: &martensite_tkmath::predicates::roots::metric_bounds::CertifiedCylindricalSlice,
    slice: CylindricalSliceQuery<'_>,
    (source, storage, allowance): (HistorySource, &CertifiedCylindricalStorage, [f64; 2]),
    cancelled: &mut CancelPoll<'_>,
) -> Checked<()> {
    certify_cancellable(
        attempt,
        VALIDATION,
        "complete common radial interval including terminal collars",
        [source],
        cancelled,
        |poll| slope.require_common_radial_interval(slice, storage, allowance, poll),
    )
}

fn verify_end(
    ctx: &TubeContext<'_>,
    cap: usize,
    sweep: &CertifiedCylindricalRadialSweep,
    cancelled: &mut CancelPoll<'_>,
) -> Checked<EndBounds> {
    let (trace, far) = (ctx.tube.caps[cap], ctx.tube.caps[1 - cap].query.curve);
    let (error, sense) = (
        trace.proof.spatial_residual_bound(),
        end_sense(ctx.inward, cap),
    );
    require(
        ctx.attempt,
        VALIDATION,
        valid_seam_floor(ctx.tube.floor[cap], ctx.contact, error),
        "actual seam gap below the retained contact continuation floor",
    )?;
    let prefix = radial_prefix(
        ctx.attempt,
        (ctx.source, trace),
        far,
        sweep,
        sense,
        ctx.contact,
        cancelled,
    )?;
    let bounds = EndBounds::from_prefix(ctx.tube, trace, sense, ctx.motion, error, &prefix);
    require(
        ctx.attempt,
        VALIDATION,
        own::qualify(bounds, trace.query, ctx.tube.directions, ctx.contact).is_some(),
        "positive contact Hessian on the full chart and the closed own trim",
    )?;
    Ok(bounds)
}

fn radial_prefix(
    attempt: Attempt,
    (source, trace): (HistorySource, Trace<'_>),
    far: MetricBezier<'_, 3>,
    radial: &CertifiedCylindricalRadialSweep,
    sense: CylindricalRadialSense,
    contact: f64,
    cancelled: &mut CancelPoll<'_>,
) -> Checked<CertifiedCylindricalContactPrefix> {
    let prefix = prefix_query(trace, far, sense, contact);
    certify_math(
        attempt,
        "stored cylinder radial contact prefix",
        [source],
        cancelled,
        |poll| certify_cylindrical_contact_prefix(prefix, radial, trace.proof, poll),
    )
}
