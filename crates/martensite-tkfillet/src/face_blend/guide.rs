//! The guide of a face-face blend: the one curve where the two faces, offset by the
//! radius toward the ball, meet, over the range where the contacts lie on both faces.
use super::range::covered_range;
use super::trace::intersect_surfaces;
use super::{BallSide, FACE_BLEND_DECLINE, FacePair, face_blend_decline};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomCurve, GeomOffsetSurface, GeomSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeomalgo::geom_api::{ProjectPointOnCurve, ProjectPointOnSurf};
use martensite_tkgeombase::extrema::ExtAlgo;
use martensite_tkmath::gp::{Point3, Vector3};

/// Which side of a surface's parametric normal the rolling-ball center lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NormalSide {
    /// On the positive side of the surface normal (`+1`).
    Outward,
    /// On the negative side of the surface normal (`-1`).
    Inward,
}

impl NormalSide {
    /// The side of the surface normal on which the ball rolls for `face` and `ball_side`.
    pub(crate) fn for_face(face: &Face, ball_side: BallSide) -> Self {
        let reversed = face.orientation() == Orientation::Reversed;
        let inside = ball_side == BallSide::Inside;
        if reversed ^ inside {
            Self::Inward
        } else {
            Self::Outward
        }
    }

    /// The unit sign factor (`+1.0` for `Outward`, `-1.0` for `Inward`).
    pub(crate) fn sign(self) -> f64 {
        match self {
            Self::Outward => 1.,
            Self::Inward => -1.,
        }
    }
}

/// The guide of a face-face blend with the faces, their adaptors and the choice of the
/// solution of the fillet function that puts the ball on the side of both face normals.
#[derive(Clone)]
pub(crate) struct FaceBlendGuide {
    /// The surfaces of the faces.
    pub(crate) bases: [Handle<dyn GeomSurface>; 2],
    /// The faces as restricted adaptors.
    pub(crate) surfaces: [Handle<BRepAdaptorSurface>; 2],
    /// The guide curve.
    pub(crate) curve: Handle<dyn GeomCurve>,
    /// The guide range covered by the faces.
    pub(crate) range: (f64, f64),
    /// The choice of the fillet solution (`BlendFuncConstRad::Set(Radius, Choix)`).
    pub(crate) choix: i32,
    /// Whether walking classifies sections against the faces' wire domains.
    pub(crate) classify_domains: bool,
}

/// The odd choice that puts the center on `sides[i]` of each surface normal (the parity
/// only orients the section plane). The fillet function puts its center at `-ray_i` along
/// the normal, so the signed radii carry the opposite signs.
pub(crate) fn choice_of(sides: [NormalSide; 2]) -> i32 {
    match sides {
        [NormalSide::Outward, NormalSide::Outward] => 1,
        [NormalSide::Inward, NormalSide::Outward] => 3,
        [NormalSide::Inward, NormalSide::Inward] => 5,
        [NormalSide::Outward, NormalSide::Inward] => 7,
    }
}

/// The signed surface normal of `base` at the foot of `center`, pointing toward `side`.
pub(crate) fn surface_normal_at(
    base: &Handle<dyn GeomSurface>,
    index: usize,
    center: Point3,
    side: NormalSide,
) -> Result<Vector3, Failure> {
    let (u, v) = ProjectPointOnSurf::with_surface(center, base, ExtAlgo::Grad)?
        .lower_distance_parameters()?;
    let d = base
        .get()
        .ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                &format!(
                    "FaceBlend: surface[{index}] handle is null at ({u}, {v}), expected a GeomSurface"
                ),
            )
        })?
        .d1(u, v)?;
    Ok(d.d1u.crossed(d.d1v) * side.sign())
}

/// The choice of the fillet function: its pair from the center sides, and its parity
/// from the orientation of the guide. With `m_i` the normals from each contact toward
/// the center, the native odd choices have `(m1 x m2) . guide' < 0`.
fn oriented_choice(
    bases: &[Handle<dyn GeomSurface>; 2],
    curve: &Handle<dyn GeomCurve>,
    t: f64,
    sides: [NormalSide; 2],
) -> Result<i32, Failure> {
    let (center, dg) = curve
        .get()
        .ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                &format!(
                    "FaceBlend: guide handle is null at parameter t = {t}, expected a GeomCurve"
                ),
            )
        })?
        .d1(t)?;
    let m0 = surface_normal_at(&bases[0], 0, center, sides[0])?;
    let m1 = surface_normal_at(&bases[1], 1, center, sides[1])?;
    let odd = choice_of(sides);
    Ok(if m0.crossed(m1).dot(dg) < 0. {
        odd
    } else {
        odd + 1
    })
}

/// `base` offset by `offset` along its surface normal: the exact elementary equivalent
/// of a plane or quadric so that the guide is an exact intersection, else the offset surface.
fn offset_of(
    base: &Handle<dyn GeomSurface>,
    offset: f64,
) -> Result<Handle<dyn GeomSurface>, Failure> {
    let off = GeomOffsetSurface::new(base, offset, false)?;
    let exact = off.surface()?;
    if exact.is_some() {
        return Ok(exact);
    }
    Ok(Handle::new(off).into_upcast())
}

type CoveredGuide = (Handle<dyn GeomCurve>, (f64, f64));

/// Filters multiple offset intersection curves to those covered on both trimmed faces.
fn filter_covered_guides(
    candidates: Vec<Handle<dyn GeomCurve>>,
    pair: &FacePair<'_>,
    radius: f64,
) -> Result<CoveredGuide, Failure> {
    let total = candidates.len();
    let mut covered = Vec::new();
    for curve in candidates {
        match covered_range(&curve, pair, radius) {
            Ok(range) => covered.push((curve, range)),
            Err(err) if err.exception_type() == FACE_BLEND_DECLINE => {}
            Err(err) => return Err(err),
        }
    }
    if covered.len() == 1 {
        return Ok(covered.remove(0));
    }
    Err(face_blend_decline(&format!(
        "{} of {total} offset intersection curves for radius = {radius} are covered by both trimmed faces, expected one unambiguous guide",
        covered.len()
    )))
}

/// Selects the unique covered guide from the intersection of the two offset surfaces.
fn single_guide(
    offsets: &[Handle<dyn GeomSurface>; 2],
    pair: &FacePair<'_>,
    radius: f64,
) -> Result<CoveredGuide, Failure> {
    let mut candidates = intersect_surfaces(&offsets[0], &offsets[1])?;
    match candidates.len() {
        0 => Err(face_blend_decline(&format!(
            "the faces offset by radius = {radius} do not meet, expected a ball of the radius that touches both faces"
        ))),
        1 => {
            let curve = candidates.remove(0);
            let range = covered_range(&curve, pair, radius)?;
            Ok((curve, range))
        }
        _ => filter_covered_guides(candidates, pair, radius),
    }
}

/// Projects `point` onto `curve`, checking finite curve bounds when interior extrema miss.
pub(crate) fn project_onto_curve(
    curve: &Handle<dyn GeomCurve>,
    point: Point3,
) -> Result<Option<(f64, f64)>, Failure> {
    let proj = ProjectPointOnCurve::with_curve(point, curve)?;
    let mut best = if proj.nb_points() > 0 {
        Some((proj.lower_distance_parameter()?, proj.lower_distance()?))
    } else {
        None
    };
    let Some(c) = curve.get() else {
        return Ok(best);
    };
    for bound in [c.first_parameter(), c.last_parameter()] {
        if precision::is_infinite(bound) {
            continue;
        }
        let dist = c.value(bound)?.distance(&point);
        if best.is_none_or(|(_, d)| dist < d) {
            best = Some((bound, dist));
        }
    }
    Ok(best)
}

/// Parameter span on a candidate guide paired with its summed endpoint distance.
type ScoredSpan = ((f64, f64), f64);

/// Offset directions and offset surfaces for a face pair.
type OffsetPair = ([NormalSide; 2], [Handle<dyn GeomSurface>; 2]);

/// Projects `span_endpoints` onto `curve`, returning the ordered parameter range and the
/// summed projection distance when the span is non-degenerate.
fn span_range_on_curve(
    curve: &Handle<dyn GeomCurve>,
    span_endpoints: [Point3; 2],
) -> Result<Option<ScoredSpan>, Failure> {
    let c = curve.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            "FaceBlend: candidate guide handle is null, expected a GeomCurve",
        )
    })?;
    let Some((t0, d0)) = project_onto_curve(curve, span_endpoints[0])? else {
        return Ok(None);
    };
    if c.is_periodic() && span_endpoints[0].distance(&span_endpoints[1]) <= precision::confusion() {
        return Ok(Some(((c.first_parameter(), c.last_parameter()), 2. * d0)));
    }
    let Some((t1, d1)) = project_onto_curve(curve, span_endpoints[1])? else {
        return Ok(None);
    };
    let (lo, hi) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
    if hi - lo <= precision::p_confusion() {
        return Ok(None);
    }
    Ok(Some(((lo, hi), d0 + d1)))
}

/// Selects the offset intersection curve closest to `span_endpoints` without trimming
/// against interior face wires.
fn span_guide(
    offsets: &[Handle<dyn GeomSurface>; 2],
    radius: f64,
    span_endpoints: [Point3; 2],
) -> Result<CoveredGuide, Failure> {
    let candidates = intersect_surfaces(&offsets[0], &offsets[1])?;
    if candidates.is_empty() {
        return Err(face_blend_decline(&format!(
            "the faces offset by radius = {radius} do not meet, expected a ball of the radius that touches both faces"
        )));
    }
    let mut best: Option<(CoveredGuide, f64)> = None;
    for curve in candidates {
        let Some((range, score)) = span_range_on_curve(&curve, span_endpoints)? else {
            continue;
        };
        if best.as_ref().is_none_or(|(_, prev)| score < *prev) {
            best = Some(((curve, range), score));
        }
    }
    best.map(|(guide, _)| guide).ok_or_else(|| {
        face_blend_decline(&format!(
            "no offset intersection curve for radius = {radius} projects to a non-degenerate span for {span_endpoints:?}"
        ))
    })
}

impl FaceBlendGuide {
    /// Computes the two face offsets for `radius` on `side`.
    fn offset_surfaces(
        pair: &FacePair<'_>,
        radius: f64,
        side: BallSide,
    ) -> Result<OffsetPair, Failure> {
        let sides = [
            NormalSide::for_face(pair.faces[0], side),
            NormalSide::for_face(pair.faces[1], side),
        ];
        let offsets = [
            offset_of(&pair.bases[0], sides[0].sign() * radius)?,
            offset_of(&pair.bases[1], sides[1].sign() * radius)?,
        ];
        Ok((sides, offsets))
    }

    /// Assembles the guide from its resolved curve, range, and walking classification mode.
    fn finish(
        pair: FacePair<'_>,
        sides: [NormalSide; 2],
        (curve, range): CoveredGuide,
        classify_domains: bool,
    ) -> Result<Self, Failure> {
        let surfaces = [
            Handle::new(BRepAdaptorSurface::with_face(pair.faces[0], true)?),
            Handle::new(BRepAdaptorSurface::with_face(pair.faces[1], true)?),
        ];
        let choix = oriented_choice(&pair.bases, &curve, 0.5 * (range.0 + range.1), sides)?;
        Ok(Self {
            bases: pair.bases,
            surfaces,
            curve,
            range,
            choix,
            classify_domains,
        })
    }

    /// The guide of the blend of radius `radius` between `face1` and `face2`.
    pub(crate) fn compute(
        face1: &Face,
        face2: &Face,
        radius: f64,
        side: BallSide,
    ) -> Result<Self, Failure> {
        let pair = FacePair::new([face1, face2])?;
        let (sides, offsets) = Self::offset_surfaces(&pair, radius, side)?;
        let covered = single_guide(&offsets, &pair, radius)?;
        Self::finish(pair, sides, covered, true)
    }

    /// The guide of the blend of radius `radius` between `face1` and `face2` over the
    /// explicit 3d span `span_endpoints`, bridging interior hole wires (#699).
    pub(crate) fn compute_over_span(
        face1: &Face,
        face2: &Face,
        radius: f64,
        side: BallSide,
        span_endpoints: [Point3; 2],
    ) -> Result<Self, Failure> {
        let pair = FacePair::new([face1, face2])?;
        let (sides, offsets) = Self::offset_surfaces(&pair, radius, side)?;
        let covered = span_guide(&offsets, radius, span_endpoints)?;
        Self::finish(pair, sides, covered, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blend_func::choice::signed_radii;

    #[test]
    fn choice_puts_the_center_along_both_signed_normals() {
        for (sides, choix) in [
            ([NormalSide::Outward, NormalSide::Outward], 1),
            ([NormalSide::Inward, NormalSide::Outward], 3),
            ([NormalSide::Inward, NormalSide::Inward], 5),
            ([NormalSide::Outward, NormalSide::Inward], 7),
        ] {
            assert_eq!(choice_of(sides), choix);
            assert_eq!(
                signed_radii(1., choix),
                (-sides[0].sign(), -sides[1].sign())
            );
        }
    }
}
