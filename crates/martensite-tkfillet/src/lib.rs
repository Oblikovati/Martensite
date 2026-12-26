//! Fillets and chamfers: their data structures and algorithms.
pub mod blend;
pub mod blend_func;
pub mod brep_blend;
pub mod brep_fillet_api;
pub mod chfi2d;
pub mod chfi3d;
pub mod chfi_ds;
pub mod chfikpart;
pub mod face_blend;
pub mod fillet_surf;
pub mod two_stage_blend;

pub use chfi3d::{
    CANAL_ENVELOPE_DECLINE, FilletSectionMode, MIXED_CORNER_DECLINE, MixedCornerOrder,
    ROLLING_BALL_DECLINE,
};
