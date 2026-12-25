//! The face-face blend (#698): a rolling-ball blend between two faces that share no
//! edge. Its guide is the intersection of the two faces offset by the radius; the
//! sections, the walking and the approximation are the ones of the edge blend, so every
//! section law applies.
mod boundary;
mod guide;
mod prism;
#[cfg(test)]
mod prism_tests;
mod range;
mod region;
mod solid;
mod trace;
mod walk;

pub use solid::{BRepFilletAPIMakeFaceBlend, BallSide};

use guide::FaceBlendGuide;

use crate::blend_func::SectionLaw;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg3d::geom::{GeomBSplineSurface, GeomCurve, GeomSurface};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeFace;

/// The kind name of every face-blend decline, so a host can refuse the case by name.
pub const FACE_BLEND_DECLINE: &str = "ChFi3d_FaceBlendDecline";

/// A face-blend decline: `FACE_BLEND_DECLINE` with the offending value and the
/// expected shape.
pub(crate) fn face_blend_decline(detail: &str) -> Failure {
    Failure::with_message(FACE_BLEND_DECLINE, detail)
}

/// The settings of a face-face blend, with stable defaults.
///
/// ```
/// use martensite_tkfillet::face_blend::FaceBlendOptions;
/// assert_eq!(FaceBlendOptions::default().tol3d, 1e-4);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceBlendOptions {
    /// The 3d tolerance of the walking and of the approximation.
    pub tol3d: f64,
    /// The 2d tolerance of the contact curves.
    pub tol2d: f64,
    /// The angular tolerance of the approximation.
    pub tol_angular: f64,
    /// The deflection of the sections along the guide.
    pub fleche: f64,
    /// The section law of the blend.
    pub law: SectionLaw,
    /// The side of the material the ball rolls on.
    pub side: BallSide,
}

impl Default for FaceBlendOptions {
    fn default() -> Self {
        Self {
            tol3d: 1e-4,
            tol2d: 1e-5,
            tol_angular: 1e-2,
            fleche: 1e-6,
            law: SectionLaw::Circular,
            side: BallSide::Outside,
        }
    }
}

/// The blend between two faces: its surface (the sections run along V), the contact
/// curves on both faces, and the reached 3d tolerance.
#[derive(Clone, Debug)]
pub struct FaceBlend {
    /// The blend surface.
    pub surface: Handle<GeomBSplineSurface>,
    /// The contact curves in the parameters of the first and of the second face.
    pub contacts: [Handle<dyn Geom2dCurve>; 2],
    /// The reached 3d tolerance of the approximation.
    pub tolerance: f64,
    /// The guide: the curve of the ball centers.
    pub guide: Handle<dyn GeomCurve>,
}

impl FaceBlend {
    /// The blend of radius `radius` between `face1` and `face2`, with the ball on
    /// `options.side` of the material; a decline named `FACE_BLEND_DECLINE` when no ball of
    /// the radius touches both faces.
    ///
    /// ```ignore
    /// let blend = FaceBlend::compute(&floor, &wall, 2.0, FaceBlendOptions::default())?;
    /// let face = blend.face()?;
    /// ```
    pub fn compute(
        face1: &Face,
        face2: &Face,
        radius: f64,
        options: FaceBlendOptions,
    ) -> Result<Self, Failure> {
        if radius.is_nan() || radius <= 0. {
            return Err(face_blend_decline(&format!(
                "radius = {radius}, expected a positive radius"
            )));
        }
        let guide = FaceBlendGuide::compute(face1, face2, radius, options.side)?;
        walk::walk_and_approximate(&guide, radius, options)
    }

    /// The blend surface as a face on its whole parameter domain; `blend.face()?`.
    pub fn face(&self) -> Result<Face, Failure> {
        let s: Handle<dyn GeomSurface> = self.surface.clone().into_upcast();
        let bounds = self
            .surface
            .get()
            .ok_or_else(|| Failure::new("FaceBlend::face: null surface"))?
            .bounds();
        BRepBuilderAPIMakeFace::from_surface_bounds(&s, bounds, self.tolerance)?.face()
    }
}
