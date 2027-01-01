// SPDX-License-Identifier: GPL-2.0-only
//! Qualify the stock and far-cap contact collars on actual decoded ruled sides.
use super::*;
use crate::surface_sketch::WrappedFailureClass;
use martensite_tkmath::predicates::roots::metric_bounds::{
    CertifiedCylindricalContactPrefix, CertifiedCylindricalRadialSweep,
    CertifiedCylindricalStorage, CertifiedCylindricalTrim, CylindricalContactPrefixQuery,
    CylindricalRadialSense, CylindricalTrimQuery, MetricBezier,
};
use std::collections::{BTreeMap, BTreeSet};

mod corner;
mod dyadic;
mod interval;
mod own;
pub(super) mod slice_range;
mod windows;
pub(super) use dyadic::prove_dyadic_sweeps;
use dyadic::{TubeContext, verify_dyadic_ends};
use interval::{add, mul, positive};
use windows::{AnchorGaps, Boundary};

pub(super) const SLICE_DEPTH: [f64; 2] = [-1e-5, 1. + 1e-5];

#[derive(Clone, Copy)]
pub(super) struct Trace<'a> {
    pub(super) query: CylindricalTrimQuery<'a>,
    pub(super) proof: &'a CertifiedCylindricalTrim,
}

pub(super) enum SweepAuthority {
    FastRange {
        slice_sense: CylindricalRadialSense,
        chart_radius: f64,
        allowance: [f64; 2],
        rate_lower: f64,
    },
    Dyadic([CertifiedCylindricalRadialSweep; 2]),
}

pub(super) struct Tube<'a> {
    /// Actual depth-zero and far-cap traces, regardless of radial ordering.
    pub(super) caps: [Trace<'a>; 2],
    pub(super) storage: &'a CertifiedCylindricalStorage,
    pub(super) sweeps: SweepAuthority,
    pub(super) directions: &'a [[f64; 2]],
    /// Lower bounds on the effective distance thresholds at the two cap contacts.
    pub(super) floor: [f64; 2],
}

impl Tube<'_> {
    fn is_fast_range(&self) -> bool {
        matches!(self.sweeps, SweepAuthority::FastRange { .. })
    }
}

struct ContactPass<'a> {
    execution: Execution,
    support: CylinderSupport,
    contact_upper: f64,
    tubes: &'a BTreeMap<WrappedHistoryKey, Tube<'a>>,
    joins: &'a BTreeMap<[WrappedHistoryKey; 2], [f64; 2]>,
    force_dyadic: bool,
}

pub(super) fn certify(
    execution: Execution,
    support: CylinderSupport,
    contact_upper: f64,
    tubes: &BTreeMap<WrappedHistoryKey, Tube<'_>>,
    joins: &BTreeMap<[WrappedHistoryKey; 2], [f64; 2]>,
    cancelled: &mut CancelPoll<'_>,
) -> Checked<()> {
    let pass = ContactPass {
        execution,
        support,
        contact_upper,
        tubes,
        joins,
        force_dyadic: false,
    };
    let Err(error) = certify_pass(&pass, cancelled) else {
        return Ok(());
    };
    if error.class() == WrappedFailureClass::Cancelled || !tubes.values().any(Tube::is_fast_range) {
        return Err(error);
    }
    certify_pass(
        &ContactPass {
            force_dyadic: true,
            ..pass
        },
        cancelled,
    )
}

fn certify_pass(pass: &ContactPass<'_>, cancelled: &mut CancelPoll<'_>) -> Checked<()> {
    let attempt = pass.execution.attempt;
    let first = admit_contact_pass(attempt, pass)?;
    let bounds = collect_tube_bounds(pass, cancelled)?;
    let boundaries = build_boundaries(attempt, first, pass.contact_upper, pass.tubes, bounds)?;
    let gaps = AnchorGaps::prewarm(pass.tubes, pass.joins, cancelled);
    for (cap, boundary) in boundaries.into_iter().enumerate() {
        boundary.certify(
            pass.execution,
            (pass.support.radius, cap),
            pass.tubes,
            pass.joins,
            &gaps,
            cancelled,
        )?;
    }
    Ok(())
}

fn admit_contact_pass<'a>(attempt: Attempt, pass: &'a ContactPass<'a>) -> Checked<&'a Tube<'a>> {
    let first = pass
        .tubes
        .values()
        .next()
        .ok_or_else(|| missing(attempt, VALIDATION, "retained contact tubes"))?;
    require(
        attempt,
        VALIDATION,
        positive(pass.contact_upper) && positive(pass.support.radius),
        "finite positive contact and support radius",
    )?;
    check_join_census(attempt, pass.tubes, pass.joins)?;
    Ok(first)
}

fn collect_tube_bounds(
    pass: &ContactPass<'_>,
    cancelled: &mut CancelPoll<'_>,
) -> Checked<Vec<[EndBounds; 2]>> {
    let attempt = pass.execution.attempt;
    let sources: Vec<_> = pass.tubes.iter().collect();
    work::ordered(
        pass.execution,
        VALIDATION,
        &sources,
        cancelled,
        |&(&key, tube), poll| {
            verify_tube(
                attempt,
                (history_entity(key), tube),
                (pass.support.normal, pass.contact_upper, pass.force_dyadic),
                poll,
            )
        },
    )
}

fn build_boundaries(
    attempt: Attempt,
    first: &Tube<'_>,
    contact_upper: f64,
    tubes: &BTreeMap<WrappedHistoryKey, Tube<'_>>,
    bounds: Vec<[EndBounds; 2]>,
) -> Checked<[Boundary; 2]> {
    let mut boundaries = first
        .caps
        .map(|cap| Boundary::new(cap.query.radius, contact_upper));
    for (tube, ends) in tubes.values().zip(bounds) {
        for cap in 0..2 {
            boundaries[cap].include(attempt, tube.caps[cap], tube.floor[cap], ends[cap])?;
        }
    }
    Ok(boundaries)
}

fn check_join_census(
    attempt: Attempt,
    tubes: &BTreeMap<WrappedHistoryKey, Tube<'_>>,
    joins: &BTreeMap<[WrappedHistoryKey; 2], [f64; 2]>,
) -> Checked<()> {
    let distinct = joins.keys().all(|[a, b]| a != b);
    let complete = (0..2).all(|end| {
        let found = joins.keys().map(|pair| pair[end]).collect::<BTreeSet<_>>();
        found.iter().eq(tubes.keys())
    });
    require(
        attempt,
        VALIDATION,
        distinct && joins.len() == tubes.len() && complete,
        "one incoming and one outgoing retained join for each contact tube",
    )
}

fn verify_tube(
    attempt: Attempt,
    (source, tube): (HistorySource, &Tube<'_>),
    (normal, contact, force_dyadic): (NormalSense, f64, bool),
    cancelled: &mut CancelPoll<'_>,
) -> Checked<[EndBounds; 2]> {
    let rails = tube.caps.map(|trace| trace.query.curve);
    let inward = normal == NormalSense::Inward;
    admit_tube_rails(attempt, tube, rails, inward)?;
    let ctx = TubeContext {
        attempt,
        source,
        tube,
        inward,
        motion: ruling_motion(rails),
        contact,
    };
    match (!force_dyadic).then(|| try_fast_ends(&ctx, cancelled)) {
        Some(Ok(Some(ends))) => Ok(ends),
        Some(Err(())) => verify_dyadic_ends(ctx, true, cancelled),
        _ => verify_dyadic_ends(ctx, false, cancelled),
    }
}

fn admit_tube_rails(
    attempt: Attempt,
    tube: &Tube<'_>,
    rails: [MetricBezier<'_, 3>; 2],
    inward: bool,
) -> Checked<()> {
    let ordered = if inward { [rails[1], rails[0]] } else { rails };
    let matched = tube
        .storage
        .matches_source(ordered, tube.storage.stored_radii());
    require(
        attempt,
        VALIDATION,
        matched && same_height(rails),
        "actual common-height side rails bound to storage proof",
    )
}

fn try_fast_ends(
    ctx: &TubeContext<'_>,
    cancelled: &mut CancelPoll<'_>,
) -> Result<Option<[EndBounds; 2]>, ()> {
    let SweepAuthority::FastRange {
        slice_sense,
        rate_lower,
        ..
    } = ctx.tube.sweeps
    else {
        return Ok(None);
    };
    if cancelled() {
        return Err(());
    }
    let Some(first) = fast_end_bounds(ctx, 0, (slice_sense, rate_lower)) else {
        return Ok(None);
    };
    if cancelled() {
        return Err(());
    }
    Ok(fast_end_bounds(ctx, 1, (slice_sense, rate_lower)).map(|last| [first, last]))
}

fn fast_end_bounds(
    ctx: &TubeContext<'_>,
    cap: usize,
    (slice_sense, rate_lower): (CylindricalRadialSense, f64),
) -> Option<EndBounds> {
    let sense = end_sense(ctx.inward, cap);
    let expected = if cap == 0 {
        slice_sense
    } else {
        flip_sense(slice_sense)
    };
    let trace = ctx.tube.caps[cap];
    let error = trace.proof.spatial_residual_bound();
    if sense != expected || !valid_seam_floor(ctx.tube.floor[cap], ctx.contact, error) {
        return None;
    }
    let query = prefix_query(
        trace,
        ctx.tube.caps[1 - cap].query.curve,
        sense,
        ctx.contact,
    );
    let upper = slice_range::certify_contact_prefix(query, trace.proof, rate_lower)?;
    let bounds = EndBounds::from_parts(
        ctx.tube,
        trace,
        sense,
        (ctx.motion, error),
        (upper, rate_lower),
    );
    own::qualify(bounds, trace.query, ctx.tube.directions, ctx.contact).map(|()| bounds)
}

fn valid_seam_floor(floor: f64, contact: f64, error: f64) -> bool {
    positive(floor) && floor <= contact && error < floor
}

fn end_sense(inward: bool, cap: usize) -> CylindricalRadialSense {
    if inward ^ (cap == 1) {
        CylindricalRadialSense::Inward
    } else {
        CylindricalRadialSense::Outward
    }
}

fn flip_sense(sense: CylindricalRadialSense) -> CylindricalRadialSense {
    match sense {
        CylindricalRadialSense::Outward => CylindricalRadialSense::Inward,
        CylindricalRadialSense::Inward => CylindricalRadialSense::Outward,
    }
}

fn prefix_query<'a>(
    trace: Trace<'a>,
    far_rail: MetricBezier<'a, 3>,
    sense: CylindricalRadialSense,
    contact_allowance: f64,
) -> CylindricalContactPrefixQuery<'a> {
    CylindricalContactPrefixQuery {
        seam: trace.query,
        far_rail,
        sense,
        contact_allowance,
        max_normalized_depth: 1.,
        options: Default::default(),
    }
}

fn certify_math<T, E: refusal::ProofFailure>(
    attempt: Attempt,
    query: &'static str,
    entities: impl IntoIterator<Item = HistorySource>,
    cancelled: &mut CancelPoll<'_>,
    run: impl FnOnce(&mut CancelPoll<'_>) -> Result<T, E>,
) -> Checked<T> {
    certify_cancellable(attempt, VALIDATION, query, entities, cancelled, run)
}

#[derive(Clone, Copy)]
struct EndBounds {
    prefix: f64,
    rate: f64,
    motion: f64,
    error: f64,
    radius_floor: f64,
    radius_ceiling: f64,
    local_radius_error: f64,
    tangent_error: f64,
}

impl EndBounds {
    fn from_prefix(
        tube: &Tube<'_>,
        trace: Trace<'_>,
        sense: CylindricalRadialSense,
        motion: f64,
        error: f64,
        prefix: &CertifiedCylindricalContactPrefix,
    ) -> Self {
        let pair = (
            prefix.normalized_depth_upper(),
            prefix.signed_squared_radius_derivative_lower(),
        );
        Self::from_parts(tube, trace, sense, (motion, error), pair)
    }

    fn from_parts(
        tube: &Tube<'_>,
        trace: Trace<'_>,
        sense: CylindricalRadialSense,
        (motion, error): (f64, f64),
        (prefix, rate): (f64, f64),
    ) -> Self {
        let (radii, radial) = (
            tube.storage.stored_radii(),
            tube.storage.radial_distance_bounds(),
        );
        let idx = usize::from(sense == CylindricalRadialSense::Inward);
        let local_radius_error = add(
            radial[idx],
            (trace.query.radius - radii[idx]).abs().next_up(),
        );
        let (radius_floor, radius_ceiling) =
            ((radii[0] - radial[0]).next_down(), add(radii[1], radial[1]));
        let tangent_error = tube.storage.scaled_ruling_bound();
        Self {
            prefix,
            rate,
            motion,
            error,
            radius_floor,
            radius_ceiling,
            local_radius_error,
            tangent_error,
        }
    }
}

fn same_height([a, b]: [MetricBezier<'_, 3>; 2]) -> bool {
    a.poles.len() == b.poles.len()
        && a.poles
            .iter()
            .zip(b.poles)
            .all(|(a, b)| a[2].to_bits() == b[2].to_bits())
}

fn ruling_motion([a, b]: [MetricBezier<'_, 3>; 2]) -> f64 {
    a.poles
        .iter()
        .zip(b.poles)
        .map(|(a, b)| add((a[0] - b[0]).abs().next_up(), (a[1] - b[1]).abs().next_up()))
        .fold(0., f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use martensite_tkmath::predicates::roots::metric_bounds::{
        BoundedArithmeticFailure, CylindricalSliceRefusal,
    };

    #[test]
    fn a_one_shot_cancel_inside_a_numeric_certificate_keeps_its_typed_cause() {
        let attempt = Attempt {
            attachment: FaceAttachmentId(1),
            revision: SupportRevision(2),
            kind: CylinderFeatureKind::Boss,
        };
        let mut polls = 0;
        let mut cancel = || {
            polls += 1;
            polls == 1
        };
        let error =
            certify_math(attempt, "corner test", [], &mut cancel, fail_after_poll).unwrap_err();
        assert_eq!(
            (polls, error.stage, error.class()),
            (1, VALIDATION, WrappedFailureClass::Cancelled)
        );
        assert_work_limit_source(&error);
    }

    fn fail_after_poll(poll: &mut CancelPoll<'_>) -> Result<(), CylindricalSliceRefusal> {
        assert!(poll());
        assert!(poll());
        Err(CylindricalSliceRefusal::Arithmetic(
            BoundedArithmeticFailure::WorkLimit {
                completed: 1,
                limit: 1,
            },
        ))
    }

    fn assert_work_limit_source(error: &CylinderFeatureFailure) {
        let source = std::error::Error::source(error)
            .and_then(|s| s.downcast_ref::<CylindricalSliceRefusal>());
        assert!(matches!(
            source,
            Some(CylindricalSliceRefusal::Arithmetic(
                BoundedArithmeticFailure::WorkLimit {
                    completed: 1,
                    limit: 1
                }
            ))
        ));
    }
}
