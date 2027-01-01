//! Certify decoded coefficients and require the native side net to retain those curves.
#[path = "storage_comparison.rs"]
mod comparison;
pub(super) use comparison::compare_flux;
#[path = "storage_cap_profile.rs"]
mod cap_profile;
#[path = "storage_capture.rs"]
mod capture;
#[path = "storage_flux.rs"]
mod flux;
#[path = "storage_incidence.rs"]
mod incidence;
#[path = "storage_profile.rs"]
mod profile;
#[cfg(test)]
#[path = "storage_tests.rs"]
pub(super) mod tests;
#[path = "storage_trims.rs"]
pub(in crate::surface_sketch::wrapped_profile) mod trims;
use profile::prove_profile;
#[cfg(test)]
#[path = "storage_cancellation_tests.rs"]
mod cancellation_tests;
use super::*;
use crate::surface_sketch::HistoryRole;
#[cfg(test)]
pub(super) use flux::certify_flux;
pub(super) use flux::{MAX_CERTIFIED_SPANS, certify_flux_with_cancel};
use martensite_tkmath::predicates::roots::metric_bounds::{
    CertifiedCylindricalDepths, CertifiedCylindricalFlux, CertifiedCylindricalLift,
    CertifiedCylindricalProfile, CertifiedCylindricalStorage, CertifiedCylindricalTrim,
    CylindricalDepthFailure, CylindricalFluxError, CylindricalFluxOptions, CylindricalFluxQuery,
    CylindricalFluxSpan, CylindricalLiftError, CylindricalProfileError, CylindricalProfileInterval,
    CylindricalProfileQuery, CylindricalSpanWorkspace, CylindricalStorageError,
    CylindricalStorageLimits, CylindricalStorageQuery, CylindricalTrimError, CylindricalTrimQuery,
    MetricBezier, certify_cylindrical_boundary_flux, certify_cylindrical_depths,
    certify_cylindrical_lift,
};
use std::collections::BTreeMap;

type Bindings<'a> = BTreeMap<BindingKey, &'a Shape>;

pub(super) struct StoredProof {
    pub span: CurveSpan,
    pub certificate: CertifiedCylindricalStorage,
    pub profile: CertifiedCylindricalProfile,
    pub cap_profile: CertifiedCylindricalProfile,
    pub cap_lift: CertifiedCylindricalLift,
    pub depths: CertifiedCylindricalDepths,
    pub trims: trims::TrimEvidence,
}

pub(in crate::surface_sketch::wrapped_profile) struct OwnedCurve {
    pub(in crate::surface_sketch::wrapped_profile) poles: Vec<[f64; 3]>,
    pub(in crate::surface_sketch::wrapped_profile) weights: Vec<f64>,
}
impl OwnedCurve {
    pub(in crate::surface_sketch::wrapped_profile) fn borrowed(&self) -> MetricBezier<'_, 3> {
        MetricBezier {
            poles: &self.poles,
            weights: Some(&self.weights),
        }
    }
}

#[derive(Debug)]
pub(super) struct StorageFailure {
    pub(in crate::surface_sketch::wrapped_profile) key: BindingKey,
    cause: StorageCause,
}
#[derive(Debug)]
enum StorageCause {
    Native(Box<Failure>),
    Certificate(Box<CylindricalStorageError>),
    Profile(Box<CylindricalProfileError>),
    Lift(Box<CylindricalLiftError>),
    CapResidual(Box<CylindricalTrimError>),
    Flux(Box<CylindricalFluxError>),
    Comparison(
        Box<martensite_tkmath::predicates::roots::metric_bounds::CylindricalMeasureComparisonError>,
    ),
    Depths(Box<CylindricalDepthFailure>),
    Trim {
        face: BindingKey,
        cause: Box<StorageFailure>,
    },
    Tolerance {
        actual: f64,
        maximum: f64,
    },
    Mismatch {
        field: &'static str,
        actual: Vec<u64>,
        expected: Vec<u64>,
    },
}
impl std::fmt::Display for StorageFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(cause) = self.primary_cause() {
            return write!(formatter, "{:?}: {cause}", self.key);
        }
        self.context_message(formatter)
    }
}
impl StorageFailure {
    fn primary_cause(&self) -> Option<&dyn std::fmt::Display> {
        match &self.cause {
            StorageCause::Comparison(cause) => Some(cause.as_ref()),
            StorageCause::Flux(cause) => Some(cause.as_ref()),
            StorageCause::Native(cause) => Some(cause.as_ref()),
            StorageCause::Certificate(cause) => Some(cause.as_ref()),
            StorageCause::CapResidual(cause) => Some(cause.as_ref()),
            StorageCause::Lift(cause) => Some(cause.as_ref()),
            StorageCause::Profile(cause) => Some(cause.as_ref()),
            StorageCause::Depths(cause) => Some(cause.as_ref()),
            _ => None,
        }
    }
    fn context_message(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.cause {
            StorageCause::Tolerance { actual, maximum } => {
                tolerance_message(formatter, self.key, *actual, *maximum)
            }
            StorageCause::Trim { face, cause } => trim_message(formatter, self.key, *face, cause),
            StorageCause::Mismatch {
                field,
                actual,
                expected,
            } => mismatch_message(formatter, self.key, field, actual, expected),
            _ => write!(formatter, "{:?}: {:?}", self.key, self.cause),
        }
    }
}

fn trim_message(
    formatter: &mut std::fmt::Formatter<'_>,
    key: BindingKey,
    face: BindingKey,
    cause: &StorageFailure,
) -> std::fmt::Result {
    write!(formatter, "{key:?} on face={face:?}: {cause}")
}

fn mismatch_message(
    formatter: &mut std::fmt::Formatter<'_>,
    key: BindingKey,
    field: &str,
    actual: &[u64],
    expected: &[u64],
) -> std::fmt::Result {
    write!(
        formatter,
        "{key:?} {field}: bits/counts={actual:?}; expected {expected:?}"
    )
}

fn tolerance_message(
    formatter: &mut std::fmt::Formatter<'_>,
    key: BindingKey,
    actual: f64,
    maximum: f64,
) -> std::fmt::Result {
    write!(
        formatter,
        "{key:?}: retained tolerance={actual}; expected finite nonnegative tolerance <= allocated {maximum}"
    )
}

#[cfg(test)]
pub(super) fn certify(
    original: &Request,
    request: &Request,
    bindings: &[(BindingKey, Shape)],
) -> Result<Vec<StoredProof>, StorageFailure> {
    certify_with_cancel(original, request, bindings, || false)
}
pub(super) fn certify_with_cancel(
    original: &Request,
    request: &Request,
    bindings: &[(BindingKey, Shape)],
    mut cancelled: impl FnMut() -> bool + Send,
) -> Result<Vec<StoredProof>, StorageFailure> {
    let indexed = index(bindings)?;
    capture::caps(request, &indexed)?;
    let authored = authored_index(original)?;
    let mut workspace = CylindricalSpanWorkspace::default();
    let pieces = request.loops.iter().flatten();
    pieces
        .map(|p| {
            certify_span(
                request,
                p,
                &indexed,
                &authored,
                &mut workspace,
                &mut cancelled,
            )
        })
        .collect()
}

pub(in crate::surface_sketch::wrapped_profile) fn index(
    bindings: &[(BindingKey, Shape)],
) -> Result<Bindings<'_>, StorageFailure> {
    let mut indexed = Bindings::new();
    for (key, shape) in bindings {
        if indexed.insert(*key, shape).is_some() {
            return Err(mismatch(*key, "history membership", vec![2], vec![1]));
        }
    }
    Ok(indexed)
}

fn certify_span(
    request: &Request,
    piece: &AuthoredPiece,
    bindings: &Bindings<'_>,
    authored: &BTreeMap<SurfaceCurveId, &[[f64; 2]]>,
    ws: &mut CylindricalSpanWorkspace,
    cancelled: &mut CancelPoll<'_>,
) -> Result<StoredProof, StorageFailure> {
    let curves = captured_span(piece, bindings)?;
    let borrowed = [&curves[0], &curves[1]];
    let reference = reference_proofs(request, piece.span, borrowed, authored, ws, &mut *cancelled)?;
    let trims = trims::certify(request, piece, borrowed, bindings, ws, cancelled)?;
    let cap_profile = cap_profile::certify(request, piece, borrowed[0], ws, &mut *cancelled)?;
    let cap_lift = prove_cap_lift(piece.span, [&reference.profile, &cap_profile], cancelled)?;
    Ok(reference.finish(piece.span, trims, cap_profile, cap_lift))
}
struct StoredReference {
    certificate: CertifiedCylindricalStorage,
    depths: CertifiedCylindricalDepths,
    profile: CertifiedCylindricalProfile,
}
fn reference_proofs(
    request: &Request,
    span: CurveSpan,
    curves: [&OwnedCurve; 2],
    authored: &BTreeMap<SurfaceCurveId, &[[f64; 2]]>,
    workspace: &mut CylindricalSpanWorkspace,
    cancelled: &mut CancelPoll<'_>,
) -> Result<StoredReference, StorageFailure> {
    let first_key = key(span, HistoryRole::FirstDepthEdge);
    let certificate = prove_captured(request, first_key, curves, workspace, &mut *cancelled)?;
    let depths = prove_depths(request, first_key, &certificate)?;
    let source = source_for_span(authored, span)?;
    let profile = prove_profile(request, span, curves[0], source, workspace, cancelled)?;
    Ok(StoredReference {
        certificate,
        depths,
        profile,
    })
}
fn prove_cap_lift(
    span: CurveSpan,
    sources: [&CertifiedCylindricalProfile; 2],
    cancelled: &mut CancelPoll<'_>,
) -> Result<CertifiedCylindricalLift, StorageFailure> {
    certify_cylindrical_lift(sources, Default::default(), cancelled).map_err(|cause| {
        StorageFailure {
            key: key(span, HistoryRole::FirstDepthEdge),
            cause: StorageCause::Lift(Box::new(cause)),
        }
    })
}
impl StoredReference {
    fn finish(
        self,
        span: CurveSpan,
        trims: trims::TrimEvidence,
        cap_profile: CertifiedCylindricalProfile,
        cap_lift: CertifiedCylindricalLift,
    ) -> StoredProof {
        StoredProof {
            span,
            certificate: self.certificate,
            profile: self.profile,
            cap_profile,
            cap_lift,
            depths: self.depths,
            trims,
        }
    }
}

fn source_for_span<'a>(
    authored: &BTreeMap<SurfaceCurveId, &'a [[f64; 2]]>,
    span: CurveSpan,
) -> Result<&'a [[f64; 2]], StorageFailure> {
    authored.get(&span.curve).copied().ok_or_else(|| {
        mismatch(
            key(span, HistoryRole::FirstDepthEdge),
            "authored curve membership",
            vec![0],
            vec![1],
        )
    })
}

pub(in crate::surface_sketch::wrapped_profile) fn captured_span(
    piece: &AuthoredPiece,
    bindings: &Bindings<'_>,
) -> Result<[OwnedCurve; 2], StorageFailure> {
    let a = capture::curve(key(piece.span, HistoryRole::FirstDepthEdge), bindings)?;
    let b = capture::curve(key(piece.span, HistoryRole::LastDepthEdge), bindings)?;
    capture::side(key(piece.span, HistoryRole::SideFace), [&a, &b], bindings)?;
    incidence::span(piece, [&a, &b], bindings)?;
    Ok([a, b])
}

fn prove_captured(
    request: &Request,
    key: BindingKey,
    curves: [&OwnedCurve; 2],
    workspace: &mut CylindricalSpanWorkspace,
    cancelled: &mut CancelPoll<'_>,
) -> Result<CertifiedCylindricalStorage, StorageFailure> {
    let query = CylindricalStorageQuery {
        curves: curves.map(OwnedCurve::borrowed),
        radii: request.depths.map(|depth| request.radius + depth),
        limits: CylindricalStorageLimits::uniform(storage_share(request.tolerance)),
        options: Default::default(),
    };
    workspace
        .certify_storage(query, cancelled)
        .map_err(|cause| StorageFailure {
            key,
            cause: StorageCause::Certificate(Box::new(cause)),
        })
}

pub(in crate::surface_sketch::wrapped_profile) fn key(
    span: CurveSpan,
    role: HistoryRole,
) -> BindingKey {
    BindingKey {
        source: Source::Span(span),
        role,
    }
}

pub(in crate::surface_sketch::wrapped_profile) fn lookup<'a>(
    key: BindingKey,
    bindings: &Bindings<'a>,
) -> Result<&'a Shape, StorageFailure> {
    bindings
        .get(&key)
        .copied()
        .ok_or_else(|| mismatch(key, "history membership", vec![0], vec![1]))
}

fn native<T>(key: BindingKey, result: Result<T, Failure>) -> Result<T, StorageFailure> {
    result.map_err(|cause| StorageFailure {
        key,
        cause: StorageCause::Native(Box::new(cause)),
    })
}

fn mismatch(
    key: BindingKey,
    field: &'static str,
    actual: Vec<u64>,
    expected: Vec<u64>,
) -> StorageFailure {
    StorageFailure {
        key,
        cause: StorageCause::Mismatch {
            field,
            actual,
            expected,
        },
    }
}

pub(in crate::surface_sketch::wrapped_profile) fn storage_share(tolerance: f64) -> f64 {
    let nearest = tolerance / 1000.;
    if nearest == 0. {
        return 0.;
    }
    nearest.next_down()
}

pub(super) fn authored_index(
    request: &Request,
) -> Result<BTreeMap<SurfaceCurveId, &[[f64; 2]]>, StorageFailure> {
    let mut result = BTreeMap::new();
    for piece in request.loops.iter().flatten() {
        if result
            .insert(piece.span.curve, piece.poles.as_slice())
            .is_some()
        {
            return Err(mismatch(
                key(piece.span, HistoryRole::FirstDepthEdge),
                "authored curve membership",
                vec![2],
                vec![1],
            ));
        }
    }
    Ok(result)
}

fn prove_depths(
    request: &Request,
    key: BindingKey,
    storage: &CertifiedCylindricalStorage,
) -> Result<CertifiedCylindricalDepths, StorageFailure> {
    certify_cylindrical_depths(
        request.radius,
        request.depths,
        storage,
        storage_share(request.tolerance),
    )
    .map_err(|cause| StorageFailure {
        key,
        cause: StorageCause::Depths(Box::new(cause)),
    })
}

#[path = "storage_cause_cancellation.rs"]
mod cause_cancellation;

impl StorageFailure {
    pub(super) fn public_class(&self) -> WrappedFailureClass {
        use StorageCause as C;
        match &self.cause {
            C::Native(_) => WrappedFailureClass::Native,
            C::Trim { cause, .. } => cause.public_class(),
            C::Certificate(_)
            | C::Profile(_)
            | C::Lift(_)
            | C::CapResidual(_)
            | C::Flux(_)
            | C::Comparison(_)
            | C::Depths(_)
            | C::Tolerance { .. }
            | C::Mismatch { .. } => WrappedFailureClass::Incomplete,
        }
    }
}
impl std::error::Error for StorageFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        use StorageCause as C;
        match &self.cause {
            C::Native(cause) => Some(cause.as_ref()),
            C::Certificate(cause) => Some(cause.as_ref()),
            C::Profile(cause) => Some(cause.as_ref()),
            C::CapResidual(cause) => Some(cause.as_ref()),
            C::Flux(cause) => Some(cause.as_ref()),
            C::Comparison(cause) => Some(cause.as_ref()),
            C::Depths(cause) => Some(cause.as_ref()),
            C::Trim { cause, .. } => Some(cause.as_ref()),
            C::Lift(_) | C::Tolerance { .. } | C::Mismatch { .. } => None,
        }
    }
}
