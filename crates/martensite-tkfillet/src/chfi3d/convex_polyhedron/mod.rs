//! Conditioned fast path for rounding every edge of a convex polyhedron with one constant
//! circular radius via exact morphological shrink-and-expand `(P ⊖ B_R) ⊕ B_R` (#699).
mod detect;
mod expand;
mod geom;
mod history;
mod inradius;
mod shrink;
mod shrink_verify;
mod sphere_face;
mod types;
mod validate;

pub(crate) use history::apply_convex_polyhedron_result;
pub(crate) use types::ConvexPolyhedronResult;

use crate::chfi3d::ChFi3dFilBuilder;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use types::ConvexPolyhedronInput;

/// Failure kind name returned when a convex polyhedron rounding request is geometrically
/// infeasible or unsupported by the exact spherical-corner construction (#699).
pub(crate) const CONVEX_ROUND_DECLINE: &str = "ChFi3d_ConvexRoundDecline";

/// Constructs a `ChFi3d_ConvexRoundDecline` failure carrying the offending values and
/// expected shape.
pub(crate) fn convex_round_decline(detail: &str) -> Failure {
    Failure::with_message(CONVEX_ROUND_DECLINE, detail)
}

/// Attempts the exact `(P ⊖ B_R) ⊕ B_R` construction when `builder` specifies a constant
/// circular fillet on every edge of a strictly convex polyhedron solid.
///
/// Returns:
/// - `Ok(Some(outcome))` when the fast path built and validated a closed solid wrapped in
///   a `Compound` with full history metadata.
/// - `Ok(None)` when the input is ineligible (non-convex, partial edges, variable/non-circular
///   law, or non-`Rational` section shape on a `<= 3`-valent polyhedron).
/// - `Err(Failure)` with type `ChFi3d_ConvexRoundDecline` when `R` meets or exceeds the
///   exact polyhedron inradius, produces a lower-dimensional/degenerate core, or asks for a
///   non-`Rational` section shape on a `4+`-valent polyhedron apex.
pub(crate) fn try_compute_convex_polyhedron(
    builder: &ChFi3dFilBuilder,
) -> Result<Option<ConvexPolyhedronResult>, Failure> {
    let Some(input) = detect::detect_convex_polyhedron(builder)? else {
        return Ok(None);
    };
    let Some(inradius) = check_exact_inradius(&input)? else {
        return Ok(None);
    };
    let shrunk = shrink::shrink_polyhedron(&input, inradius)?;
    let outcome = expand::expand_polyhedron(&input, &shrunk)?;
    Ok(Some(outcome))
}

/// Computes the exact inradius of `input`, declining strictly infeasible radii
/// (`radius > inradius + eps`) and returning `Ok(None)` on exact boundary slabs
/// (`|radius - inradius| <= eps`) so `ChFi3d` builds the valid lower-dimensional core.
fn check_exact_inradius(input: &ConvexPolyhedronInput) -> Result<Option<f64>, Failure> {
    let inradius = inradius::compute_exact_inradius(&input.planes, &input.vertices, input.diag)
        .ok_or_else(|| inradius_unavailable(input))?;
    let eps = (1.0e-9 * input.diag).max(precision::confusion());
    if input.radius > inradius + eps {
        return Err(convex_round_decline(&format!(
            "convex polyhedron radius = {} exceeds exact inradius = {}, expected 0 < radius < {}",
            input.radius, inradius, inradius
        )));
    }
    if input.radius >= inradius - eps {
        return Ok(None);
    }
    Ok(Some(inradius))
}

fn inradius_unavailable(input: &ConvexPolyhedronInput) -> Failure {
    convex_round_decline(&format!(
        "could not certify positive inradius for convex polyhedron with {} faces (radius = {}), expected bounded polyhedron with inradius > 0",
        input.planes.len(),
        input.radius
    ))
}
