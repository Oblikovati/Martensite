//! The boundary knots of behavior 2: where a straight boundary curve crosses the continuity
//! breaks of the surface (#700).
use super::face::BRepGPropFace;
use super::gauss_adaptive_u::{continuity_breaks, merged_knots};
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkmath::geom_abs::CurveType;

/// The knots of a boundary joined with the parameters where a line pcurve crosses a `CN`
/// break of the surface in U or V. The outer integrand is not smooth there, so a span that
/// crosses one converges slowly (the pipe face of `bug31631` ran out of bisections).
/// Other pcurves keep their own knots.
///
/// `let knots = boundary_knots(&tool, &native, (0., 1.))?;`
pub(super) fn boundary_knots(
    surface: &BRepGPropFace,
    native: &[f64],
    (l1, l2): (f64, f64),
) -> Result<Vec<f64>, Failure> {
    if surface.curve.get_type()? != CurveType::Line {
        return Ok(native.to_vec());
    }
    let (start, direction) = surface.d12d(l1)?;
    let mut crossings = Vec::new();
    for (in_u, origin, speed) in [
        (true, start.x(), direction.x()),
        (false, start.y(), direction.y()),
    ] {
        let breaks = continuity_breaks(surface, in_u)?;
        crossings.extend(line_crossings(&breaks, origin, speed, (l1, l2)));
    }
    Ok(merged_knots(native, &crossings))
}

/// The parameters in `(l1, l2)` where `origin + (l - l1) * speed` meets one of `breaks`;
/// none when the line does not move in that direction.
fn line_crossings(breaks: &[f64], origin: f64, speed: f64, (l1, l2): (f64, f64)) -> Vec<f64> {
    if speed == 0.0 {
        return Vec::new();
    }
    let (low, high) = if l1 < l2 { (l1, l2) } else { (l2, l1) };
    breaks
        .iter()
        .map(|b| l1 + (b - origin) / speed)
        .filter(|l| low < *l && *l < high)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::line_crossings;

    #[test]
    fn crossings_are_the_inner_break_parameters_of_the_line() {
        // v = 2 + 0.5 (l - 1) meets v = 2.5 at l = 2 and v = 3 at l = 3; v = 1 and 9 are outside.
        let found = line_crossings(&[1., 2.5, 3., 9.], 2., 0.5, (1., 5.));
        assert_eq!(found, vec![2., 3.]);
        assert!(line_crossings(&[2.5], 2., 0., (1., 5.)).is_empty());
    }
}
