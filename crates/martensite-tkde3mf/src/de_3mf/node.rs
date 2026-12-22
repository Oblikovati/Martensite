use super::{Rw3mfInternalSection, serialization};
use martensite_tkde::de::{DeConfigurationContext, DeConfigurationNodeBase};
use martensite_tkernel::{ncollection::List, standard::SharedState, tcollection::AsciiString};
use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystem;

/// The settings scope of this format and vendor.
const SCOPE: &str = "provider.3MF.Martensite";

/// The name of the model part in the archive, as producers write it.
const MODEL_PART: &[u8] = b"3d/3dmodel.model";

/// The 3MF configuration node.
///
/// Publish with `new_configuration_node(Self::default())` or bind its owning handle before
/// building a provider: a standalone settings value has no owning self.
#[derive(Default)]
pub struct De3mfConfigurationNode {
    pub(super) base: DeConfigurationNodeBase,
    /// Mutable 3MF transfer parameters.
    pub internal_parameters: SharedState<Rw3mfInternalSection>,
}
impl De3mfConfigurationNode {
    /// Default settings; `De3mfConfigurationNode::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Copies settings into independent state; `De3mfConfigurationNode::copied_from(&node)`.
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
    /// Recognizes a ZIP archive that names a 3D model near its start: other formats are ZIP
    /// archives too; `node.check_content(Some(b"PK\x03\x04"))`.
    pub fn check_content(&self, buffer: Option<&[u8]>) -> bool {
        buffer.is_some_and(|bytes| {
            bytes.starts_with(b"PK\x03\x04")
                && bytes
                    .windows(MODEL_PART.len())
                    .any(|window| window.eq_ignore_ascii_case(MODEL_PART))
        })
    }
    /// Lists supported file suffixes; `assert_eq!(node.get_extensions().len(), 1);`.
    pub fn get_extensions(&self) -> List<AsciiString> {
        let mut extensions = List::default();
        extensions.append("3mf".into());
        extensions
    }
}
