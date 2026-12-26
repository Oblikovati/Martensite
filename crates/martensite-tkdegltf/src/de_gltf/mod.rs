//! The glTF configuration node and provider of the data exchange framework, made by the shared
//! mesh format provider of `martensite-tkrwmesh` (#696).
//!
//! ```
//! use martensite_tkde::de::{DeConfigurationNode, DeProvider, new_configuration_node};
//! use martensite_tkdegltf::de_gltf::{DeGltfConfigurationNode, DeGltfProvider};
//! let node = new_configuration_node(DeGltfConfigurationNode::new());
//! let provider = DeGltfProvider::with_node(&node.cast::<dyn DeConfigurationNode>());
//! assert_eq!(provider.get_format().as_bytes(), b"GLTF");
//! ```
mod format;

pub use format::RwGltfInternalSection;

martensite_tkrwmesh::rw_mesh_de_provider!(
    format::RwGltfDeFormat,
    DeGltfConfigurationNode = "DeGltfConfigurationNode",
    DeGltfProvider = "DeGltfProvider"
);
