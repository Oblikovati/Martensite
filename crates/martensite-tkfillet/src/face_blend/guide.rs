//! The guide of a face-face blend: the one curve where the two faces, offset by the
//! radius toward the ball, meet, bounded by the projections of the face vertices.
use super::face_blend_decline;
use crate::blend_func::choice::signed_radii;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomCurve, GeomOffsetSurface, GeomSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkgeomalgo::geom_api::{ExtremaCurveCurve, ProjectPointOnCurve, ProjectPointOnSurf};
use martensite_tkgeomalgo::geom_int::{GeomIntIntSS, GeomIntIntSSApprox};
use martensite_tkgeombase::extrema::ExtAlgo;

/// The tolerance of the offset intersection; tol:modelling, the confusion of the kernel.
const INTERSECTION_TOLERANCE: f64 = 1e-7;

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

/// `+1` when the outer normal of `face` is the normal of its surface, else `-1`.
fn normal_sign(face: &Face) -> f64 {
    if face.orientation() == Orientation::Reversed {
        -1.
    } else {
        1.
    }
}

/// The choice that puts the center on the side `sign_i` of each surface normal (the odd
/// choices; the parity only orients the section plane). The fillet function puts its
/// center at `-ray_i` along the normal, so the signed radii are the opposite signs.
pub(crate) fn choice_of(signs: [f64; 2]) -> i32 {
    [1, 3, 5, 7]
        .into_iter()
        .find(|&c| {
            let (r1, r2) = signed_radii(1., c);
            r1 == -signs[0] && r2 == -signs[1]
        })
        .unwrap_or(1)
}

/// The choice of the fillet function: its pair from the center sides, and its parity
/// from the orientation of the guide. With `m_i` the unit normals from each contact
/// toward the center, the native odd choices have `(m1 x m2) . guide' < 0`.
fn oriented_choice(
    bases: &[Handle<dyn GeomSurface>; 2],
    curve: &Handle<dyn GeomCurve>,
    t: f64,
    signs: [f64; 2],
) -> Result<i32, Failure> {
    let (center, dg) = curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null guide"))?
        .d1(t)?;
    let mut m = [martensite_tkmath::gp::Vector3::default(); 2];
    for (i, base) in bases.iter().enumerate() {
        let (u, v) = ProjectPointOnSurf::with_surface(center, base, ExtAlgo::Grad)?
            .lower_distance_parameters()?;
        let d = base
            .get()
            .ok_or_else(|| Failure::new("FaceBlend: null surface"))?
            .d1(u, v)?;
        m[i] = d.d1u.crossed(d.d1v) * signs[i];
    }
    let odd = choice_of(signs);
    let dot = m[0].crossed(m[1]).dot(dg);
    Ok(if dot < 0. { odd } else { odd + 1 })
}

/// The surface of `face` offset by `offset` along its surface normal.
fn offset_of(face: &Face, offset: f64) -> Result<Handle<dyn GeomSurface>, Failure> {
    let s = BRepTool::surface(face)?;
    Ok(Handle::new(GeomOffsetSurface::new(&s, offset, false)?).into_upcast())
}

/// The only curve of the intersection of the offsets; a decline when there is none
/// (the radius does not reach both faces) or several (the guide is ambiguous).
fn single_guide(
    o1: &Handle<dyn GeomSurface>,
    o2: &Handle<dyn GeomSurface>,
    radius: f64,
) -> Result<Handle<dyn GeomCurve>, Failure> {
    let inter = GeomIntIntSS::with_surfaces(
        o1,
        o2,
        INTERSECTION_TOLERANCE,
        GeomIntIntSSApprox::default(),
    )?;
    let nb = if inter.is_done() { inter.nb_lines() } else { 0 };
    match nb {
        1 => inter.line(1),
        0 => Err(face_blend_decline(&format!(
            "the faces offset by radius = {radius} do not meet, expected a ball of the radius that touches both faces"
        ))),
        _ => Err(face_blend_decline(&format!(
            "the faces offset by radius = {radius} meet in {nb} curves, expected one guide"
        ))),
    }
}

/// Whether the contact curve of the ball along `guide` crosses the boundary of `face`:
/// an edge of the face, other than a seam, comes within `radius` of the guide. The face
/// surface is at the distance `radius` from the guide only at the contacts, so an edge
/// that comes that near meets the contact curve.
fn contact_leaves(
    face: &Face,
    guide: &Handle<dyn GeomCurve>,
    radius: f64,
) -> Result<bool, Failure> {
    let mut ex = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        let edge = topods::edge(ex.current())?;
        ex.next()?;
        let (c, first, last) = BRepTool::curve(&edge)?;
        if c.is_null() || BRepTool::is_closed_on_face(&edge, face)? {
            continue;
        }
        let g = guide
            .get()
            .ok_or_else(|| Failure::new("FaceBlend: null guide"))?;
        let range = (g.first_parameter(), g.last_parameter());
        let mut ext = ExtremaCurveCurve::with_ranges(&c, guide, (first, last), range)?;
        if ext.total_lower_distance()? <= radius + INTERSECTION_TOLERANCE {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The range of the guide parameters of the vertices of both faces, or the whole of a
/// closed guide that the contacts follow inside both faces.
fn vertex_range(
    curve: &Handle<dyn GeomCurve>,
    faces: [&Face; 2],
    radius: f64,
) -> Result<(f64, f64), Failure> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for face in faces {
        let mut ex = Explorer::new(face, ShapeEnum::Vertex, ShapeEnum::Shape)?;
        while ex.more() {
            let p = BRepTool::pnt(&topods::vertex(ex.current())?)?;
            let proj = ProjectPointOnCurve::with_curve(p, curve)?;
            if proj.nb_points() > 0 {
                let t = proj.lower_distance_parameter()?;
                (lo, hi) = (lo.min(t), hi.max(t));
            }
            ex.next()?;
        }
    }
    // On a closed guide whose contacts leave neither face, the faces cover it whole,
    // whatever the projections of their vertices are.
    let c = curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null guide"))?;
    if c.is_closed()?
        && !contact_leaves(faces[0], curve, radius)?
        && !contact_leaves(faces[1], curve, radius)?
    {
        return Ok((c.first_parameter(), c.last_parameter()));
    }
    if lo < hi {
        return Ok((lo, hi));
    }
    Err(face_blend_decline(&format!(
        "the faces cover the guide range [{lo}, {hi}], expected a range of positive length"
    )))
}

impl FaceBlendGuide {
    /// The guide of the blend of radius `radius` between `face1` and `face2`.
    pub(crate) fn compute(
        face1: &Face,
        face2: &Face,
        radius: f64,
        side: super::BallSide,
    ) -> Result<Self, Failure> {
        // Inside the material the ball is on the side of the inner normals.
        let k = if side == super::BallSide::Inside {
            -1.
        } else {
            1.
        };
        let signs = [k * normal_sign(face1), k * normal_sign(face2)];
        let o1 = offset_of(face1, signs[0] * radius)?;
        let o2 = offset_of(face2, signs[1] * radius)?;
        let curve = single_guide(&o1, &o2, radius)?;
        let range = vertex_range(&curve, [face1, face2], radius)?;
        let surfaces = [
            Handle::new(BRepAdaptorSurface::with_face(face1, true)?),
            Handle::new(BRepAdaptorSurface::with_face(face2, true)?),
        ];
        let bases = [BRepTool::surface(face1)?, BRepTool::surface(face2)?];
        let choix = oriented_choice(&bases, &curve, 0.5 * (range.0 + range.1), signs)?;
        Ok(Self {
            bases,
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

    #[test]
    fn choice_puts_the_center_along_both_signed_normals() {
        for (signs, choix) in [
            ([1., 1.], 1),
            ([-1., 1.], 3),
            ([-1., -1.], 5),
            ([1., -1.], 7),
        ] {
            assert_eq!(choice_of(signs), choix);
        }
    }
}
