//! `RwGltfCafReader`: a glTF 2.0 file into shapes and an exchange document.
use super::base64_text::decode_base64;
use super::glb_container::{glb_chunks, is_glb};
use super::gltf_json::{JsonValue, parse_json};
use super::json_fields::{list_of, required_whole, text_of};
use super::parsed_gltf::{ParsedGltf, parse_gltf};
use super::scene_builder::SceneBuilder;
use super::{invalid_file, send_warning};
use martensite_tkernel::impl_transient;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshCafReader, RwMeshCafReaderBase, RwMeshCoordinateSystem, RwMeshInputStream,
    rw_mesh_limit_in_bytes, rw_mesh_stream_bytes,
};

/// The unit of the format is the meter.
const METER: f64 = 1.0;

/// Reads the core specification of glTF 2.0, as a `.glb` container or a `.gltf` text whose
/// buffers are in the container or in `data:` URIs. The default scene becomes the root shape: a
/// mesh is a face with a triangulation for each primitive, shared by the nodes that place it
/// rigidly, and a node with children is a compound with its name. Strips and fans become
/// triangles; points and lines are left out with a warning.
///
/// The file is in meters and Y up. A file that breaks the format, that requires an extension, or
/// that has a buffer in an external file, sparse accessors or quantized positions, is a failure
/// with the reason, and no shape is made from it.
///
/// ```no_run
/// use martensite_tkdegltf::rw_gltf::RwGltfCafReader;
/// use martensite_tkernel::message::ProgressRange;
/// use martensite_tkernel::tcollection::AsciiString;
/// use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
/// let mut reader = RwGltfCafReader::new();
/// reader.perform(&AsciiString::new("cube.glb"), &ProgressRange::default()).unwrap();
/// assert!(!reader.single_shape().unwrap().is_null());
/// ```
pub struct RwGltfCafReader {
    base: RwMeshCafReaderBase,
}

impl_transient!(RwGltfCafReader, "RwGltfCafReader", dyn RwMeshCafReader, interfaces: [dyn RwMeshCafReader]);

impl Default for RwGltfCafReader {
    fn default() -> Self {
        Self::new()
    }
}

fn bytes_of(
    stream: &mut dyn RwMeshInputStream,
    file: &AsciiString,
    limit: usize,
) -> Result<Vec<u8>, Failure> {
    rw_mesh_stream_bytes(stream, limit).map_err(|refusal| {
        let name = String::from_utf8_lossy(file.as_bytes());
        invalid_file(&format!("'{name}' {}", refusal.reason("a glTF file")))
    })
}

/// The JSON of a file and the binary chunk of a container.
fn json_and_binary(bytes: &[u8]) -> Result<(JsonValue, Option<Vec<u8>>), Failure> {
    if !is_glb(bytes) {
        return Ok((parse_json(bytes)?, None));
    }
    let chunks = glb_chunks(bytes)?;
    Ok((parse_json(chunks.json)?, chunks.binary.map(<[u8]>::to_vec)))
}

/// A version 2 file of the core specification, which is all this reader knows.
fn check_asset(root: &JsonValue) -> Result<(), Failure> {
    let asset = root.get("asset").cloned().unwrap_or(JsonValue::Null);
    let (version, minimum) = (text_of(&asset, "version"), text_of(&asset, "minVersion"));
    if !version.starts_with("2.") || !(minimum.is_empty() || minimum == "2.0") {
        return Err(invalid_file(&format!(
            "the asset has version '{version}' and minimum version '{minimum}'; expected version 2.x that needs at most 2.0"
        )));
    }
    let required = list_of(root, "extensionsRequired")?;
    if !required.is_empty() {
        return Err(invalid_file(&format!(
            "the file requires the extensions {required:?}; expected none, since only the core specification is read"
        )));
    }
    Ok(())
}

/// The bytes of a buffer: the binary chunk, or the content of a `data:` URI.
fn buffer_bytes(
    buffer: &JsonValue,
    index: usize,
    binary: &mut Option<Vec<u8>>,
) -> Result<Vec<u8>, Failure> {
    let length = required_whole(buffer, "byteLength")?;
    let uri = text_of(buffer, "uri");
    let bytes = match uri.split_once(";base64,") {
        None if uri.is_empty() && index == 0 => binary.take(),
        Some((kind, text)) if kind.starts_with("data:") => decode_base64(text),
        _ => None,
    };
    let bytes = bytes.ok_or_else(|| {
        invalid_file(&format!(
            "buffer {index} has the URI '{uri}'; expected the binary chunk or a base64 data: URI, since external files are not read"
        ))
    })?;
    if (bytes.len() as u64) < length {
        return Err(invalid_file(&format!(
            "buffer {index} has {} bytes; expected its byteLength of {length}",
            bytes.len()
        )));
    }
    Ok(bytes)
}

fn buffers_of(root: &JsonValue, mut binary: Option<Vec<u8>>) -> Result<Vec<Vec<u8>>, Failure> {
    let buffers = list_of(root, "buffers")?;
    (0..buffers.len())
        .map(|index| buffer_bytes(&buffers[index], index, &mut binary))
        .collect()
}

fn report_omissions(model: &ParsedGltf, file: &AsciiString) {
    let name = String::from_utf8_lossy(file.as_bytes());
    if model.skipped_primitives > 0 {
        send_warning(&format!(
            "'{name}' has {} primitives of points, lines or without positions; they are not read",
            model.skipped_primitives
        ));
    }
    if model.roots.is_empty() {
        send_warning(&format!(
            "'{name}' has no nodes in its scene; nothing is read"
        ));
    }
}

impl RwGltfCafReader {
    /// A reader of the files of the format; `RwGltfCafReader::new()`.
    pub fn new() -> Self {
        let mut base = RwMeshCafReaderBase::default();
        base.coord_sys_converter
            .set_input_coordinate_system_kind(RwMeshCoordinateSystem::GLTF);
        base.coord_sys_converter.set_input_length_unit(METER);
        Self { base }
    }
    /// The copyright, the generator and the text extras of the asset become the metadata.
    fn take_metadata(&mut self, root: &JsonValue) {
        let asset = root.get("asset").cloned().unwrap_or(JsonValue::Null);
        let mut metadata = vec![("Copyright".to_string(), text_of(&asset, "copyright"))];
        metadata.push(("Generator".to_string(), text_of(&asset, "generator")));
        if let Some(JsonValue::Object(extras)) = asset.get("extras") {
            let texts = extras
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())));
            metadata.extend(texts);
        }
        for (name, text) in metadata.iter().filter(|(_, text)| !text.is_empty()) {
            self.base
                .metadata
                .add(AsciiString::new(name), AsciiString::new(text));
        }
    }
    fn build_shapes(&mut self, model: &ParsedGltf) -> Result<(), Failure> {
        let converter = self.base.coord_sys_converter.clone();
        let mut builder = SceneBuilder::new(model, &converter, &mut self.base.attrib_map);
        let shape = builder.build_shape()?;
        if !shape.is_null() {
            self.base.root_shapes.push(shape);
        }
        Ok(())
    }
}

impl RwMeshCafReader for RwGltfCafReader {
    fn caf_base(&self) -> &RwMeshCafReaderBase {
        &self.base
    }
    fn caf_base_mut(&mut self) -> &mut RwMeshCafReaderBase {
        &mut self.base
    }
    fn perform_mesh(
        &mut self,
        stream: &mut dyn RwMeshInputStream,
        file: &AsciiString,
        progress: &ProgressRange<'_>,
        to_probe: bool,
    ) -> Result<bool, Failure> {
        let limit = rw_mesh_limit_in_bytes(self.base.memory_limit_mib);
        let (root, binary) = json_and_binary(&bytes_of(stream, file, limit)?)?;
        check_asset(&root)?;
        self.take_metadata(&root);
        if to_probe || progress.user_break() {
            return Ok(to_probe);
        }
        let model = parse_gltf(&root, &buffers_of(&root, binary)?)?;
        report_omissions(&model, file);
        self.build_shapes(&model)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::{buffers_of, check_asset};
    use crate::rw_gltf::gltf_json::parse_json;

    #[test]
    fn only_version_two_without_required_extensions_is_read() {
        let good = parse_json(br#"{"asset":{"version":"2.0"}}"#).unwrap();
        assert!(check_asset(&good).is_ok());
        for text in [
            r#"{"asset":{"version":"1.0"}}"#,
            r#"{"asset":{"version":"2.1","minVersion":"2.1"}}"#,
            r#"{"asset":{"version":"2.0"},"extensionsRequired":["KHR_draco_mesh_compression"]}"#,
        ] {
            assert!(
                check_asset(&parse_json(text.as_bytes()).unwrap()).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn buffers_come_from_the_container_or_a_data_uri() {
        let root = parse_json(
            br#"{"buffers":[{"byteLength":2},{"byteLength":3,"uri":"data:application/octet-stream;base64,Zm9v"}]}"#,
        )
        .unwrap();
        let buffers = buffers_of(&root, Some(vec![1, 2, 0, 0])).unwrap();
        assert_eq!(buffers, [vec![1, 2, 0, 0], b"foo".to_vec()]);
        assert!(buffers_of(&root, None).is_err(), "no binary chunk");
        let external = parse_json(br#"{"buffers":[{"byteLength":1,"uri":"model.bin"}]}"#).unwrap();
        assert!(buffers_of(&external, None).is_err());
        let short =
            parse_json(br#"{"buffers":[{"byteLength":9,"uri":"data:,;base64,Zm9v"}]}"#).unwrap();
        assert!(buffers_of(&short, None).is_err());
    }
}
