//! `DeGltfConfigurationNode` as a node of the data exchange framework.
use super::{DeGltfConfigurationNode, DeGltfProvider};
use martensite_tkde::de::{
    DeConfigurationContext, DeConfigurationNode, DeConfigurationNodeBase, DeProvider, live,
    new_configuration_node,
};
use martensite_tkernel::{
    impl_transient,
    ncollection::{Buffer, List},
    standard::{Failure, Handle},
    tcollection::AsciiString,
};

impl_transient!(DeGltfConfigurationNode, "DeGltfConfigurationNode", dyn DeConfigurationNode, interfaces: [dyn DeConfigurationNode]);

impl DeConfigurationNode for DeGltfConfigurationNode {
    fn configuration_node_base(&self) -> &DeConfigurationNodeBase {
        &self.base
    }
    fn load(&self, resource: &Handle<DeConfigurationContext>) -> Result<bool, Failure> {
        Ok(Self::load(
            self,
            live(resource, "DeGltfConfigurationNode::Load")?,
        ))
    }
    fn save(&self) -> AsciiString {
        Self::save(self)
    }
    fn copy(&self) -> Handle<dyn DeConfigurationNode> {
        new_configuration_node(Self::copied_from(self)).cast()
    }
    fn build_provider(&self) -> Handle<dyn DeProvider> {
        // A later Load and every provider must observe this same node.
        let node = self.base.this().expect(
            "DeGltfConfigurationNode::BuildProvider: unbound node; expected new_configuration_node or DeWrapper::bind before the factory call",
        );
        Handle::new(DeGltfProvider::with_node(&node)).cast()
    }
    fn get_format(&self) -> AsciiString {
        "GLTF".into()
    }
    fn get_vendor(&self) -> AsciiString {
        "Martensite".into()
    }
    fn get_extensions(&self) -> List<AsciiString> {
        Self::get_extensions(self)
    }
    fn is_import_supported(&self) -> bool {
        true
    }
    fn is_export_supported(&self) -> bool {
        true
    }
    fn is_stream_supported(&self) -> bool {
        true
    }
    fn check_content(&self, buffer: &Handle<Buffer>) -> bool {
        Self::check_content(self, buffer.get().map(Buffer::as_slice))
    }
}
