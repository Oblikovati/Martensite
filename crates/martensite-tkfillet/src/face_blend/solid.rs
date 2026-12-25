//! The face-face blend put into a solid (#698): the corner region between the blend
//! and the corner of the two faces (`region`) is added to the solid (ball outside the
//! material) or removed from it (ball inside), and the result must pass BRepCheck.
use super::region;
use super::{FaceBlend, FaceBlendOptions};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::topods::{Face, Shape};
use martensite_tkernel::standard::Failure;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;

/// Where the rolling ball is with respect to the material of the solid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BallSide {
    /// On the side of the outer normals: the blend adds material between the faces.
    #[default]
    Outside,
    /// On the side of the inner normals: the blend removes material between the faces.
    Inside,
}

/// The solid with the corner region added (ball outside) or removed (ball inside);
/// Standard_Failure naming the operation when the boolean fails.
pub(super) fn combined(shape: &Shape, region: &Shape, side: BallSide) -> Result<Shape, Failure> {
    let (done, result) = match side {
        BallSide::Outside => {
            let op = BRepAlgoAPIFuse::from_shapes(shape, region)?;
            (op.is_done(), op.shape().to_shape())
        }
        BallSide::Inside => {
            let op = BRepAlgoAPICut::from_shapes(shape, region)?;
            (op.is_done(), op.shape().to_shape())
        }
    };
    if done {
        return Ok(result);
    }
    Err(Failure::with_message(
        "Standard_Failure",
        &format!(
            "face blend: the {side:?} boolean with the corner region failed, expected a done boolean"
        ),
    ))
}

/// `BRepFilletAPIMakeFaceBlend`: the solid `shape` with a face-face blend of radius
/// `radius` between its faces `face1` and `face2`, which share no edge, of any surface
/// types whose surfaces meet in a corner beside the blend.
///
/// ```ignore
/// let made = BRepFilletAPIMakeFaceBlend::new(&solid, &floor, &wall, 2.0, FaceBlendOptions::default())?;
/// let result = made.shape();
/// ```
pub struct BRepFilletAPIMakeFaceBlend {
    blend: FaceBlend,
    shape: Shape,
}

impl BRepFilletAPIMakeFaceBlend {
    /// The blended solid; a decline named `FACE_BLEND_DECLINE` for a case it cannot
    /// build, and Standard_Failure naming the check when the result is not valid.
    pub fn new(
        shape: &Shape,
        face1: &Face,
        face2: &Face,
        radius: f64,
        options: FaceBlendOptions,
    ) -> Result<Self, Failure> {
        let blend = FaceBlend::compute(face1, face2, radius, options)?;
        let tol = blend.tolerance.max(options.tol3d);
        let region = region::corner_region(&blend, [face1, face2], tol)?;
        let result = combined(shape, &region, options.side)?;
        if !BRepCheckAnalyzer::new(&result, true, false, false)?.is_valid()? {
            return Err(Failure::with_message(
                "Standard_Failure",
                &format!(
                    "face blend of radius {radius}: the result fails BRepCheck, expected a valid solid"
                ),
            ));
        }
        Ok(Self {
            blend,
            shape: result,
        })
    }

    /// The blended solid; `made.shape()`.
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// The blend surface and its contact curves; `made.blend().tolerance`.
    pub fn blend(&self) -> &FaceBlend {
        &self.blend
    }
}
