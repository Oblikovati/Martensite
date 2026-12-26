//! `RwGltfCafWriter`: an exchange document into a glTF 2.0 file.
use super::base64_text::encode_base64;
use super::export_scene::{ExportScene, SceneCollector};
use super::glb_container::glb_of;
use super::gltf_json::{JsonObject, JsonValue, json_bytes};
use super::scene_json::payload_of;
use super::{send_warning, write_error};
use martensite_tkernel::impl_transient;
use martensite_tkernel::message::{Message, ProgressRange, ProgressScope};
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::standard::{Failure, Handle, StandardTransient};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkrwmesh::rw_mesh::{
    RwMesh, RwMeshCoordinateSystem, RwMeshCoordinateSystemConverter, RwMeshNameFormat,
};
use martensite_tkxcaf::xcaf_doc::XCAFDocDocumentTool;
use martensite_tkxcaf::xcaf_prs::{
    XCAF_PRS_DOCUMENT_EXPLORER_FLAGS_NONE, XCAFPrsDocumentExplorer, XCAFPrsStyle,
};
use std::io::Write;

/// The unit of the format is the meter.
const METER: f64 = 1.0;
/// The unit of a document without one.
const MILLIMETER: f64 = 0.001;
const DATA_URI: &str = "data:application/octet-stream;base64,";

/// Writes the triangulations of a document, which must be computed beforehand, as glTF 2.0.
///
/// Each product makes one mesh, with one primitive for each body and material, and its bodies have
/// shared vertices. Each node of the document, assembly or instance, makes one node with its name
/// and its local transform. The file is in meters and Y up. A binary writer makes a `.glb`
/// container; a text writer makes a `.gltf` file with its buffer in a `data:` URI, so that a
/// stream holds the whole file. The same document gives the same bytes on each platform.
///
/// ```
/// use martensite_tkdegltf::rw_gltf::RwGltfCafWriter;
/// use martensite_tkernel::message::ProgressRange;
/// use martensite_tkernel::ncollection::IndexedDataMap;
/// use martensite_tkernel::tcollection::ExtendedString;
/// use martensite_tklcaf::tdoc_std::TDocStdDocument;
/// let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF")).unwrap();
/// let mut bytes = Vec::new();
/// let is_written = RwGltfCafWriter::new(true)
///     .write_stream(&mut bytes, &document, &IndexedDataMap::default(), &ProgressRange::default())
///     .unwrap();
/// assert!(!is_written && bytes.is_empty(), "the document has no mesh");
/// ```
#[derive(Clone)]
pub struct RwGltfCafWriter {
    converter: RwMeshCoordinateSystemConverter,
    is_binary: bool,
}

impl_transient!(RwGltfCafWriter, "RwGltfCafWriter", StandardTransient);

fn text_of(text: &AsciiString) -> String {
    String::from_utf8_lossy(text.as_bytes()).into_owned()
}

/// The asset: `Copyright` has a member of the format; other metadata go to `extras`.
fn asset_of(file_info: &IndexedDataMap<AsciiString, AsciiString>) -> JsonValue {
    let mut asset = JsonObject::new();
    asset.insert("version".into(), "2.0".into());
    asset.insert("generator".into(), "Martensite".into());
    let mut extras = JsonObject::new();
    for (key, value) in file_info.items() {
        let (key, value) = (text_of(key), text_of(value));
        if key == "Copyright" {
            asset.insert("copyright".into(), value.into());
        } else {
            extras.insert(key, value.into());
        }
    }
    if !extras.is_empty() {
        asset.insert("extras".into(), JsonValue::Object(extras));
    }
    JsonValue::Object(asset)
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
    Ok(MILLIMETER)
}

impl RwGltfCafWriter {
    /// A writer of `.glb` files when binary, else of `.gltf` text; `RwGltfCafWriter::new(true)`.
    pub fn new(is_binary: bool) -> Self {
        Self {
            converter: RwMeshCoordinateSystemConverter::new(),
            is_binary,
        }
    }
    /// True for a writer of `.glb` files; `writer.is_binary()`.
    pub fn is_binary(&self) -> bool {
        self.is_binary
    }
    /// Sets the system and the unit of the document. The format fixes meters and Y up for the
    /// file, so the output of the converter does not count; a document without a system is Z up
    /// and the input unit counts only for a document without one;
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
        let Some(bytes) = self.file_bytes(document, file_info, progress)? else {
            return Ok(false);
        };
        stream
            .write_all(&bytes)
            .and_then(|()| stream.flush())
            .map_err(|error| write_error(&format!("the stream refused the file: {error}")))?;
        Ok(true)
    }
    /// Writes the free shapes of a document into a file, which is made only for a complete
    /// export; `writer.write_file(&file, &document, &information, &progress)?`.
    pub fn write_file(
        &self,
        file: &AsciiString,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        let Some(bytes) = self.file_bytes(document, file_info, progress)? else {
            return Ok(false);
        };
        let path = text_of(file);
        std::fs::write(&path, bytes)
            .map_err(|error| write_error(&format!("file {path} cannot be written: {error}")))?;
        Ok(true)
    }
    fn file_bytes(
        &self,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<Option<Vec<u8>>, Failure> {
        let scope = ProgressScope::with_literal(progress, "glTF export", 1.0, true);
        let scene = self.scene(document, &scope)?;
        if !scope.more() {
            return Ok(None);
        }
        let Some(scene) = scene else {
            Message::send_fail_text(&AsciiString::new("glTF: the document has no mesh to write"));
            return Ok(None);
        };
        self.encoded(&scene, asset_of(file_info)).map(Some)
    }
    /// The container, or the text with the buffer in a `data:` URI.
    fn encoded(&self, scene: &ExportScene, asset: JsonValue) -> Result<Vec<u8>, Failure> {
        let mut payload = payload_of(scene, asset);
        if self.is_binary {
            return glb_of(
                &json_bytes(&JsonValue::Object(payload.json)),
                &payload.buffer,
            );
        }
        let uri = format!("{DATA_URI}{}", encode_base64(&payload.buffer));
        let buffer = payload
            .json
            .get_mut("buffers")
            .and_then(|list| list.get_mut(0));
        if let Some(JsonValue::Object(buffer)) = buffer {
            buffer.insert("uri".into(), uri.into());
        }
        Ok(json_bytes(&JsonValue::Object(payload.json)))
    }
    fn scene(
        &self,
        document: &Handle<TDocStdDocument>,
        scope: &ProgressScope<'_>,
    ) -> Result<Option<ExportScene>, Failure> {
        let roots = RwMesh::free_shapes(document)?;
        let mut collector = SceneCollector::new(self.document_converter(document)?);
        let flags = XCAF_PRS_DOCUMENT_EXPLORER_FLAGS_NONE;
        let style = XCAFPrsStyle::default();
        let mut explorer = XCAFPrsDocumentExplorer::with_roots(document, &roots, flags, &style)?;
        while explorer.more() && scope.more() {
            let node = explorer.current();
            let name = RwMesh::format_name(
                RwMeshNameFormat::INSTANCE_OR_PRODUCT,
                &node.label,
                &node.ref_label,
            )?;
            let product =
                RwMesh::format_name(RwMeshNameFormat::PRODUCT, &node.label, &node.ref_label)?;
            let depth = usize::try_from(explorer.current_depth()).unwrap_or(0);
            collector.add_node(node, depth, &text_of(&name), &text_of(&product))?;
            drop(scope.next(1.0));
            explorer.next()?;
        }
        Ok(collector.finish())
    }
    /// The conversion of this document into meters and Y up.
    fn document_converter(
        &self,
        document: &Handle<TDocStdDocument>,
    ) -> Result<RwMeshCoordinateSystemConverter, Failure> {
        let mut converter = self.converter.clone();
        let input = document_unit(document, converter.input_length_unit())?;
        converter.set_input_length_unit(input);
        if !converter.has_input_coordinate_system() {
            converter.set_input_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
        }
        converter.set_output_coordinate_system_kind(RwMeshCoordinateSystem::GLTF);
        converter.set_output_length_unit(METER);
        Ok(converter)
    }
}

impl martensite_tkrwmesh::rw_mesh::de_mesh::RwMeshCafWriter for RwGltfCafWriter {
    fn write_stream(
        &self,
        stream: &mut dyn Write,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        RwGltfCafWriter::write_stream(self, stream, document, file_info, progress)
    }
    fn write_file(
        &self,
        file: &AsciiString,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        RwGltfCafWriter::write_file(self, file, document, file_info, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::asset_of;
    use martensite_tkernel::ncollection::IndexedDataMap;
    use martensite_tkernel::tcollection::AsciiString;

    #[test]
    fn the_copyright_has_its_member_and_the_rest_goes_to_extras() {
        let mut info = IndexedDataMap::default();
        info.add(AsciiString::new("Copyright"), AsciiString::new("me"));
        info.add(AsciiString::new("Author"), AsciiString::new("you"));
        let asset = asset_of(&info).to_string();
        let wanted = r#"{"copyright":"me","extras":{"Author":"you"},"generator":"Martensite","version":"2.0"}"#;
        assert_eq!(asset, wanted);
    }
}
