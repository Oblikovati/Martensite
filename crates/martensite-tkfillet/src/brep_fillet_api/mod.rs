//! BRepFilletAPI: the fillet and chamfer algorithms of the API: the 3d fillets and
//! chamfers of the edges of a shape over the ChFi3d builders, the 2d fillets and
//! chamfers of a planar face, the face-face blend, and the contour interface they share.
mod general_fuse_assembly;
mod local_api;
mod local_operation;
mod make_chamfer;
mod make_fillet;
mod make_fillet2d;
#[cfg(test)]
mod tests;

pub use crate::chfi3d::{MIXED_CORNER_DECLINE, MixedCornerOrder};
pub use crate::face_blend::{
    BRepFilletAPIMakeFaceBlend, BallSide, FACE_BLEND_DECLINE, FaceBlend, FaceBlendOptions,
};
pub use general_fuse_assembly::GeneralFuseBlendAssembler;
pub use local_operation::BRepFilletAPILocalOperation;
pub use make_chamfer::BRepFilletAPIMakeChamfer;
pub use make_fillet::BRepFilletAPIMakeFillet;
pub use make_fillet2d::BRepFilletAPIMakeFillet2d;
