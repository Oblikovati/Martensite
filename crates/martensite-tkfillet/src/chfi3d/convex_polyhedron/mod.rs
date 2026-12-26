//! Conditioned fast path for rounding every edge of a convex polyhedron with one constant
//! circular radius via exact morphological shrink-and-expand `(P ⊖ B_R) ⊕ B_R` (#699).
mod detect;
mod expand;
mod shrink;
mod shrink_verify;
mod sphere_face;
mod vec3;

use crate::chfi3d::ChFi3dFilBuilder;
use martensite_tkbrep::topods::Shape;
use martensite_tkernel::standard::Failure;
use shrink::ShrinkOutcome;

/// Attempts the exact `(P ⊖ B_R) ⊕ B_R` construction when `builder` specifies a constant
/// circular fillet on every edge of a strictly convex polyhedron solid.
///
/// Returns:
/// - `Ok(Some(shape))` when the fast path built a `BRepCheckAnalyzer`-valid closed solid.
/// - `Ok(None)` when the input is ineligible or on a zero-volume boundary (caller falls
///   through to the general pipeline).
/// - `Err(Failure)` with type `ChFi3d_ConvexRoundDecline` when `P` is a strictly convex
///   polyhedron whose shrunk core `P ⊖ B_R` is strictly empty (no inscribed ball of radius `R`).
pub(crate) fn try_compute_convex_polyhedron(
    builder: &ChFi3dFilBuilder,
) -> Result<Option<Shape>, Failure> {
    let Some(input) = detect::detect_convex_polyhedron(builder)? else {
        return Ok(None);
    };
    let shrunk = match shrink::shrink_polyhedron(&input) {
        ShrinkOutcome::Polyhedron(poly) => poly,
        ShrinkOutcome::DegenerateBoundary => return Ok(None),
        ShrinkOutcome::StrictlyEmpty => {
            return Err(Failure::with_message(
                "ChFi3d_ConvexRoundDecline",
                &format!(
                    "convex polyhedron has no inscribed ball of radius {}",
                    input.radius
                ),
            ));
        }
    };
    expand::expand_polyhedron(&shrunk, input.radius)
}
