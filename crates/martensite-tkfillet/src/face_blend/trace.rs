//! The traces of a face-face blend on its two faces (#698): in the plane of a blend
//! section, the curves where that plane cuts each face surface, the corner where the
//! two traces meet, and the corner curve where the two face surfaces meet. These bound
//! the corner region between the blend and the faces for any pair of face surfaces.
use super::face_blend_decline;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomCurve, GeomPlane, GeomSurface};
use martensite_tkgeomalgo::geom_api::{IntCS, ProjectPointOnCurve};
use martensite_tkgeomalgo::geom_int::{GeomIntIntSS, GeomIntIntSSApprox};
use martensite_tkmath::gp::{Direction3, Point3, Vector3};

/// The tolerance of the surface intersections; tol:modelling, the confusion of the kernel.
const INTERSECTION_TOLERANCE: f64 = 1e-7;

/// A curve with the parameter of one of its points.
#[derive(Clone)]
pub(super) struct CurveAt {
    /// The curve.
    pub(super) curve: Handle<dyn GeomCurve>,
    /// The parameter of the point on the curve.
    pub(super) at: f64,
}

/// The section of the corner region in the plane of one blend section: the plane, the
/// trace of each face from its contact point, and the corner where the traces meet.
#[derive(Clone)]
pub(super) struct CornerSection {
    /// The plane of the blend section.
    pub(super) plane: Handle<dyn GeomSurface>,
    /// The contact points of the blend on the first and the second face.
    pub(super) contacts: [Point3; 2],
    /// The trace of each face, with the parameter of its contact point.
    pub(super) traces: [CurveAt; 2],
    /// The parameter of the corner on each trace.
    pub(super) corner_at: [f64; 2],
    /// The corner point.
    pub(super) corner: Point3,
}

/// The unit normal of the plane of three points of a section; a decline when they are
/// on one line, since a straight section has no plane.
fn plane_normal(a: Point3, m: Point3, b: Point3) -> Result<Direction3, Failure> {
    let n = Vector3::between(m, a).crossed(Vector3::between(m, b));
    Direction3::from_vector(n).map_err(|_| {
        face_blend_decline(&format!(
            "the blend section through {a:?}, {m:?}, {b:?} is straight, expected a curved section in one plane"
        ))
    })
}

/// The curves where the surfaces `s1` and `s2` meet; none when they do not.
fn meeting_curves(
    s1: &Handle<dyn GeomSurface>,
    s2: &Handle<dyn GeomSurface>,
) -> Result<Vec<Handle<dyn GeomCurve>>, Failure> {
    let inter = GeomIntIntSS::with_surfaces(
        s1,
        s2,
        INTERSECTION_TOLERANCE,
        GeomIntIntSSApprox::default(),
    )?;
    if !inter.is_done() {
        return Ok(Vec::new());
    }
    (1..=inter.nb_lines()).map(|i| inter.line(i)).collect()
}

/// The parameter of `p` on `curve` when `p` lies on it within `tol`.
fn parameter_on(
    curve: &Handle<dyn GeomCurve>,
    p: Point3,
    tol: f64,
) -> Result<Option<f64>, Failure> {
    let proj = ProjectPointOnCurve::with_curve(p, curve)?;
    if proj.nb_points() == 0 || proj.lower_distance()? > tol {
        return Ok(None);
    }
    Ok(Some(proj.lower_distance_parameter()?))
}

/// The one curve of `curves` through every point of `points`, with the parameter of
/// each point; a decline naming `what` when no curve, or more than one, passes there.
fn curve_through(
    curves: &[Handle<dyn GeomCurve>],
    points: &[Point3],
    tol: f64,
    what: &str,
) -> Result<(Handle<dyn GeomCurve>, Vec<f64>), Failure> {
    let mut found = Vec::new();
    for c in curves {
        let params: Option<Vec<f64>> = points
            .iter()
            .map(|&p| parameter_on(c, p, tol))
            .collect::<Result<_, _>>()?;
        if let Some(params) = params {
            found.push((c.clone(), params));
        }
    }
    if found.len() == 1 {
        return Ok(found.remove(0));
    }
    // An intersection can return one curve several times (both orientations, or split
    // at a point such as a cone apex): those are one curve near the points.
    if found.len() > 1 && one_curve_near(&found, points, tol)? {
        let best = widest(&found);
        return Ok(found.swap_remove(best));
    }
    Err(face_blend_decline(&format!(
        "{} curves of the {what} pass through {points:?} of {} curves, expected one",
        found.len(),
        curves.len()
    )))
}

/// The arc length from a point at which two curves through it are compared; tol:none,
/// it is a multiple of the contact tolerance, so that a crossing curve leaves the other
/// by far more than the tolerance there while a tangent curvature defect stays below it.
const COINCIDENCE_REACH: f64 = 100.;

/// The point of `curve` at the arc length `s` (to first order) from its parameter `t`.
fn point_along(curve: &dyn GeomCurve, t: f64, s: f64) -> Result<Point3, Failure> {
    let (_, d) = curve.d1(t)?;
    let speed = d.magnitude();
    if speed == 0. {
        return curve.value(t);
    }
    curve.value(t + s / speed)
}

/// Whether every curve of `found` runs along the first one on both sides of each
/// point of `points`.
fn one_curve_near(
    found: &[(Handle<dyn GeomCurve>, Vec<f64>)],
    points: &[Point3],
    tol: f64,
) -> Result<bool, Failure> {
    let reach = COINCIDENCE_REACH * tol;
    for (c, params) in &found[1..] {
        let g = c
            .get()
            .ok_or_else(|| Failure::new("FaceBlend: null curve"))?;
        for (i, &t) in params.iter().enumerate() {
            for s in [-reach, reach] {
                let q = point_along(g, t, s)?;
                if parameter_on(&found[0].0, q, tol)?.is_none() || q.distance(&points[i]) <= tol {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// The index of the curve of `found` with the widest parameter range, the first of
/// equal ones.
fn widest(found: &[(Handle<dyn GeomCurve>, Vec<f64>)]) -> usize {
    let width = |c: &Handle<dyn GeomCurve>| {
        c.get()
            .map_or(0., |g| g.last_parameter() - g.first_parameter())
    };
    let mut best = 0;
    for (i, f) in found.iter().enumerate().skip(1) {
        if width(&f.0) > width(&found[best].0) {
            best = i;
        }
    }
    best
}

/// The trace of `surface` in `plane` through the contact point `p`.
fn trace_through(
    plane: &Handle<dyn GeomSurface>,
    surface: &Handle<dyn GeomSurface>,
    p: Point3,
    tol: f64,
) -> Result<CurveAt, Failure> {
    let curves = meeting_curves(plane, surface)?;
    let (curve, at) = curve_through(&curves, &[p], tol, "face trace in the section plane")?;
    Ok(CurveAt { curve, at: at[0] })
}

/// The parameter distance from `from` to `to` along `curve` in the direction `sign`,
/// taken in `]0, period]` on a periodic curve.
fn forward_distance(curve: &dyn GeomCurve, from: f64, to: f64, sign: f64) -> Result<f64, Failure> {
    let d = (to - from) * sign;
    if !curve.is_periodic() {
        return Ok(d);
    }
    let period = curve.period()?;
    Ok(d - period * ((d / period).ceil() - 1.))
}

/// The sign of the run along `trace` from its point that goes the way of `toward`.
fn run_sign(trace: &CurveAt, toward: Vector3) -> Result<f64, Failure> {
    let c = trace
        .curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null trace"))?;
    Ok(if c.d1(trace.at)?.1.dot(toward) < 0. {
        -1.
    } else {
        1.
    })
}

/// The parameter reached from the point of `trace` by the run of sign `sign` to the
/// parameter `to` (on a periodic trace, the first turn of that run).
fn run_end(trace: &CurveAt, to: f64, sign: f64) -> Result<f64, Failure> {
    let c = trace
        .curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null trace"))?;
    Ok(trace.at + sign * forward_distance(c, trace.at, to, sign)?)
}

/// The first point where the trace `t[0]` of the first face meets the surface
/// `second` of the second face, from its contact in the direction `toward[0]`: the run
/// ends on both traces (the second from its contact in the direction `toward[1]`); a
/// decline when the trace does not meet that surface that way, so the faces close no
/// corner beside the blend. The trace meets a surface rather than the other trace, since
/// a curve-surface intersection does not depend on how the two traces are parametrized.
fn first_meeting(
    t: &[CurveAt; 2],
    toward: [Vector3; 2],
    second: &Handle<dyn GeomSurface>,
    tol: f64,
) -> Result<([f64; 2], Point3), Failure> {
    let sign = run_sign(&t[0], toward[0])?;
    let inter = IntCS::with_curve(&t[0].curve, second)?;
    let mut best: Option<(f64, f64, Point3)> = None;
    for i in 1..=inter.nb_points()? {
        let w = inter.parameters(i)?.2;
        let d = (run_end(&t[0], w, sign)? - t[0].at) * sign;
        if d > 0. && best.is_none_or(|(e, _, _)| d < e) {
            best = Some((d, run_end(&t[0], w, sign)?, inter.point(i)?));
        }
    }
    let Some((_, end, corner)) = best else {
        return Err(face_blend_decline(&format!(
            "the face trace from {:?} does not meet the other face toward {:?}, expected faces that close a corner beside the blend",
            t[0].curve.get().map(|c| c.value(t[0].at)),
            toward[0]
        )));
    };
    let on_second = parameter_on(&t[1].curve, corner, tol)?.ok_or_else(|| {
        face_blend_decline(&format!("the corner {corner:?} is not on the trace of the second face, expected the traces to meet there"))
    })?;
    Ok((
        [end, run_end(&t[1], on_second, run_sign(&t[1], toward[1])?)?],
        corner,
    ))
}

impl CornerSection {
    /// The corner section of the blend section `section` (`u` from `u0` on the first
    /// face to `u1` on the second) on the surfaces `bases`.
    pub(super) fn compute(
        section: &Handle<dyn GeomCurve>,
        (u0, u1): (f64, f64),
        bases: &[Handle<dyn GeomSurface>; 2],
        tol: f64,
    ) -> Result<Self, Failure> {
        let c = section
            .get()
            .ok_or_else(|| Failure::new("FaceBlend: null section"))?;
        let ((a, da), (b, db), m) = (c.d1(u0)?, c.d1(u1)?, c.value(0.5 * (u0 + u1))?);
        let plane: Handle<dyn GeomSurface> =
            Handle::new(GeomPlane::from_point(a, plane_normal(a, m, b)?)?).into_upcast();
        let traces = [
            trace_through(&plane, &bases[0], a, tol)?,
            trace_through(&plane, &bases[1], b, tol)?,
        ];
        // The section leaves the first contact toward the corner and reaches the second
        // from it, so the corner lies along da from the first and along -db from the second.
        let (corner_at, corner) = first_meeting(&traces, [da, -db], &bases[1], tol)?;
        Ok(Self {
            plane,
            contacts: [a, b],
            traces,
            corner_at,
            corner,
        })
    }
}

/// The corner curve where the face surfaces meet, through the corners `ends` and
/// `middle` of a span of the guide: its run from `ends[0]` to `ends[1]` through
/// `middle`; a decline when no single curve of the meeting passes through them.
pub(super) fn corner_curve(
    bases: &[Handle<dyn GeomSurface>; 2],
    ends: [Point3; 2],
    middle: Point3,
    tol: f64,
) -> Result<CurveRun, Failure> {
    let curves = meeting_curves(&bases[0], &bases[1])?;
    let (curve, t) = curve_through(&curves, &[ends[0], middle, ends[1]], tol, "face surfaces")?;
    let c = curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null corner curve"))?;
    if !c.is_periodic() {
        return Ok(CurveRun {
            curve: curve.clone(),
            range: (t[0], t[2]),
        });
    }
    // On a closed corner curve, run the way that meets the middle before the end.
    let ahead = forward_distance(c, t[0], t[1], 1.)? < forward_distance(c, t[0], t[2], 1.)?;
    let sign = if ahead { 1. } else { -1. };
    let to = t[0] + sign * forward_distance(c, t[0], t[2], sign)?;
    Ok(CurveRun {
        curve: curve.clone(),
        range: (t[0], to),
    })
}

/// A run of a curve from its first parameter to its second (the first is above the
/// second when the run goes against the curve).
#[derive(Clone)]
pub(super) struct CurveRun {
    /// The curve.
    pub(super) curve: Handle<dyn GeomCurve>,
    /// The parameters of the start and of the end of the run.
    pub(super) range: (f64, f64),
}

#[cfg(test)]
mod tests {
    use super::*;
    use martensite_tkg3d::geom::{GeomCircle, GeomLine};
    use martensite_tkmath::gp::Axis2;

    #[test]
    fn forward_distance_wraps_into_one_turn_on_a_periodic_curve() {
        let circle =
            GeomCircle::new(Axis2::new(Point3::default(), Direction3::Z).unwrap(), 1.).unwrap();
        let tau = 2. * std::f64::consts::PI;
        // From 1 back to 0.5 going up the parameters runs almost a whole turn.
        let up = forward_distance(&circle, 1., 0.5, 1.).unwrap();
        assert!((up - (tau - 0.5)).abs() < 1e-12, "{up}");
        let down = forward_distance(&circle, 1., 0.5, -1.).unwrap();
        assert!((down - 0.5).abs() < 1e-12, "{down}");
        let line = GeomLine::from_point(Point3::default(), Direction3::X);
        assert_eq!(forward_distance(&line, 1., 0.5, 1.).unwrap(), -0.5);
    }
}
