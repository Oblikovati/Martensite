//! The elementary laws of a fillet radius: the static `mklaw` of ChFiDSFilSpine and
//! the constant pieces.
use crate::chfi_ds::errors::domain_error;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkgeomalgo::law::{LawConstant, LawFunction, LawInterpol, LawLinear, LawS};
use martensite_tkmath::elclib;
use martensite_tkmath::gp::{Point2, Xy};

/// A shared radius law.
pub(super) type LawHandle = Handle<dyn LawFunction>;

/// A `LawConstant` of value `radius` on `[first, last]`.
pub(super) fn constant(radius: f64, first: f64, last: f64) -> LawHandle {
    let law = LawConstant::new();
    law.set(radius, first, last);
    Handle::new(law).into_upcast()
}

/// The span and end radii of one `mklaw` call: `[start, end]`, with a negative radius
/// meaning "take it from the pairs".
#[derive(Clone, Copy)]
pub(super) struct Span {
    pub start: f64,
    pub end: f64,
    pub start_radius: f64,
    pub end_radius: f64,
}

/// The periodic frame of `mklaw`: whether the abscissae are brought into `[deb, fin]`.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub recadre: bool,
    pub deb: f64,
    pub fin: f64,
    pub tol3d: f64,
}

/// `mklaw(res, pr, curdeb, curfin, Rdeb, Rfin, recadre, deb, fin, tol3d)`: the laws of
/// the span from the pairs `pairs` it holds, appended to `out`.
pub(super) fn make_laws(
    out: &mut Vec<LawHandle>,
    pairs: &[Xy],
    span: Span,
    frame: Frame,
) -> Result<(), Failure> {
    let collected = collect_pairs(pairs, span, frame);
    if collected.points.is_empty() {
        out.push(law_without_pairs(span)?);
        return Ok(());
    }
    let mut points = collected.points;
    if !collected.on_start && span.start_radius >= 0. {
        points.push(Xy::new(span.start, span.start_radius));
    }
    if !collected.on_end && span.end_radius >= 0. {
        points.push(Xy::new(span.end, span.end_radius));
    }
    sort_by_abscissa(&mut points);
    remove_duplicates(&mut points, frame.tol3d);
    let open_variable = span.start_radius < 0. && span.end_radius < 0.;
    if open_variable && are_collinear(&points) {
        emit_open_linear_laws(
            out,
            points[0],
            points[points.len() - 1],
            span,
            (collected.rad, collected.raf),
        );
        return Ok(());
    }
    if collected.rad < 0. {
        out.push(constant(points[0].y(), span.start, points[0].x()));
    }
    if points.len() > 1 {
        out.push(variable_law(&points)?);
    }
    if collected.raf < 0. {
        let last = points[points.len() - 1];
        out.push(constant(last.y(), last.x(), span.end));
    }
    Ok(())
}

/// Whether `points` has at least two control points and all interior points lie on the
/// line joining the first and last within `1e-9 * max_scale`.
fn are_collinear(points: &[Xy]) -> bool {
    if points.len() < 2 {
        return false;
    }
    let (p0, p1) = (points[0], points[points.len() - 1]);
    let du = p1.x() - p0.x();
    if du <= 0.0 {
        return false;
    }
    let slope = (p1.y() - p0.y()) / du;
    let max_scale = points
        .iter()
        .map(|p| p.y().abs())
        .fold(1.0_f64, f64::max)
        .max((slope * du).abs());
    let tol = 1.0e-9 * max_scale;
    points[1..points.len() - 1]
        .iter()
        .all(|p| ((p.y() - p0.y()) - slope * (p.x() - p0.x())).abs() <= tol)
}

/// Clamps linear extrapolation at an open spine end so the extrapolated radius stays >= 0.
fn linear_end_bound(pt: Xy, target: f64, slope: f64, extrapolate: bool) -> f64 {
    if !extrapolate {
        return pt.x();
    }
    let val = pt.y() + slope * (target - pt.x());
    if val >= 0.0 || slope == 0.0 {
        return target;
    }
    let root = pt.x() - pt.y() / slope;
    root.clamp(target.min(pt.x()), target.max(pt.x()))
}

/// Emits an open linear radius law across collinear control points, extrapolating linearly
/// across spine extensions while the radius remains non-negative so rolling-ball fillets
/// meeting tilted/curved end faces (e.g. a spherical octant) keep the exact slope (#699).
fn emit_open_linear_laws(
    out: &mut Vec<LawHandle>,
    p0: Xy,
    p1: Xy,
    span: Span,
    (rad, raf): (f64, f64),
) {
    let slope = (p1.y() - p0.y()) / (p1.x() - p0.x());
    let eval = |u: f64| (p0.y() + slope * (u - p0.x())).max(0.0);
    let lin_start = linear_end_bound(p0, span.start, slope, rad < 0.0);
    let lin_end = linear_end_bound(p1, span.end, slope, raf < 0.0);
    if lin_start > span.start {
        out.push(constant(0.0, span.start, lin_start));
    }
    let law = LawLinear::new();
    law.set(lin_start, eval(lin_start), lin_end, eval(lin_end));
    out.push(Handle::new(law).into_upcast());
    if lin_end < span.end {
        out.push(constant(0.0, lin_end, span.end));
    }
}

/// The pairs of the span (moved onto its ends when within `tol3d`), the end radii read
/// from them, and whether a pair fell on each end.
struct Collected {
    points: Vec<Xy>,
    rad: f64,
    raf: f64,
    on_start: bool,
    on_end: bool,
}

fn collect_pairs(pairs: &[Xy], span: Span, frame: Frame) -> Collected {
    let mut out = Collected {
        points: Vec::new(),
        rad: span.start_radius,
        raf: span.end_radius,
        on_start: false,
        on_end: false,
    };
    for pair in pairs {
        let mut wcur = pair.x();
        if frame.recadre {
            wcur = elclib::in_period(wcur, frame.deb, frame.fin);
        }
        if !(span.start - frame.tol3d <= wcur && wcur <= span.end + frame.tol3d) {
            continue;
        }
        let placed = place_pair(&mut out, *pair, wcur, span, frame.tol3d);
        out.points.push(placed);
    }
    out
}

/// One pair of the span, moved onto an end when it is within `tol3d` of it.
fn place_pair(out: &mut Collected, pair: Xy, wcur: f64, span: Span, tol3d: f64) -> Xy {
    if wcur - span.start < tol3d {
        out.on_start = true;
        if span.start_radius < 0. {
            out.rad = pair.y();
        }
        return Xy::new(span.start, out.rad);
    }
    if span.end - wcur < tol3d {
        out.on_end = true;
        if span.end_radius < 0. {
            out.raf = pair.y();
        }
        return Xy::new(span.end, out.raf);
    }
    Xy::new(wcur, pair.y())
}

/// The law of a span that holds no pair: StandardDomainError when both end radii are
/// unknown, a constant law when one is, an S law between them otherwise.
fn law_without_pairs(span: Span) -> Result<LawHandle, Failure> {
    if span.start_radius < 0. && span.end_radius < 0. {
        return Err(domain_error("Impossible to create the law"));
    }
    if span.start_radius < 0. || span.end_radius < 0. {
        let r = if span.end_radius < 0. {
            span.start_radius
        } else {
            span.end_radius
        };
        return Ok(constant(r, span.start, span.end));
    }
    let law = LawS::new();
    law.set(span.start, span.start_radius, span.end, span.end_radius)?;
    Ok(Handle::new(law).into_upcast())
}

/// The native exchange sort: each pair swapped with every later smaller abscissa.
fn sort_by_abscissa(points: &mut [Xy]) {
    let count = points.len();
    for i in 0..count.saturating_sub(1) {
        for j in i + 1..count {
            if points[i].x() > points[j].x() {
                points.swap(i, j);
            }
        }
    }
}

/// Removes the earlier of two consecutive pairs closer than `tol3d`.
fn remove_duplicates(points: &mut Vec<Xy>, tol3d: f64) {
    let mut count = points.len();
    let mut finished = count <= 1;
    let mut i = 0;
    while !finished {
        if (points[i].x() - points[i + 1].x()).abs() < tol3d {
            points.remove(i);
            count -= 1;
        } else {
            i += 1;
        }
        finished = i + 1 >= count;
    }
}

/// Builds the elementary `LawInterpol` with zero end slopes through non-collinear
/// control points (preserving OCCT's bell interpolation for multi-point bumps).
fn variable_law(points: &[Xy]) -> Result<LawHandle, Failure> {
    let mut buffer: Vec<Point2> = points
        .iter()
        .map(|xy| Point2::new(xy.x(), xy.y()))
        .collect();
    let tpr = Array1::from_slice(&mut buffer);
    let law = LawInterpol::new();
    law.set_with_tangents(&tpr, 0., 0., false)?;
    Ok(Handle::new(law).into_upcast())
}

/// A periodic `LawInterpol` through `points` (`Set(pr, true)`).
pub(super) fn periodic_interpolated(points: &[Xy]) -> Result<LawHandle, Failure> {
    let mut buffer: Vec<Point2> = points
        .iter()
        .map(|xy| Point2::new(xy.x(), xy.y()))
        .collect();
    let pr = Array1::from_slice(&mut buffer);
    let law = LawInterpol::new();
    law.set(&pr, true)?;
    Ok(Handle::new(law).into_upcast())
}
