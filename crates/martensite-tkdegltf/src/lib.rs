//! glTF exchange: [`rw_gltf`] writes and reads the core specification of glTF 2.0, as a binary
//! `.glb` file or a `.gltf` text with its buffer inside, and [`de_gltf`] registers the format
//! with the data exchange framework.
pub mod de_gltf;

pub mod rw_gltf;
