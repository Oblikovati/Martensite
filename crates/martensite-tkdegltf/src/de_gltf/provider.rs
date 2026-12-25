//! `DeGltfProvider`: the file and stream transfers of the provider interface.
use super::DeGltfConfigurationNode;
use super::transfers::{self, ReadSource, WriteTarget};
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationNode, DeProvider, DeProviderBase, DeProviderReadStreamList,
    DeProviderWriteStreamList, DeValidationUtils, DeWorkSession,
};
use martensite_tkernel::{
    impl_transient,
    message::ProgressRange,
    standard::{Failure, Handle, RuntimeTyped},
    tcollection::AsciiString,
};
use martensite_tklcaf::tdoc_std::TDocStdDocument;

/// Transfers glTF files and streams with the settings of its node; a work session is accepted and
/// ignored.
///
/// ```
/// use martensite_tkde::de::{DeConfigurationNode, DeProvider, new_configuration_node};
/// use martensite_tkdegltf::de_gltf::{DeGltfConfigurationNode, DeGltfProvider};
/// let node = new_configuration_node(DeGltfConfigurationNode::new());
/// let provider = DeGltfProvider::with_node(&node.cast::<dyn DeConfigurationNode>());
/// assert_eq!(provider.get_format().as_bytes(), b"GLTF");
/// ```
#[derive(Default)]
pub struct DeGltfProvider {
    base: DeProviderBase,
}
impl_transient!(DeGltfProvider, "DeGltfProvider", dyn DeProvider, interfaces: [dyn DeProvider]);

/// The main stream of a list, when the list is valid.
fn read_source<'s>(streams: &'s mut DeProviderReadStreamList<'_>) -> Option<ReadSource<'s>> {
    if !DeValidationUtils::validate_read_stream_list(streams, &"reading stream".into(), true) {
        return None;
    }
    let first = streams.first_mut()?;
    Some(ReadSource::Stream(first.path.clone(), &mut *first.stream))
}

/// The main stream of a list, when the list is valid.
fn write_target<'s>(streams: &'s mut DeProviderWriteStreamList<'_>) -> Option<WriteTarget<'s>> {
    if !DeValidationUtils::validate_write_stream_list(streams, &"writing stream".into(), true) {
        return None;
    }
    let first = streams.first_mut()?;
    Some(WriteTarget::Stream(first.path.clone(), &mut *first.stream))
}

impl DeGltfProvider {
    /// A provider without a node, for `set_node`; `DeGltfProvider::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// A provider on a node, keeping that node rather than a copy; `DeGltfProvider::with_node(&node)`.
    pub fn with_node(node: &Handle<dyn DeConfigurationNode>) -> Self {
        Self {
            base: DeProviderBase::with_node(node),
        }
    }
    /// The node, after the validation of its type and of the document of the transfer.
    fn node_for(
        &self,
        subject: &str,
        document: Option<&Handle<TDocStdDocument>>,
    ) -> Option<Handle<DeGltfConfigurationNode>> {
        let context = AsciiString::new(&format!("the transfer of {subject}"));
        if document.is_some_and(|d| !DeValidationUtils::validate_document(d, &context, true)) {
            return None;
        }
        let node = self.get_node();
        let is_valid = DeValidationUtils::validate_configuration_node(
            &node,
            DeGltfConfigurationNode::static_type(),
            &context,
            true,
        );
        is_valid.then(|| node.cast::<DeGltfConfigurationNode>())
    }
}

impl DeProvider for DeGltfProvider {
    fn provider_base(&self) -> &DeProviderBase {
        &self.base
    }
    fn get_format(&self) -> AsciiString {
        AsciiString::new("GLTF")
    }
    fn get_vendor(&self) -> AsciiString {
        AsciiString::new("Martensite")
    }
    fn read_document_with_session(
        &self,
        path: &AsciiString,
        document: &Handle<TDocStdDocument>,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.read_document(path, document, progress)
    }
    fn read_document(
        &self,
        path: &AsciiString,
        document: &Handle<TDocStdDocument>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let source = ReadSource::File(path);
        let Some(node) = self.node_for(&source.subject(), Some(document)) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::read_document(node, source, document, progress)
        })
    }
    fn write_document_with_session(
        &self,
        path: &AsciiString,
        document: &Handle<TDocStdDocument>,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.write_document(path, document, progress)
    }
    fn write_document(
        &self,
        path: &AsciiString,
        document: &Handle<TDocStdDocument>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let target = WriteTarget::File(path);
        let Some(node) = self.node_for(&target.subject(), Some(document)) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::write_document(node, target, document, progress)
        })
    }
    fn read_document_streams_with_session(
        &self,
        streams: &mut DeProviderReadStreamList<'_>,
        document: &Handle<TDocStdDocument>,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.read_document_streams(streams, document, progress)
    }
    fn read_document_streams(
        &self,
        streams: &mut DeProviderReadStreamList<'_>,
        document: &Handle<TDocStdDocument>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(source) = read_source(streams) else {
            return Ok(false);
        };
        let Some(node) = self.node_for(&source.subject(), Some(document)) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::read_document(node, source, document, progress)
        })
    }
    fn write_document_streams_with_session(
        &self,
        streams: &mut DeProviderWriteStreamList<'_>,
        document: &Handle<TDocStdDocument>,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.write_document_streams(streams, document, progress)
    }
    fn write_document_streams(
        &self,
        streams: &mut DeProviderWriteStreamList<'_>,
        document: &Handle<TDocStdDocument>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(target) = write_target(streams) else {
            return Ok(false);
        };
        let Some(node) = self.node_for(&target.subject(), Some(document)) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::write_document(node, target, document, progress)
        })
    }
    fn read_shape_with_session(
        &self,
        path: &AsciiString,
        shape: &mut Shape,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.read_shape(path, shape, progress)
    }
    fn read_shape(
        &self,
        path: &AsciiString,
        shape: &mut Shape,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let source = ReadSource::File(path);
        let Some(node) = self.node_for(&source.subject(), None) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::read_shape(node, source, shape, progress)
        })
    }
    fn write_shape_with_session(
        &self,
        path: &AsciiString,
        shape: &Shape,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.write_shape(path, shape, progress)
    }
    fn write_shape(
        &self,
        path: &AsciiString,
        shape: &Shape,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let target = WriteTarget::File(path);
        let Some(node) = self.node_for(&target.subject(), None) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::write_shape(node, target, shape, progress)
        })
    }
    fn read_shape_streams_with_session(
        &self,
        streams: &mut DeProviderReadStreamList<'_>,
        shape: &mut Shape,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.read_shape_streams(streams, shape, progress)
    }
    fn read_shape_streams(
        &self,
        streams: &mut DeProviderReadStreamList<'_>,
        shape: &mut Shape,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(source) = read_source(streams) else {
            return Ok(false);
        };
        let Some(node) = self.node_for(&source.subject(), None) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::read_shape(node, source, shape, progress)
        })
    }
    fn write_shape_streams_with_session(
        &self,
        streams: &mut DeProviderWriteStreamList<'_>,
        shape: &Shape,
        _work_session: &mut DeWorkSession,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        self.write_shape_streams(streams, shape, progress)
    }
    fn write_shape_streams(
        &self,
        streams: &mut DeProviderWriteStreamList<'_>,
        shape: &Shape,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(target) = write_target(streams) else {
            return Ok(false);
        };
        let Some(node) = self.node_for(&target.subject(), None) else {
            return Ok(false);
        };
        node.get().map_or(Ok(false), |node| {
            transfers::write_shape(node, target, shape, progress)
        })
    }
}
