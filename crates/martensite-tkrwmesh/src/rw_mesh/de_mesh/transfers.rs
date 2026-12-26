//! The transfers of a mesh format provider: shapes and documents, from and to files and streams.
use super::{RwMeshCafWriter, RwMeshDeFormat, RwMeshDeSettings};
use crate::rw_mesh::{
    RwMeshCafReader as _, RwMeshCoordinateSystem, RwMeshCoordinateSystemConverter,
};
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationNode, DeProviderReadStreamList, DeProviderWriteStreamList, DeValidationUtils,
};
use martensite_tkernel::message::{Message, ProgressRange};
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::osd::{IStream, OStream};
use martensite_tkernel::standard::{Failure, Handle, RuntimeTyped, TransientHandleTarget};
use martensite_tkernel::tcollection::{AsciiString, ExtendedString};
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkxcaf::xcaf_doc::XCAFDocDocumentTool;
use std::io::Cursor;
use std::ops::Deref;

/// The size of one read from a stream of the framework.
const CHUNK: usize = 64 * 1024;

/// Where a transfer reads from; a stream has the path that its list gives it.
pub enum RwMeshDeSource<'a> {
    /// A file of the file system.
    File(&'a AsciiString),
    /// The main stream of a list, with its path.
    Stream(AsciiString, &'a mut dyn IStream),
}

/// Where a transfer writes to; a stream has the path that its list gives it.
pub enum RwMeshDeTarget<'a> {
    /// A file of the file system.
    File(&'a AsciiString),
    /// The main stream of a list, with its path.
    Stream(AsciiString, &'a mut dyn OStream),
}

/// What a provider is asked to do.
pub enum RwMeshDeRequest<'a> {
    /// Reads into a document, in its unit, or in the global one for a document without a unit.
    ReadDocument(RwMeshDeSource<'a>, &'a Handle<TDocStdDocument>),
    /// Reads into a shape in the global unit.
    ReadShape(RwMeshDeSource<'a>, &'a mut Shape),
    /// Writes the free shapes of a document.
    WriteDocument(RwMeshDeTarget<'a>, &'a Handle<TDocStdDocument>),
    /// Writes a shape, taken in the global system unit, through a new document.
    WriteShape(RwMeshDeTarget<'a>, &'a Shape),
}

fn subject_of(kind: &str, path: &AsciiString) -> String {
    format!("{kind} {}", String::from_utf8_lossy(path.as_bytes()))
}

fn send_fail<F: RwMeshDeFormat>(text: &str) {
    let text = format!("Error in the {} during {text}", F::PROVIDER);
    Message::send_fail_text(&AsciiString::new(&text));
}

fn bytes_of(stream: &mut dyn IStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        let size = stream.read(&mut chunk);
        bytes.extend_from_slice(&chunk[..size]);
        if size < CHUNK {
            return bytes;
        }
    }
}

impl<'a> RwMeshDeSource<'a> {
    /// The main stream of a list, when the list is valid; `RwMeshDeSource::from_streams(&mut list)`.
    pub fn from_streams(streams: &'a mut DeProviderReadStreamList<'_>) -> Option<Self> {
        if !DeValidationUtils::validate_read_stream_list(streams, &"reading stream".into(), true) {
            return None;
        }
        let first = streams.first_mut()?;
        Some(Self::Stream(first.path.clone(), &mut *first.stream))
    }
    /// How messages name the source; `source.subject()`.
    pub fn subject(&self) -> String {
        match self {
            Self::File(path) => subject_of("the file", path),
            Self::Stream(path, _) => subject_of("the stream", path),
        }
    }
    fn load<F: RwMeshDeFormat>(
        self,
        reader: &mut F::Reader,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        match self {
            Self::File(path) => reader.perform(path, progress),
            Self::Stream(path, stream) => {
                reader.perform_stream(&mut Cursor::new(bytes_of(stream)), progress, &path)
            }
        }
    }
}

impl<'a> RwMeshDeTarget<'a> {
    /// The main stream of a list, when the list is valid; `RwMeshDeTarget::from_streams(&mut list)`.
    pub fn from_streams(streams: &'a mut DeProviderWriteStreamList<'_>) -> Option<Self> {
        if !DeValidationUtils::validate_write_stream_list(streams, &"writing stream".into(), true) {
            return None;
        }
        let first = streams.first_mut()?;
        Some(Self::Stream(first.path.clone(), &mut *first.stream))
    }
    /// How messages name the target; `target.subject()`.
    pub fn subject(&self) -> String {
        match self {
            Self::File(path) => subject_of("the file", path),
            Self::Stream(path, _) => subject_of("the stream", path),
        }
    }
    fn path(&self) -> &AsciiString {
        match self {
            Self::File(path) => path,
            Self::Stream(path, _) => path,
        }
    }
    fn store(
        self,
        writer: &dyn RwMeshCafWriter,
        document: &Handle<TDocStdDocument>,
        information: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let stream = match self {
            Self::File(path) => return writer.write_file(path, document, information, progress),
            Self::Stream(_, stream) => stream,
        };
        let mut bytes = Vec::new();
        if !writer.write_stream(&mut bytes, document, information, progress)? {
            return Ok(false);
        }
        stream.write(&bytes);
        stream.flush();
        Ok(stream.good())
    }
}

impl RwMeshDeRequest<'_> {
    fn subject(&self) -> String {
        match self {
            Self::ReadDocument(source, _) | Self::ReadShape(source, _) => source.subject(),
            Self::WriteDocument(target, _) | Self::WriteShape(target, _) => target.subject(),
        }
    }
    fn document(&self) -> Option<&Handle<TDocStdDocument>> {
        match self {
            Self::ReadDocument(_, document) | Self::WriteDocument(_, document) => Some(document),
            _ => None,
        }
    }
}

/// The global length unit in meters.
fn global_unit(settings: &RwMeshDeSettings) -> f64 {
    settings
        .configuration_node_base()
        .global_parameters()
        .length_unit
        / 1000.0
}

fn configured_reader<F: RwMeshDeFormat>(settings: &RwMeshDeSettings) -> F::Reader {
    let parameters = settings.internal_parameters.snapshot();
    let mut reader = F::new_reader();
    reader.set_system_length_unit(global_unit(settings));
    reader.set_system_coordinate_system_kind(parameters.system_cs);
    reader.set_root_prefix(&parameters.read_root_prefix);
    reader.set_memory_limit_mib(parameters.read_memory_limit_mib);
    reader
}

/// The converter from the system of the document; a format that fixes its unit and system
/// overrides the output.
fn writer_converter(settings: &RwMeshDeSettings) -> RwMeshCoordinateSystemConverter {
    let global = settings.configuration_node_base().global_parameters();
    let mut converter = RwMeshCoordinateSystemConverter::new();
    converter.set_input_length_unit(global.system_unit / 1000.0);
    converter.set_input_coordinate_system_kind(settings.internal_parameters.snapshot().system_cs);
    converter.set_output_length_unit(global_unit(settings));
    converter.set_output_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
    converter
}

fn file_information(settings: &RwMeshDeSettings) -> IndexedDataMap<AsciiString, AsciiString> {
    let parameters = settings.internal_parameters.snapshot();
    let mut information = IndexedDataMap::default();
    for (name, text) in [
        ("Author", parameters.write_author),
        ("Comments", parameters.write_comment),
    ] {
        if !text.is_empty() {
            information.add(AsciiString::new(name), text);
        }
    }
    information
}

fn read<F: RwMeshDeFormat>(
    settings: &RwMeshDeSettings,
    source: RwMeshDeSource<'_>,
    document: Option<&Handle<TDocStdDocument>>,
    progress: &ProgressRange<'_>,
) -> Result<Option<F::Reader>, Failure> {
    let subject = source.subject();
    let mut reader = configured_reader::<F>(settings);
    if let Some(document) = document {
        reader.set_document(document)?;
    }
    if !source.load::<F>(&mut reader, progress)? {
        send_fail::<F>(&format!("reading {subject}"));
        return Ok(None);
    }
    Ok(Some(reader))
}

fn write_document<F: RwMeshDeFormat>(
    settings: &RwMeshDeSettings,
    target: RwMeshDeTarget<'_>,
    document: &Handle<TDocStdDocument>,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let subject = target.subject();
    let writer = F::new_writer(&writer_converter(settings), target.path());
    let is_written = target.store(&writer, document, &file_information(settings), progress)?;
    if !is_written {
        send_fail::<F>(&format!("writing {subject}"));
    }
    Ok(is_written)
}

fn document_of(shape: &Shape, provider: &str) -> Result<Handle<TDocStdDocument>, Failure> {
    let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF"))?;
    let live = document.get().ok_or_else(|| {
        let text = format!("{provider}: expected a new document");
        Failure::with_type("Standard_NullObject", &text, "")
    })?;
    let tool = XCAFDocDocumentTool::shape_tool(&live.main()?)?;
    if let Some(tool) = tool.get() {
        tool.add_shape(shape, true, true)?;
    }
    Ok(document)
}

fn perform<F: RwMeshDeFormat>(
    settings: &RwMeshDeSettings,
    request: RwMeshDeRequest<'_>,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    match request {
        RwMeshDeRequest::ReadDocument(source, document) => {
            Ok(read::<F>(settings, source, Some(document), progress)?.is_some())
        }
        RwMeshDeRequest::ReadShape(source, shape) => {
            let Some(reader) = read::<F>(settings, source, None, progress)? else {
                return Ok(false);
            };
            *shape = reader.single_shape()?;
            Ok(true)
        }
        RwMeshDeRequest::WriteDocument(target, document) => {
            write_document::<F>(settings, target, document, progress)
        }
        RwMeshDeRequest::WriteShape(target, shape) => {
            let document = document_of(shape, F::PROVIDER)?;
            write_document::<F>(settings, target, &document, progress)
        }
    }
}

/// Runs a request with the settings of the node of a provider, after the validation of the node
/// type `N` and of the document; false, with a message, when either is not valid.
///
/// ```ignore
/// let request = RwMeshDeRequest::ReadShape(RwMeshDeSource::File(&path), &mut shape);
/// rw_mesh_de_transfer::<Format, Node>(&provider.get_node(), request, &progress)?;
/// ```
pub fn rw_mesh_de_transfer<F, N>(
    node: &Handle<dyn DeConfigurationNode>,
    request: RwMeshDeRequest<'_>,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure>
where
    F: RwMeshDeFormat,
    N: RuntimeTyped + TransientHandleTarget + Deref<Target = RwMeshDeSettings>,
{
    let context = AsciiString::new(&format!("the transfer of {}", request.subject()));
    if request
        .document()
        .is_some_and(|d| !DeValidationUtils::validate_document(d, &context, true))
    {
        return Ok(false);
    }
    if !DeValidationUtils::validate_configuration_node(node, N::static_type(), &context, true) {
        return Ok(false);
    }
    let node = node.cast::<N>();
    node.get()
        .map_or(Ok(false), |node| perform::<F>(node, request, progress))
}
