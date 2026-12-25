use super::{RwGltfInternalSection, serialization};
use martensite_tkde::de::{DeConfigurationContext, DeConfigurationNodeBase};
use martensite_tkernel::{ncollection::List, standard::SharedState, tcollection::AsciiString};
use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystem;

/// The settings scope of this format and vendor.
const SCOPE: &str = "provider.GLTF.Martensite";

/// The member that every glTF JSON text has, near its start for the writers of the format.
const ASSET_KEY: &[u8] = b"\"asset\"";

/// The glTF configuration node.
///
/// Publish with `new_configuration_node(Self::default())` or bind its owning handle before
/// building a provider: a standalone settings value has no owning self.
#[derive(Default)]
pub struct DeGltfConfigurationNode {
    pub(super) base: DeConfigurationNodeBase,
    /// Mutable glTF transfer parameters.
    pub internal_parameters: SharedState<RwGltfInternalSection>,
}
impl DeGltfConfigurationNode {
    /// Default settings; `DeGltfConfigurationNode::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Copies settings into independent state; `DeGltfConfigurationNode::copied_from(&node)`.
    pub fn copied_from(source: &Self) -> Self {
        Self {
            base: source.base.copied_state(),
            internal_parameters: SharedState::new(source.internal_parameters.snapshot()),
        }
    }
    /// The enabled state and global units; `node.configuration_node_base().is_enabled()`.
    pub fn configuration_node_base(&self) -> &DeConfigurationNodeBase {
        &self.base
    }
    /// Updates defined resource values; `node.load(&context)`.
    pub fn load(&self, context: &DeConfigurationContext) -> bool {
        let mut parameters = self.internal_parameters.write();
        parameters.system_cs = RwMeshCoordinateSystem::from_raw(
            context.integer_val("system.cs", parameters.system_cs.as_raw(), SCOPE) % 2,
        );
        parameters.read_root_prefix =
            context.string_val("read.root.prefix", &parameters.read_root_prefix, SCOPE);
        parameters.read_memory_limit_mib = context.integer_val(
            "read.memory.limit.mib",
            parameters.read_memory_limit_mib,
            SCOPE,
        );
        parameters.write_comment =
            context.string_val("write.comment", &parameters.write_comment, SCOPE);
        parameters.write_author =
            context.string_val("write.author", &parameters.write_author, SCOPE);
        true
    }
    /// Serializes the complete commented resource; `let text = node.save();`.
    pub fn save(&self) -> AsciiString {
        serialization::save(&self.internal_parameters.snapshot())
    }
    /// Recognizes a binary container by its magic, or a JSON text with an asset member: other
    /// formats are JSON texts too; `node.check_content(Some(b"glTF"))`.
    pub fn check_content(&self, buffer: Option<&[u8]>) -> bool {
        buffer.is_some_and(|bytes| {
            let text = bytes.trim_ascii_start();
            bytes.starts_with(b"glTF")
                || (text.starts_with(b"{")
                    && text
                        .windows(ASSET_KEY.len())
                        .any(|window| window == ASSET_KEY))
        })
    }
    /// Lists supported file suffixes; `assert_eq!(node.get_extensions().len(), 2);`.
    pub fn get_extensions(&self) -> List<AsciiString> {
        let mut extensions = List::default();
        extensions.append("gltf".into());
        extensions.append("glb".into());
        extensions
    }
}
