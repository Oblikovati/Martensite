//! The range of a face-face blend guide (#698): the guide parameters where the contacts
//! of the ball lie on both faces. The contact curve on a face leaves it only where it
//! crosses an edge of the face, and the face surface is at the radius from the guide
//! only at the contacts, so the crossings are the points of the edges at the radius from
//! the guide. Between two crossings a contact is inside a face or outside it all along,
//! so one point of each piece classifies the piece.
use super::{FacePair, face_blend_decline};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::geom::{GeomCurve, GeomSurface};
use martensite_tkg3d::geom_adaptor::GeomAdaptorCurve;
use martensite_tkg3d::top_abs::{ShapeEnum, State};
use martensite_tkgeomalgo::geom_api::{ExtremaCurveCurve, ProjectPointOnSurf};
use martensite_tkgeombase::extrema::ExtAlgo;
use martensite_tktopalgo::brep_class::BRepClassFaceClassifier;

/// Spatial 3d tolerance for edge-to-guide distance crossings and face classification
/// (tol:modelling, the confusion of the kernel).
const CROSSING_TOLERANCE_3D: f64 = precision::confusion();

/// The parameter step from a crossing into an unbounded end piece of the guide; any
/// point of that piece classifies it (tol:none, a parameter offset).
const END_PIECE_STEP: f64 = 1.;

/// A decline for an edge of `face` that runs along the contact curve, where the range
/// has no end.
fn along_an_edge(distance: f64) -> Failure {
    face_blend_decline(&format!(
        "an edge runs along the contact curve at the radius {distance} from the guide, expected edges that cross it"
    ))
}

/// Converts the 3d crossing tolerance into the 1d parameter tolerance of `curve`.
fn guide_param_tolerance(curve: &Handle<dyn GeomCurve>) -> Result<f64, Failure> {
    let adaptor = GeomAdaptorCurve::with_curve(curve)?;
    Ok(adaptor
        .resolution(CROSSING_TOLERANCE_3D)?
        .max(precision::p_confusion()))
}

/// Collects guide parameters from `ext` whose distance equals `radius` within 3d tolerance.
fn collect_crossing_hits(ext: &ExtremaCurveCurve, radius: f64) -> Result<Vec<f64>, Failure> {
    let mut hits = Vec::new();
    for i in 1..=ext.nb_extrema() {
        if (ext.distance(i)? - radius).abs() <= CROSSING_TOLERANCE_3D {
            hits.push(ext.parameters(i)?.1);
        }
    }
    Ok(hits)
}

/// Guide parameters where `edge` comes within `CROSSING_TOLERANCE_3D` of `radius` from `guide`.
fn edge_crossings(
    edge: &Edge,
    face: &Face,
    guide: &Handle<dyn GeomCurve>,
    range: (f64, f64),
    radius: f64,
) -> Result<Vec<f64>, Failure> {
    let (c, first, last) = BRepTool::curve(edge)?;
    if c.is_null() || BRepTool::is_closed_on_face(edge, face)? {
        return Ok(Vec::new());
    }
    let ext = ExtremaCurveCurve::with_ranges(&c, guide, (first, last), range)?;
    let parallel = ext.is_parallel()?;
    if parallel
        && ext.nb_extrema() > 0
        && (ext.distance(1)? - radius).abs() <= CROSSING_TOLERANCE_3D
    {
        return Err(along_an_edge(ext.distance(1)?));
    }
    if parallel {
        return Ok(Vec::new());
    }
    collect_crossing_hits(&ext, radius)
}

/// The guide parameters where the contact curve on `face` crosses an edge of it.
fn crossings(face: &Face, guide: &Handle<dyn GeomCurve>, radius: f64) -> Result<Vec<f64>, Failure> {
    let g = guide.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!("FaceBlend: guide handle is null for radius = {radius}, expected a GeomCurve"),
        )
    })?;
    let range = (g.first_parameter(), g.last_parameter());
    let mut found = Vec::new();
    let mut ex = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        let edge = topods::edge(ex.current())?;
        ex.next()?;
        found.extend(edge_crossings(&edge, face, guide, range, radius)?);
    }
    Ok(found)
}

/// Whether the contact at the guide parameter `t`, the foot of the ball center on
/// `base`, lies on `face`.
fn contact_on(
    face: &Face,
    base: &Handle<dyn GeomSurface>,
    guide: &dyn GeomCurve,
    t: f64,
) -> Result<bool, Failure> {
    let center = guide.value(t)?;
    let contact = ProjectPointOnSurf::with_surface(center, base, ExtAlgo::Grad)?.nearest_point()?;
    let state = BRepClassFaceClassifier::with_face_point3d(
        face,
        &contact,
        CROSSING_TOLERANCE_3D,
        false,
        0.1,
    )?
    .state();
    Ok(state == State::In || state == State::On)
}

/// A point of the piece `[a, b]` of the guide, which may be unbounded at one end.
fn piece_point(a: f64, b: f64) -> f64 {
    match (a.is_finite(), b.is_finite()) {
        (true, true) => 0.5 * (a + b),
        (false, true) => b - END_PIECE_STEP,
        (true, false) => a + END_PIECE_STEP,
        (false, false) => 0.,
    }
}

/// Converts the kernel's infinite parameter sentinel into IEEE infinity.
fn finite_bound(t: f64) -> f64 {
    if precision::is_negative_infinite(t) {
        f64::NEG_INFINITY
    } else if precision::is_positive_infinite(t) {
        f64::INFINITY
    } else {
        t
    }
}

/// Sorted guide boundary parameters from the curve ends and `cuts`.
fn sorted_bounds(guide: &dyn GeomCurve, mut cuts: Vec<f64>) -> Vec<f64> {
    cuts.sort_by(f64::total_cmp);
    let mut bounds = Vec::with_capacity(cuts.len() + 2);
    bounds.push(finite_bound(guide.first_parameter()));
    bounds.extend(cuts);
    bounds.push(finite_bound(guide.last_parameter()));
    bounds
}

/// The pieces of the guide between its ends and the crossings `cuts`, each with
/// whether the contacts lie on both faces there.
fn classified_pieces(
    guide: &dyn GeomCurve,
    cuts: Vec<f64>,
    pair: &FacePair<'_>,
    tol_param: f64,
) -> Result<Vec<(f64, f64, bool)>, Failure> {
    let bounds = sorted_bounds(guide, cuts);
    let mut pieces = Vec::new();
    for w in bounds.windows(2) {
        if w[1] - w[0] <= tol_param {
            continue;
        }
        let t = piece_point(w[0], w[1]);
        let on = contact_on(pair.faces[0], &pair.bases[0], guide, t)?
            && contact_on(pair.faces[1], &pair.bases[1], guide, t)?;
        pieces.push((w[0], w[1], on));
    }
    Ok(pieces)
}

/// Joins the first and last covered runs across a periodic guide's seam when both touch it.
fn wrap_periodic_seam(
    runs: &mut Vec<(f64, f64)>,
    pieces: &[(f64, f64, bool)],
    period: Option<f64>,
) {
    let wraps = pieces.first().is_some_and(|p| p.2) && pieces.last().is_some_and(|p| p.2);
    let Some(period) = period.filter(|_| wraps && runs.len() > 1) else {
        return;
    };
    let first = runs.remove(0);
    if let Some(last) = runs.last_mut() {
        last.1 = first.1 + period;
    }
}

/// The ranges where the contacts lie on both faces: the runs of covered pieces, the
/// last joined to the first across the seam of a periodic guide.
fn covered_runs(pieces: &[(f64, f64, bool)], period: Option<f64>) -> Vec<(f64, f64)> {
    let mut runs: Vec<(f64, f64)> = Vec::new();
    let mut open = false;
    for &(a, b, on) in pieces {
        match (on, open, runs.last_mut()) {
            (true, true, Some(last)) => last.1 = b,
            (true, _, _) => runs.push((a, b)),
            _ => {}
        }
        open = on;
    }
    wrap_periodic_seam(&mut runs, pieces, period);
    runs
}

/// Extracts the unique finite run from `runs`, or declines with offending values.
fn single_bounded_run(runs: &[(f64, f64)]) -> Result<(f64, f64), Failure> {
    match runs {
        [(lo, hi)] if lo.is_finite() && hi.is_finite() => Ok((*lo, *hi)),
        [(lo, hi)] => Err(face_blend_decline(&format!(
            "the contacts lie on both faces over the unbounded guide range [{lo}, {hi}], expected bounded faces"
        ))),
        _ => Err(face_blend_decline(&format!(
            "the contacts lie on both faces over {} separate guide ranges {runs:?}, expected one",
            runs.len()
        ))),
    }
}

/// The guide range where the contacts of the ball lie on both faces; a decline when
/// they lie on both nowhere, on several separate ranges, or on an unbounded one.
pub(super) fn covered_range(
    curve: &Handle<dyn GeomCurve>,
    pair: &FacePair<'_>,
    radius: f64,
) -> Result<(f64, f64), Failure> {
    let c = curve.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!("FaceBlend: guide handle is null for radius = {radius}, expected a GeomCurve"),
        )
    })?;
    let mut cuts = crossings(pair.faces[0], curve, radius)?;
    cuts.extend(crossings(pair.faces[1], curve, radius)?);
    let tol_param = guide_param_tolerance(curve)?;
    let pieces = classified_pieces(c, cuts, pair, tol_param)?;
    let period = if c.is_periodic() {
        Some(c.period()?)
    } else {
        None
    };
    single_bounded_run(&covered_runs(&pieces, period))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_runs_join_adjacent_pieces_and_wrap_a_periodic_seam() {
        let pieces = [
            (0., 1., true),
            (1., 2., true),
            (2., 3., false),
            (3., 4., true),
        ];
        assert_eq!(covered_runs(&pieces, None), vec![(0., 2.), (3., 4.)]);
        assert_eq!(covered_runs(&pieces, Some(4.)), vec![(3., 6.)]);
        assert_eq!(covered_runs(&[(0., 4., false)], None), vec![]);
    }

    #[test]
    fn piece_point_lies_inside_bounded_and_unbounded_pieces() {
        assert_eq!(piece_point(1., 3.), 2.);
        assert!(piece_point(f64::NEG_INFINITY, 3.) < 3.);
        assert!(piece_point(1., f64::INFINITY) > 1.);
    }
}
