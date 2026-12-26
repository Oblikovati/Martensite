//! The 3MF configuration node and provider of the data exchange framework, made by the shared
//! mesh format provider of `martensite-tkrwmesh` (#696).
//!
//! ```
//! use martensite_tkde::de::{DeConfigurationNode, DeProvider, new_configuration_node};
//! use martensite_tkde3mf::de_3mf::{De3mfConfigurationNode, De3mfProvider};
//! let node = new_configuration_node(De3mfConfigurationNode::new());
//! let provider = De3mfProvider::with_node(&node.cast::<dyn DeConfigurationNode>());
//! assert_eq!(provider.get_format().as_bytes(), b"3MF");
//! ```
mod format;

pub use format::Rw3mfInternalSection;

martensite_tkrwmesh::rw_mesh_de_provider!(
    format::Rw3mfDeFormat,
    De3mfConfigurationNode = "De3mfConfigurationNode",
    De3mfProvider = "De3mfProvider"
);
