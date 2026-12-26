//! The configuration node and provider of a mesh format in the data exchange framework.
//!
//! The 3MF and glTF providers had the same settings, transfers and framework glue (#696). A format
//! now fills in [`RwMeshDeFormat`] and [`rw_mesh_de_provider!`](crate::rw_mesh_de_provider)
//! makes its node and provider types.
mod format;
mod macros;
mod settings;
mod transfers;

pub use format::{RwMeshCafWriter, RwMeshDeFormat};
pub use settings::{RwMeshDeSection, RwMeshDeSettings};
pub use transfers::{RwMeshDeRequest, RwMeshDeSource, RwMeshDeTarget, rw_mesh_de_transfer};
