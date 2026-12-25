//! The range of a face-face blend guide (#698): the guide parameters where the contacts
//! of the ball lie on both faces. The contact curve on a face leaves it only where it
//! crosses an edge of the face, and the face surface is at the radius from the guide
//! only at the contacts, so the crossings are the points of the edges at the radius from
//! the guide. Between two crossings a contact is inside a face or outside it all along,
//! so one point of each piece classifies the piece.
use super::face_blend_decline;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomCurve, GeomSurface};
use martensite_tkg3d::top_abs::{ShapeEnum, State};
use martensite_tkgeomalgo::geom_api::{ExtremaCurveCurve, ProjectPointOnSurf};
use martensite_tkgeombase::extrema::ExtAlgo;
use martensite_tktopalgo::brep_class::BRepClassFaceClassifier;

/// The tolerance of a crossing and of the classification; tol:modelling, the confusion
/// of the kernel.
const CROSSING_TOLERANCE: f64 = 1e-7;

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

/// The guide parameters where the contact curve on `face` crosses an edge of it.
fn crossings(face: &Face, guide: &Handle<dyn GeomCurve>, radius: f64) -> Result<Vec<f64>, Failure> {
    let g = guide
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null guide"))?;
    let range = (g.first_parameter(), g.last_parameter());
    let mut found = Vec::new();
    let mut ex = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        let edge = topods::edge(ex.current())?;
        ex.next()?;
        let (c, first, last) = BRepTool::curve(&edge)?;
        if c.is_null() || BRepTool::is_closed_on_face(&edge, face)? {
            continue;
        }
        let ext = ExtremaCurveCurve::with_ranges(&c, guide, (first, last), range)?;
        if ext.is_parallel()?
            && ext.nb_extrema() > 0
            && (ext.distance(1)? - radius).abs() <= CROSSING_TOLERANCE
        {
            return Err(along_an_edge(ext.distance(1)?));
        }
        for i in 1..=ext.nb_extrema() {
            if !ext.is_parallel()? && (ext.distance(i)? - radius).abs() <= CROSSING_TOLERANCE {
                found.push(ext.parameters(i)?.1);
            }
        }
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
    let state =
        BRepClassFaceClassifier::with_face_point3d(face, &contact, CROSSING_TOLERANCE, false, 0.1)?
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

/// The pieces of the guide between its ends and the crossings `cuts`, each with
/// whether the contacts lie on both faces there.
fn classified_pieces(
    guide: &dyn GeomCurve,
    mut cuts: Vec<f64>,
    faces: [&Face; 2],
    bases: &[Handle<dyn GeomSurface>; 2],
) -> Result<Vec<(f64, f64, bool)>, Failure> {
    // An unbounded guide (a line) has the kernel's infinite parameters at its ends.
    let finite = |t: f64| {
        if precision::is_negative_infinite(t) {
            f64::NEG_INFINITY
        } else if precision::is_positive_infinite(t) {
            f64::INFINITY
        } else {
            t
        }
    };
    cuts.sort_by(f64::total_cmp);
    let mut bounds = vec![finite(guide.first_parameter())];
    bounds.extend(cuts);
    bounds.push(finite(guide.last_parameter()));
    let mut pieces = Vec::new();
    for w in bounds.windows(2) {
        if w[1] - w[0] <= CROSSING_TOLERANCE {
            continue;
        }
        let t = piece_point(w[0], w[1]);
        let on = contact_on(faces[0], &bases[0], guide, t)?
            && contact_on(faces[1], &bases[1], guide, t)?;
        pieces.push((w[0], w[1], on));
    }
    Ok(pieces)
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
    let wraps = pieces.first().is_some_and(|p| p.2) && pieces.last().is_some_and(|p| p.2);
    if let (Some(period), true, true) = (period, wraps, runs.len() > 1) {
        let first = runs.remove(0);
        if let Some(last) = runs.last_mut() {
            last.1 = first.1 + period;
        }
    }
    runs
}

/// The guide range where the contacts of the ball lie on both faces; a decline when
/// they lie on both nowhere, on several separate ranges, or on an unbounded one.
pub(super) fn covered_range(
    curve: &Handle<dyn GeomCurve>,
    faces: [&Face; 2],
    bases: &[Handle<dyn GeomSurface>; 2],
    radius: f64,
) -> Result<(f64, f64), Failure> {
    let c = curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null guide"))?;
    let mut cuts = crossings(faces[0], curve, radius)?;
    cuts.extend(crossings(faces[1], curve, radius)?);
    let pieces = classified_pieces(c, cuts, faces, bases)?;
    let period = if c.is_periodic() {
        Some(c.period()?)
    } else {
        None
    };
    let runs = covered_runs(&pieces, period);
    match runs.as_slice() {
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
