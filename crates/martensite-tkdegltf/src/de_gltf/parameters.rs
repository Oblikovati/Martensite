use martensite_tkernel::tcollection::AsciiString;
use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystem;

/// Values controlling glTF transfers; `RwGltfInternalSection::default()`.
///
/// The format defines the unit and the system of its files, so neither is a setting.
#[derive(Clone, Debug, PartialEq)]
pub struct RwGltfInternalSection {
    /// The coordinate system of the document.
    pub system_cs: RwMeshCoordinateSystem,
    /// The prefix of the names given to roots without one.
    pub read_root_prefix: AsciiString,
    /// The memory limit of a read in MiB, -1 for none.
    pub read_memory_limit_mib: i32,
    /// The `Comments` extra of the asset of a written file.
    pub write_comment: AsciiString,
    /// The `Author` extra of the asset of a written file.
    pub write_author: AsciiString,
}
impl Default for RwGltfInternalSection {
    fn default() -> Self {
        Self {
            system_cs: RwMeshCoordinateSystem::Z_UP,
            read_root_prefix: AsciiString::default(),
            read_memory_limit_mib: -1,
            write_comment: AsciiString::default(),
            write_author: AsciiString::default(),
        }
    }
}
