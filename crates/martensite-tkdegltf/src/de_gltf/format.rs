//! glTF as a mesh format of the shared provider.
use crate::rw_gltf::{RwGltfCafReader, RwGltfCafWriter};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystemConverter;
use martensite_tkrwmesh::rw_mesh::de_mesh::{RwMeshDeFormat, RwMeshDeSection};

/// The member that every glTF JSON text has, near its start for the writers of the format.
const ASSET_KEY: &[u8] = b"\"asset\"";

/// Values controlling glTF transfers; `RwGltfInternalSection::default()`.
pub type RwGltfInternalSection = RwMeshDeSection;

/// The glTF format, which fixes meters and Y up for its files.
pub struct RwGltfDeFormat;

/// A text file for the `.gltf` suffix, else a binary container.
fn is_binary_path(path: &AsciiString) -> bool {
    !path.as_bytes().to_ascii_lowercase().ends_with(b".gltf")
}

impl RwMeshDeFormat for RwGltfDeFormat {
    const FORMAT: &'static str = "GLTF";
    const NAME: &'static str = "glTF";
    const PROVIDER: &'static str = "DeGltfProvider";
    const EXTENSIONS: &'static [&'static str] = &["gltf", "glb"];
    const SYSTEM_NOTE: &'static str = "a glTF file is always Yup";
    type Reader = RwGltfCafReader;
    type Writer = RwGltfCafWriter;
    fn new_reader() -> RwGltfCafReader {
        RwGltfCafReader::new()
    }
    /// The writer takes only the system of the document from the converter.
    fn new_writer(
        converter: &RwMeshCoordinateSystemConverter,
        path: &AsciiString,
    ) -> RwGltfCafWriter {
        let mut writer = RwGltfCafWriter::new(is_binary_path(path));
        writer.set_coordinate_system_converter(converter);
        writer
    }
    /// A binary container by its magic, or a JSON text with an asset member: other formats are
    /// JSON texts too.
    fn check_content(bytes: &[u8]) -> bool {
        let text = bytes.trim_ascii_start();
        bytes.starts_with(b"glTF")
            || (text.starts_with(b"{")
                && text
                    .windows(ASSET_KEY.len())
                    .any(|window| window == ASSET_KEY))
    }
}

#[cfg(test)]
mod tests {
    use super::{RwGltfDeFormat, is_binary_path};
    use martensite_tkrwmesh::rw_mesh::de_mesh::RwMeshDeFormat;

    #[test]
    fn only_a_gltf_suffix_gives_text() {
        assert!(!is_binary_path(&"a.GLTF".into()));
        assert!(is_binary_path(&"a.glb".into()) && is_binary_path(&"a".into()));
        assert!(RwGltfDeFormat::check_content(b"glTF"));
    }
}
