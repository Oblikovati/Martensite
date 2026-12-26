//! The guide of a face-face blend: the one curve where the two faces, offset by the
//! radius toward the ball, meet, over the range where the contacts lie on both faces.
use super::range::covered_range;
use super::trace::intersect_surfaces;
use super::{BallSide, FACE_BLEND_DECLINE, FacePair, face_blend_decline};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomCurve, GeomOffsetSurface, GeomSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeomalgo::geom_api::ProjectPointOnSurf;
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
    fn for_face(face: &Face, ball_side: BallSide) -> Self {
        let reversed = face.orientation() == Orientation::Reversed;
        let inside = ball_side == BallSide::Inside;
        if reversed ^ inside {
            Self::Inward
        } else {
            Self::Outward
        }
    }

    /// The unit sign factor (`+1.0` for `Outward`, `-1.0` for `Inward`).
    fn sign(self) -> f64 {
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
fn surface_normal_at(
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

impl FaceBlendGuide {
    /// The guide of the blend of radius `radius` between `face1` and `face2`.
    pub(crate) fn compute(
        face1: &Face,
        face2: &Face,
        radius: f64,
        side: BallSide,
    ) -> Result<Self, Failure> {
        let pair = FacePair::new([face1, face2])?;
        let sides = [
            NormalSide::for_face(face1, side),
            NormalSide::for_face(face2, side),
        ];
        let offsets = [
            offset_of(&pair.bases[0], sides[0].sign() * radius)?,
            offset_of(&pair.bases[1], sides[1].sign() * radius)?,
        ];
        let (curve, range) = single_guide(&offsets, &pair, radius)?;
        let surfaces = [
            Handle::new(BRepAdaptorSurface::with_face(face1, true)?),
            Handle::new(BRepAdaptorSurface::with_face(face2, true)?),
        ];
        let choix = oriented_choice(&pair.bases, &curve, 0.5 * (range.0 + range.1), sides)?;
        Ok(Self {
            bases: pair.bases,
            surfaces,
            curve,
            range,
            choix,
        })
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
