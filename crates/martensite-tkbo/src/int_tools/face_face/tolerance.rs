//! Reached 3D tolerance uses pcurve deviations when available, surface projection otherwise.
use super::distance;
use super::distance_local::CurveUvHints;
use super::*;
impl FaceFace {
    pub(super) fn compute_tolerance_reached(&mut self, parallel: bool) -> Result<(), Failure> {
        let [first, last] = self.kernel.face_tolerances;
        let minimum = if first < last { last } else { first };
        for curve in &mut self.curves {
            if curve.curve().is_null() {
                continue;
            }
            let hints = lookup_curve_hints(&self.curve_hints, curve);
            let pairs = (&self.surfaces, &self.faces, &*self.context);
            let tolerance = curve_deviation(curve, pairs, hints, parallel)?;
            curve.set_tolerance(tolerance);
            if curve.tangential_tolerance() < minimum {
                curve.set_tangential_tolerance(minimum);
            }
        }
        Ok(())
    }
}

fn lookup_curve_hints<'a>(
    entries: &'a [(usize, CurveUvHints)],
    curve: &Curve,
) -> Option<&'a CurveUvHints> {
    let key = curve.curve().object_address() as usize;
    entries
        .iter()
        .rev()
        .find(|(addr, _)| *addr == key)
        .map(|(_, h)| h)
}

fn curve_deviation(
    curve: &Curve,
    (surfaces, faces, context): (&[Handle<GeomAdaptorSurface>; 2], &[Face; 2], &Context),
    hints: Option<&CurveUvHints>,
    parallel: bool,
) -> Result<f64, Failure> {
    let geometry = curve.curve();
    let range = (geometry.first_parameter(), geometry.last_parameter());
    let mut tolerance = curve.tolerance();
    for (idx, pcurve) in [curve.first_curve2d(), curve.second_curve2d()]
        .into_iter()
        .enumerate()
    {
        let (valid, reached) = if pcurve.is_null() {
            let uv = hints.map_or(&[][..], |h| h.uv_slice(idx));
            (
                true,
                distance::face_distance(geometry, range, &faces[idx], context, uv)?,
            )
        } else {
            pcurve_deviation(geometry, pcurve, &surfaces[idx], range, parallel)?
        };
        if valid && reached > tolerance {
            tolerance = reached;
        }
    }
    Ok(tolerance)
}

fn pcurve_deviation(
    geometry: &Handle<dyn martensite_tkg3d::geom::GeomCurve>,
    pcurve: &Handle<dyn martensite_tkg2d::geom2d::Geom2dCurve>,
    surface: &GeomAdaptorSurface,
    range: (f64, f64),
    parallel: bool,
) -> Result<(bool, f64), Failure> {
    let mut reached = 0.;
    let mut parameter = 0.;
    let valid = Tools::compute_tolerance(
        geometry,
        pcurve,
        &surface.surface(),
        range.0,
        range.1,
        &mut reached,
        &mut parameter,
        precision::p_confusion(),
        parallel,
    )?;
    Ok((valid, reached))
}
