//! The transfers of `DeGltfProvider`: shapes and documents, from and to files and streams.
use super::DeGltfConfigurationNode;
use crate::rw_gltf::{RwGltfCafReader, RwGltfCafWriter};
use martensite_tkbrep::topods::Shape;
use martensite_tkernel::{
    message::{Message, ProgressRange},
    ncollection::IndexedDataMap,
    osd::{IStream, OStream},
    standard::{Failure, Handle},
    tcollection::{AsciiString, ExtendedString},
};
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkrwmesh::rw_mesh::{RwMeshCafReader as _, RwMeshCoordinateSystemConverter};
use martensite_tkxcaf::xcaf_doc::XCAFDocDocumentTool;
use std::io::Cursor;

/// The size of one read from a stream of the framework.
const CHUNK: usize = 64 * 1024;

/// Where a transfer reads from; a stream has the path that its list gives it.
pub(super) enum ReadSource<'a> {
    File(&'a AsciiString),
    Stream(AsciiString, &'a mut dyn IStream),
}

/// Where a transfer writes to.
pub(super) enum WriteTarget<'a> {
    File(&'a AsciiString),
    Stream(AsciiString, &'a mut dyn OStream),
}

fn subject_of(kind: &str, path: &AsciiString) -> String {
    format!("{kind} {}", String::from_utf8_lossy(path.as_bytes()))
}

fn send_fail(text: &str) {
    Message::send_fail_text(&AsciiString::new(&format!(
        "Error in the DeGltfProvider during {text}"
    )));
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

impl ReadSource<'_> {
    /// How messages name the source; `source.subject()`.
    pub(super) fn subject(&self) -> String {
        match self {
            Self::File(path) => subject_of("the file", path),
            Self::Stream(path, _) => subject_of("the stream", path),
        }
    }
    fn load(
        self,
        reader: &mut RwGltfCafReader,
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

impl WriteTarget<'_> {
    /// How messages name the target; `target.subject()`.
    pub(super) fn subject(&self) -> String {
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
        writer: &RwGltfCafWriter,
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

/// The global length unit in meters.
fn global_unit(node: &DeGltfConfigurationNode) -> f64 {
    node.configuration_node_base()
        .global_parameters()
        .length_unit
        / 1000.0
}

fn configured_reader(node: &DeGltfConfigurationNode) -> RwGltfCafReader {
    let parameters = node.internal_parameters.snapshot();
    let mut reader = RwGltfCafReader::new();
    reader.set_system_length_unit(global_unit(node));
    reader.set_system_coordinate_system_kind(parameters.system_cs);
    reader.set_root_prefix(&parameters.read_root_prefix);
    reader.set_memory_limit_mib(parameters.read_memory_limit_mib);
    reader
}

/// A text file for the `.gltf` suffix, else a binary container.
fn is_binary_path(path: &AsciiString) -> bool {
    !path.as_bytes().to_ascii_lowercase().ends_with(b".gltf")
}

/// The format fixes meters and Y up for the file, so only the system of the document is set.
fn configured_writer(node: &DeGltfConfigurationNode, path: &AsciiString) -> RwGltfCafWriter {
    let global = node.configuration_node_base().global_parameters();
    let mut converter = RwMeshCoordinateSystemConverter::new();
    converter.set_input_length_unit(global.system_unit / 1000.0);
    converter.set_input_coordinate_system_kind(node.internal_parameters.snapshot().system_cs);
    let mut writer = RwGltfCafWriter::new(is_binary_path(path));
    writer.set_coordinate_system_converter(&converter);
    writer
}

fn file_information(node: &DeGltfConfigurationNode) -> IndexedDataMap<AsciiString, AsciiString> {
    let parameters = node.internal_parameters.snapshot();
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

/// Reads into a document, in its unit, or in the global one for a document without a unit.
pub(super) fn read_document(
    node: &DeGltfConfigurationNode,
    source: ReadSource<'_>,
    document: &Handle<TDocStdDocument>,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let subject = source.subject();
    let mut reader = configured_reader(node);
    reader.set_document(document)?;
    let is_read = source.load(&mut reader, progress)?;
    if !is_read {
        send_fail(&format!("reading {subject}"));
    }
    Ok(is_read)
}

/// Reads into a shape in the global unit.
pub(super) fn read_shape(
    node: &DeGltfConfigurationNode,
    source: ReadSource<'_>,
    shape: &mut Shape,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let subject = source.subject();
    let mut reader = configured_reader(node);
    if !source.load(&mut reader, progress)? {
        send_fail(&format!("reading {subject}"));
        return Ok(false);
    }
    *shape = reader.single_shape()?;
    Ok(true)
}

/// Writes a document in meters and Y up, as the format fixes; a `.gltf` path gives text.
pub(super) fn write_document(
    node: &DeGltfConfigurationNode,
    target: WriteTarget<'_>,
    document: &Handle<TDocStdDocument>,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let subject = target.subject();
    let writer = configured_writer(node, target.path());
    let is_written = target.store(&writer, document, &file_information(node), progress)?;
    if !is_written {
        send_fail(&format!("writing {subject}"));
    }
    Ok(is_written)
}

/// Writes a shape, taken in the global system unit, through a new document.
pub(super) fn write_shape(
    node: &DeGltfConfigurationNode,
    target: WriteTarget<'_>,
    shape: &Shape,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF"))?;
    let live = document.get().ok_or_else(|| {
        Failure::with_type(
            "Standard_NullObject",
            "DeGltfProvider: expected a new document",
            "",
        )
    })?;
    let tool = XCAFDocDocumentTool::shape_tool(&live.main()?)?;
    if let Some(tool) = tool.get() {
        tool.add_shape(shape, true, true)?;
    }
    write_document(node, target, &document, progress)
}
