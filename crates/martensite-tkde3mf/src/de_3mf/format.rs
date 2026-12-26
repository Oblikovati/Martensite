//! 3MF as a mesh format of the shared provider.
use crate::rw_3mf::{Rw3mfCafReader, Rw3mfCafWriter};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystemConverter;
use martensite_tkrwmesh::rw_mesh::de_mesh::{RwMeshDeFormat, RwMeshDeSection};

/// The name of the model part in the archive, as producers write it.
const MODEL_PART: &[u8] = b"3d/3dmodel.model";

/// Values controlling 3MF transfers; `Rw3mfInternalSection::default()`.
pub type Rw3mfInternalSection = RwMeshDeSection;

/// The 3MF format: Z up, with the unit of the global settings.
pub struct Rw3mfDeFormat;

impl RwMeshDeFormat for Rw3mfDeFormat {
    const FORMAT: &'static str = "3MF";
    const NAME: &'static str = "3MF";
    const PROVIDER: &'static str = "De3mfProvider";
    const EXTENSIONS: &'static [&'static str] = &["3mf"];
    const SYSTEM_NOTE: &'static str = "a 3MF file is always Zup";
    type Reader = Rw3mfCafReader;
    type Writer = Rw3mfCafWriter;
    fn new_reader() -> Rw3mfCafReader {
        Rw3mfCafReader::new()
    }
    fn new_writer(
        converter: &RwMeshCoordinateSystemConverter,
        _path: &AsciiString,
    ) -> Rw3mfCafWriter {
        let mut writer = Rw3mfCafWriter::new();
        writer.set_coordinate_system_converter(converter);
        writer
    }
    /// A ZIP archive that names a 3D model near its start: other formats are ZIP archives too.
    fn check_content(bytes: &[u8]) -> bool {
        bytes.starts_with(b"PK\x03\x04")
            && bytes
                .windows(MODEL_PART.len())
                .any(|window| window.eq_ignore_ascii_case(MODEL_PART))
    }
}

#[cfg(test)]
mod tests {
    use super::Rw3mfDeFormat;
    use martensite_tkrwmesh::rw_mesh::de_mesh::RwMeshDeFormat;

    #[test]
    fn only_an_archive_with_a_model_is_recognized() {
        assert!(Rw3mfDeFormat::check_content(
            b"PK\x03\x04...3D/3DModel.model"
        ));
        assert!(!Rw3mfDeFormat::check_content(
            b"PK\x03\x04...word/document.xml"
        ));
    }
}
