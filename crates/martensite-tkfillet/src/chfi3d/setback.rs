//! Corner setbacks (#698): at a vertex where three or more blends meet, a blend with a
//! setback stops at that distance from the vertex and the plate corner fills the rest.
use crate::chfi_ds::{StripeHandle, lock};
use crate::chfi3d::builder::spine_of;
use martensite_tkbrep::topods::Vertex;
use martensite_tkernel::standard::Failure;

/// The kind name of every corner-setback decline.
pub const SETBACK_DECLINE: &str = "ChFi3d_SetbackDecline";

/// A corner-setback decline with the offending value and the expected shape;
/// `setback_decline("setback = -1, expected a positive distance")`.
pub(crate) fn setback_decline(detail: &str) -> Failure {
    Failure::with_message(SETBACK_DECLINE, detail)
}

/// The setback of the contour of `stripe` at `v`, None without one (or for a chamfer);
/// `setback_of(&stripe, &vertex)?`.
pub(crate) fn setback_of(stripe: &StripeHandle, v: &Vertex) -> Result<Option<f64>, Failure> {
    let sp = spine_of(stripe)?;
    let g = lock(&sp);
    Ok(g.as_fil_spine().and_then(|f| f.setback(v)))
}

/// Whether one of `stripes` has a setback at `v`; a decline when it has one and fewer
/// than three blends meet there, since two blends meet without a corner patch.
pub(crate) fn has_setback(stripes: &[StripeHandle], v: &Vertex) -> Result<bool, Failure> {
    let mut any = false;
    for st in stripes {
        any |= setback_of(st, v)?.is_some();
    }
    if any && stripes.len() < 3 {
        return Err(setback_decline(&format!(
            "setback at a vertex where {} blends meet, expected 3 or more",
            stripes.len()
        )));
    }
    Ok(any)
}

/// Whether `error` is a setback decline, which must reach the caller by name instead of
/// being kept as a faulty vertex.
pub(crate) fn is_setback_decline(error: &Failure) -> bool {
    error.exception_type() == SETBACK_DECLINE
}
