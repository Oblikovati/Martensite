//! The transfers of `De3mfProvider`: shapes and documents, from and to files and streams.
use super::De3mfConfigurationNode;
use crate::rw_3mf::{Rw3mfCafReader, Rw3mfCafWriter};
use martensite_tkbrep::topods::Shape;
use martensite_tkernel::{
    message::{Message, ProgressRange},
    ncollection::IndexedDataMap,
    osd::{IStream, OStream},
    standard::{Failure, Handle},
    tcollection::{AsciiString, ExtendedString},
};
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshCafReader as _, RwMeshCoordinateSystem, RwMeshCoordinateSystemConverter,
};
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
        "Error in the De3mfProvider during {text}"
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
        reader: &mut Rw3mfCafReader,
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
    fn store(
        self,
        writer: &Rw3mfCafWriter,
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
fn global_unit(node: &De3mfConfigurationNode) -> f64 {
    node.configuration_node_base()
        .global_parameters()
        .length_unit
        / 1000.0
}

fn configured_reader(node: &De3mfConfigurationNode) -> Rw3mfCafReader {
    let parameters = node.internal_parameters.snapshot();
    let mut reader = Rw3mfCafReader::new();
    reader.set_system_length_unit(global_unit(node));
    reader.set_system_coordinate_system_kind(parameters.system_cs);
    reader.set_root_prefix(&parameters.read_root_prefix);
    reader.set_memory_limit_mib(parameters.read_memory_limit_mib);
    reader
}

fn configured_writer(node: &De3mfConfigurationNode) -> Rw3mfCafWriter {
    let global = node.configuration_node_base().global_parameters();
    let mut converter = RwMeshCoordinateSystemConverter::new();
    converter.set_input_length_unit(global.system_unit / 1000.0);
    converter.set_input_coordinate_system_kind(node.internal_parameters.snapshot().system_cs);
    converter.set_output_length_unit(global_unit(node));
    converter.set_output_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
    let mut writer = Rw3mfCafWriter::new();
    writer.set_coordinate_system_converter(&converter);
    writer
}

fn file_information(node: &De3mfConfigurationNode) -> IndexedDataMap<AsciiString, AsciiString> {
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
    node: &De3mfConfigurationNode,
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
    node: &De3mfConfigurationNode,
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

/// Writes a document in the global unit, or in millimeters when the format does not have it.
pub(super) fn write_document(
    node: &De3mfConfigurationNode,
    target: WriteTarget<'_>,
    document: &Handle<TDocStdDocument>,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let subject = target.subject();
    let writer = configured_writer(node);
    let is_written = target.store(&writer, document, &file_information(node), progress)?;
    if !is_written {
        send_fail(&format!("writing {subject}"));
    }
    Ok(is_written)
}

/// Writes a shape, taken in the global system unit, through a new document.
pub(super) fn write_shape(
    node: &De3mfConfigurationNode,
    target: WriteTarget<'_>,
    shape: &Shape,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF"))?;
    let live = document.get().ok_or_else(|| {
        Failure::with_type(
            "Standard_NullObject",
            "De3mfProvider: expected a new document",
            "",
        )
    })?;
    let tool = XCAFDocDocumentTool::shape_tool(&live.main()?)?;
    if let Some(tool) = tool.get() {
        tool.add_shape(shape, true, true)?;
    }
    write_document(node, target, &document, progress)
}
