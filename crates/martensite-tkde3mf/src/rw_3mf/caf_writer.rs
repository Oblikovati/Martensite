//! `Rw3mfCafWriter`: an exchange document into a 3MF package.
use super::export_model::{ExportCollector, ExportModel};
use super::model_unit::ModelUnit;
use super::{package, send_warning, write_error};
use martensite_tkernel::impl_transient;
use martensite_tkernel::message::{Message, ProgressRange, ProgressScope};
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::standard::{Failure, Handle, StandardTransient};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkrwmesh::rw_mesh::{RwMesh, RwMeshCoordinateSystemConverter};
use martensite_tkxcaf::xcaf_doc::XCAFDocDocumentTool;
use martensite_tkxcaf::xcaf_prs::{
    XCAF_PRS_DOCUMENT_EXPLORER_FLAGS_ONLY_LEAF_NODES, XCAFPrsDocumentExplorer, XCAFPrsStyle,
};
use std::io::Write;

/// The metadata names of the format. A name of the other mesh writers comes first where the
/// format has its own name for it.
const METADATA_NAMES: [(&str, &str); 11] = [
    ("Author", "Designer"),
    ("Comments", "Description"),
    ("Title", "Title"),
    ("Designer", "Designer"),
    ("Description", "Description"),
    ("Copyright", "Copyright"),
    ("LicenseTerms", "LicenseTerms"),
    ("Rating", "Rating"),
    ("CreationDate", "CreationDate"),
    ("ModificationDate", "ModificationDate"),
    ("Application", "Application"),
];

/// Writes the triangulations of a document, which must be computed beforehand.
///
/// Each solid, each shell outside a solid, and the remaining faces of a product make one object
/// with shared vertices; each instance of the product makes one item with its transform. The same
/// document gives the same bytes on each platform.
///
/// ```
/// use martensite_tkde3mf::rw_3mf::Rw3mfCafWriter;
/// use martensite_tkernel::message::ProgressRange;
/// use martensite_tkernel::ncollection::IndexedDataMap;
/// use martensite_tkernel::tcollection::ExtendedString;
/// use martensite_tklcaf::tdoc_std::TDocStdDocument;
/// let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF")).unwrap();
/// let mut bytes = Vec::new();
/// let is_written = Rw3mfCafWriter::new()
///     .write_stream(&mut bytes, &document, &IndexedDataMap::default(), &ProgressRange::default())
///     .unwrap();
/// assert!(!is_written && bytes.is_empty(), "the document has no mesh");
/// ```
#[derive(Clone, Default)]
pub struct Rw3mfCafWriter {
    converter: RwMeshCoordinateSystemConverter,
}

impl_transient!(Rw3mfCafWriter, "Rw3mfCafWriter", StandardTransient);

fn text_of(text: &AsciiString) -> String {
    String::from_utf8_lossy(text.as_bytes()).into_owned()
}

/// The metadata with a name of the format; the others are reported, since the format wants a
/// namespace for them.
fn metadata_of(
    file_info: &IndexedDataMap<AsciiString, AsciiString>,
) -> Vec<(&'static str, String)> {
    let mut metadata: Vec<(&'static str, String)> = Vec::new();
    for (key, value) in file_info.items() {
        let key = text_of(key);
        let known = METADATA_NAMES.iter().find(|(name, _)| *name == key);
        let is_new = |name: &str| metadata.iter().all(|(used, _)| *used != name);
        match known.filter(|(_, name)| is_new(name)) {
            Some((_, name)) => metadata.push((name, text_of(value))),
            None => send_warning(&format!(
                "metadata '{key}' is not written; expected each name of the core specification once"
            )),
        }
    }
    if !metadata.iter().any(|(name, _)| *name == "Application") {
        metadata.push(("Application", "Martensite".to_string()));
    }
    metadata
}

/// The name of the node, or of the nearest parent with one.
fn node_name(explorer: &XCAFPrsDocumentExplorer) -> Result<String, Failure> {
    let mut depth = explorer.current_depth();
    while depth >= 0 {
        let name = RwMesh::read_name_attribute(&explorer.current_at(depth)?.ref_label)?;
        if !name.is_empty() {
            return Ok(text_of(&name));
        }
        depth -= 1;
    }
    Ok(String::new())
}

/// The unit of a document in meters; without one, the given unit, or the millimeter.
fn document_unit(document: &Handle<TDocStdDocument>, otherwise: f64) -> Result<f64, Failure> {
    let mut unit = 1.0;
    if XCAFDocDocumentTool::get_length_unit(document, &mut unit)? {
        return Ok(unit);
    }
    if otherwise > 0.0 {
        return Ok(otherwise);
    }
    send_warning("the document has no length unit; millimeters are taken");
    Ok(ModelUnit::default().meters())
}

impl Rw3mfCafWriter {
    /// A writer in the system and the unit of the document; `Rw3mfCafWriter::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Sets the conversion to the system of the file, which the format defines as Z up. The input
    /// unit counts only for a document without one;
    /// `writer.set_coordinate_system_converter(&converter)`.
    pub fn set_coordinate_system_converter(&mut self, converter: &RwMeshCoordinateSystemConverter) {
        self.converter = converter.clone();
    }
    /// Writes the free shapes of a document into a stream, which needs no file system. The result
    /// is false, and the stream is untouched, without a mesh or after a user break;
    /// `writer.write_stream(&mut bytes, &document, &information, &progress)?`.
    pub fn write_stream(
        &self,
        stream: &mut dyn Write,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(bytes) = self.package(document, file_info, progress)? else {
            return Ok(false);
        };
        stream
            .write_all(&bytes)
            .and_then(|()| stream.flush())
            .map_err(|error| write_error(&format!("the stream refused the package: {error}")))?;
        Ok(true)
    }
    /// Writes the free shapes of a document into a file, which is made only for a complete
    /// package; `writer.write_file(&file, &document, &information, &progress)?`.
    pub fn write_file(
        &self,
        file: &AsciiString,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(bytes) = self.package(document, file_info, progress)? else {
            return Ok(false);
        };
        let path = text_of(file);
        std::fs::write(&path, bytes)
            .map_err(|error| write_error(&format!("file {path} cannot be written: {error}")))?;
        Ok(true)
    }
    fn package(
        &self,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<Option<Vec<u8>>, Failure> {
        let scope = ProgressScope::with_literal(progress, "3MF export", 1.0, true);
        let model = self.model(document, file_info, &scope)?;
        if !scope.more() {
            return Ok(None);
        }
        let Some(model) = model else {
            Message::send_fail_text(&AsciiString::new("3MF: the document has no mesh to write"));
            return Ok(None);
        };
        package::package_of(&model).map(Some)
    }
    fn model(
        &self,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        scope: &ProgressScope<'_>,
    ) -> Result<Option<ExportModel>, Failure> {
        let roots = RwMesh::free_shapes(document)?;
        let (converter, unit) = self.document_converter(document)?;
        let mut collector = ExportCollector::new(converter);
        let flags = XCAF_PRS_DOCUMENT_EXPLORER_FLAGS_ONLY_LEAF_NODES;
        let style = XCAFPrsStyle::default();
        let mut explorer = XCAFPrsDocumentExplorer::with_roots(document, &roots, flags, &style)?;
        while explorer.more() && scope.more() {
            collector.add_node(explorer.current(), &node_name(&explorer)?)?;
            drop(scope.next(1.0));
            explorer.next()?;
        }
        Ok(collector.finish(unit, metadata_of(file_info)))
    }
    /// The conversion of this document, and the unit that the file states.
    fn document_converter(
        &self,
        document: &Handle<TDocStdDocument>,
    ) -> Result<(RwMeshCoordinateSystemConverter, ModelUnit), Failure> {
        let mut converter = self.converter.clone();
        let input = document_unit(document, converter.input_length_unit())?;
        converter.set_input_length_unit(input);
        let output = Some(converter.output_length_unit()).filter(|unit| *unit > 0.0);
        // The file states its unit, so a change of unit keeps the size of the bodies.
        let unit = ModelUnit::from_meters(output.unwrap_or(input)).unwrap_or_default();
        converter.set_output_length_unit(unit.meters());
        Ok((converter, unit))
    }
}

impl martensite_tkrwmesh::rw_mesh::de_mesh::RwMeshCafWriter for Rw3mfCafWriter {
    fn write_stream(
        &self,
        stream: &mut dyn Write,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        Rw3mfCafWriter::write_stream(self, stream, document, file_info, progress)
    }
    fn write_file(
        &self,
        file: &AsciiString,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        Rw3mfCafWriter::write_file(self, file, document, file_info, progress)
    }
}
