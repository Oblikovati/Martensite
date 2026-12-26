//! The face-face blend (#698): a rolling-ball blend between two faces that share no
//! edge. Its guide is the intersection of the two faces offset by the radius; the
//! sections, the walking and the approximation are the ones of the edge blend, so every
//! section law applies.
mod boundary;
pub(crate) mod guide;
mod prism;
#[cfg(test)]
mod prism_tests;
mod range;
mod region;
mod solid;
mod trace;
mod walk;

pub(crate) use solid::apply_region;
pub use solid::{BRepFilletAPIMakeFaceBlend, BallSide};

use guide::FaceBlendGuide;

use crate::blend_func::SectionLaw;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg3d::geom::{GeomBSplineSurface, GeomGeometry, GeomSurface};
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeFace;

/// The kind name of every face-blend decline, so a host can refuse the case by name.
///
/// ```
/// use martensite_tkfillet::face_blend::FACE_BLEND_DECLINE;
/// assert_eq!(FACE_BLEND_DECLINE, "ChFi3d_FaceBlendDecline");
/// ```
pub const FACE_BLEND_DECLINE: &str = "ChFi3d_FaceBlendDecline";

/// A face-blend decline: `FACE_BLEND_DECLINE` with the offending value and the
/// expected shape.
pub(crate) fn face_blend_decline(detail: &str) -> Failure {
    Failure::with_message(FACE_BLEND_DECLINE, detail)
}

/// The two faces of a face-face blend paired with their underlying geometric surfaces.
pub(super) struct FacePair<'a> {
    /// The two trimmed faces.
    pub(super) faces: [&'a Face; 2],
    /// The underlying geometric surfaces of the two faces.
    pub(super) bases: [Handle<dyn GeomSurface>; 2],
}

impl<'a> FacePair<'a> {
    /// Extracts the underlying geometric surfaces of `faces`.
    pub(super) fn new(faces: [&'a Face; 2]) -> Result<Self, Failure> {
        let bases = [BRepTool::surface(faces[0])?, BRepTool::surface(faces[1])?];
        Ok(Self { faces, bases })
    }
}

/// The settings of a face-face blend, with stable defaults.
///
/// ```
/// use martensite_tkfillet::face_blend::FaceBlendOptions;
/// use martensite_tkmath::geom_abs::Shape as Continuity;
/// let opts = FaceBlendOptions::default();
/// assert_eq!(opts.tol3d, 1e-4);
/// assert_eq!(opts.continuity, Continuity::C1);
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
    /// The internal continuity requested from the sweep approximation (`G1`/`G2` map to `C1`/`C2`).
    pub continuity: Continuity,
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
            continuity: Continuity::C1,
            side: BallSide::Outside,
        }
    }
}

/// The blend between two faces: its surface (the sections run along V), the contact
/// curves on both faces, and the reached 3d tolerance.
///
/// Accessors return independent copies of the underlying geometry handles so callers
/// cannot mutate the published blend state through shared references.
///
/// ```ignore
/// let blend = FaceBlend::compute(&floor, &wall, 2.0, FaceBlendOptions::default())?;
/// let surface = blend.surface()?;
/// let face = blend.face()?;
/// ```
#[derive(Clone, Debug)]
pub struct FaceBlend {
    pub(crate) surface: Handle<GeomBSplineSurface>,
    pub(crate) contacts: [Handle<dyn Geom2dCurve>; 2],
    pub(crate) tolerance: f64,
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
        if !radius.is_finite() || radius <= 0. {
            return Err(face_blend_decline(&format!(
                "radius = {radius}, expected a positive finite radius"
            )));
        }
        let guide = FaceBlendGuide::compute(face1, face2, radius, options.side)?;
        walk::walk_and_approximate(&guide, radius, options)
    }

    /// The blend of radius `radius` between `face1` and `face2` over the explicit 3d span
    /// `span_endpoints`, bridging interior hole wires (#699).
    pub(crate) fn compute_over_span(
        face1: &Face,
        face2: &Face,
        radius: f64,
        span_endpoints: [Point3; 2],
        options: FaceBlendOptions,
    ) -> Result<Self, Failure> {
        if !radius.is_finite() || radius <= 0. {
            return Err(face_blend_decline(&format!(
                "radius = {radius}, expected a positive finite radius"
            )));
        }
        let guide =
            FaceBlendGuide::compute_over_span(face1, face2, radius, options.side, span_endpoints)?;
        walk::walk_and_approximate(&guide, radius, options)
    }

    /// Returns an independent copy of the blend B-spline surface;
    /// `let surface = blend.surface()?;`.
    pub fn surface(&self) -> Result<Handle<GeomBSplineSurface>, Failure> {
        let s = self.surface.get().ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                "FaceBlend::surface: surface handle is null, expected a computed GeomBSplineSurface",
            )
        })?;
        Ok(s.copy()?.into_downcast::<GeomBSplineSurface>())
    }

    /// Returns independent copies of the contact pcurves in the parameter domains of the
    /// first and second face; `let [c1, c2] = blend.contacts()?;`.
    pub fn contacts(&self) -> Result<[Handle<dyn Geom2dCurve>; 2], Failure> {
        Ok([self.copy_contact(0)?, self.copy_contact(1)?])
    }

    /// The reached 3d tolerance of the surface approximation; `blend.tolerance()`.
    pub fn tolerance(&self) -> f64 {
        self.tolerance
    }

    /// The blend surface as a face on its whole parameter domain; `let face = blend.face()?;`.
    pub fn face(&self) -> Result<Face, Failure> {
        let owned = self.surface()?;
        let bounds = owned
            .get()
            .ok_or_else(|| {
                Failure::with_message(
                    "Standard_NullObject",
                    "FaceBlend::face: copied surface handle is null, expected a GeomBSplineSurface",
                )
            })?
            .bounds();
        let s: Handle<dyn GeomSurface> = owned.into_upcast();
        BRepBuilderAPIMakeFace::from_surface_bounds(&s, bounds, self.tolerance)?.face()
    }

    /// Copies the `index`-th contact pcurve so the caller cannot mutate internal state.
    fn copy_contact(&self, index: usize) -> Result<Handle<dyn Geom2dCurve>, Failure> {
        let c = self.contacts[index].get().ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                &format!(
                    "FaceBlend::contacts: contact[{index}] handle is null, expected a computed Geom2dCurve"
                ),
            )
        })?;
        Ok(c.copy()?.into_cast::<dyn Geom2dCurve>())
    }
}
