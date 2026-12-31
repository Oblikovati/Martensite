//! The boundary knots of behavior 2: where a boundary curve crosses the continuity breaks
//! of the surface (#700).
use super::face::BRepGPropFace;
use super::gauss_adaptive_u::{continuity_breaks, merged_knots};
use martensite_tkernel::standard::Failure;

/// Samples per span of the native knots when searching for crossings.
const SAMPLES_PER_SPAN: usize = 16;
/// Bisection steps; 60 halvings reach the binary64 resolution of any span.
const BISECTIONS: usize = 60;

/// The knots of a boundary joined with the parameters where its pcurve crosses a `CN`
/// break of the surface in U or V. The outer integrand is not smooth there, so a span that
/// crosses one converges slowly and its two-order error estimate can be too small (the pipe
/// face of `bug31631` ran out of bisections; the torus of `bug26138` read back from IGES
/// missed its target). A dense break cluster is kept: at the rim of the approximated offset
/// faces of `bug23706_3` it marks a folded band whose area a fine classified grid confirms.
///
/// `let knots = boundary_knots(&tool, &native)?;`
pub(super) fn boundary_knots(surface: &BRepGPropFace, native: &[f64]) -> Result<Vec<f64>, Failure> {
    let mut u_breaks = continuity_breaks(surface, true)?;
    let mut v_breaks = continuity_breaks(surface, false)?;
    if let Some([umin, umax, vmin, vmax]) = surface.curve_uv_envelope(native) {
        u_breaks.retain(|&level| level >= umin && level <= umax);
        v_breaks.retain(|&level| level >= vmin && level <= vmax);
    }
    if u_breaks.is_empty() && v_breaks.is_empty() {
        return Ok(native.to_vec());
    }
    let samples = sampled_points(surface, native)?;
    let mut crossings = Vec::new();
    for level in u_breaks {
        crossings.extend(level_crossings(surface, &samples, true, level)?);
    }
    for level in v_breaks {
        crossings.extend(level_crossings(surface, &samples, false, level)?);
    }
    Ok(merged_knots(native, &crossings))
}

/// The pcurve parameters and points at `SAMPLES_PER_SPAN` steps of every native span.
fn sampled_points(
    surface: &BRepGPropFace,
    native: &[f64],
) -> Result<Vec<(f64, [f64; 2])>, Failure> {
    let mut samples = Vec::new();
    for span in native.windows(2) {
        for step in 0..SAMPLES_PER_SPAN {
            let l = span[0] + (span[1] - span[0]) * step as f64 / SAMPLES_PER_SPAN as f64;
            samples.push((l, uv(surface, l)?));
        }
    }
    if let Some(last) = native.last() {
        samples.push((*last, uv(surface, *last)?));
    }
    Ok(samples)
}

fn uv(surface: &BRepGPropFace, l: f64) -> Result<[f64; 2], Failure> {
    let point = surface.value2d(l)?;
    Ok([point.x(), point.y()])
}

/// The parameters strictly between samples where the U (or V) coordinate of the pcurve
/// passes `level`, each refined by bisection of the bracketing sample pair.
fn level_crossings(
    surface: &BRepGPropFace,
    samples: &[(f64, [f64; 2])],
    in_u: bool,
    level: f64,
) -> Result<Vec<f64>, Failure> {
    let axis = usize::from(!in_u);
    let mut found = Vec::new();
    let last = samples.len().saturating_sub(1);
    for (index, pair) in samples.windows(2).enumerate() {
        let (a, b) = (pair[0].1[axis] - level, pair[1].1[axis] - level);
        // A sample exactly on the break, reached from off it, is the crossing itself (the
        // ends are knots already; a pcurve that runs along the break crosses nothing).
        if b == 0.0 && a != 0.0 && index + 1 < last {
            found.push(pair[1].0);
        }
        if a == 0.0 || b == 0.0 || (a < 0.0) == (b < 0.0) {
            continue;
        }
        found.push(bisected(surface, (pair[0].0, a), pair[1].0, (axis, level))?);
    }
    Ok(found)
}

/// The parameter in `(l0, l1)` where the coordinate `axis` of the pcurve meets `level`,
/// given the signed offset `f0` at `l0` (the offset at `l1` has the other sign).
fn bisected(
    surface: &BRepGPropFace,
    (mut l0, mut f0): (f64, f64),
    mut l1: f64,
    (axis, level): (usize, f64),
) -> Result<f64, Failure> {
    for _ in 0..BISECTIONS {
        let mid = 0.5 * (l0 + l1);
        let f = uv(surface, mid)?[axis] - level;
        if (f < 0.0) == (f0 < 0.0) {
            (l0, f0) = (mid, f);
        } else {
            l1 = mid;
        }
    }
    Ok(0.5 * (l0 + l1))
}
