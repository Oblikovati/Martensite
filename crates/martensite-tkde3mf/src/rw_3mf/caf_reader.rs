//! `Rw3mfCafReader`: a 3MF package into shapes and an exchange document.
use super::model_parser::parse_model;
use super::parsed_model::ParsedModel;
use super::shape_builder::ShapeBuilder;
use super::{invalid_file, package, send_warning};
use martensite_tkernel::impl_transient;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshCafReader, RwMeshCafReaderBase, RwMeshCoordinateSystem, RwMeshInputStream,
};
use std::io::Read as _;

/// Reads the core specification: the only item of the build becomes the root shape, and several
/// items become an assembly. An object is a face with a triangulation, a compound of one face for
/// each material of its mesh, or an assembly of its components. An object without a name is called
/// `Object <id>`.
///
/// The file states its unit, and its system is Z up. A file that breaks the format, or that
/// requires an extension, is a failure with the reason, and no shape is made from it.
///
/// ```no_run
/// use martensite_tkde3mf::rw_3mf::Rw3mfCafReader;
/// use martensite_tkernel::message::ProgressRange;
/// use martensite_tkernel::tcollection::AsciiString;
/// use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
/// let mut reader = Rw3mfCafReader::new();
/// reader.perform(&AsciiString::new("cube.3mf"), &ProgressRange::default()).unwrap();
/// assert!(!reader.single_shape().unwrap().is_null());
/// ```
pub struct Rw3mfCafReader {
    base: RwMeshCafReaderBase,
}

impl_transient!(Rw3mfCafReader, "Rw3mfCafReader", dyn RwMeshCafReader, interfaces: [dyn RwMeshCafReader]);

impl Default for Rw3mfCafReader {
    fn default() -> Self {
        Self::new()
    }
}

/// A limit in MiB as bytes; a negative one is no limit.
fn limit_in_bytes(mib: i32) -> usize {
    usize::try_from(mib).map_or(usize::MAX, |mib| mib.saturating_mul(1024 * 1024))
}

fn bytes_of(
    stream: &mut dyn RwMeshInputStream,
    file: &AsciiString,
    limit: usize,
) -> Result<Vec<u8>, Failure> {
    let refused = |reason: &str| {
        let name = String::from_utf8_lossy(file.as_bytes());
        invalid_file(&format!("'{name}' {reason}"))
    };
    let mut bytes = Vec::new();
    stream
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| refused(&format!("cannot be read: {error}")))?;
    match bytes.len() {
        0 => Err(refused("is empty or missing; expected a package")),
        size if size > limit => Err(refused(&format!(
            "is larger than the memory limit of {limit} bytes"
        ))),
        _ => Ok(bytes),
    }
}

impl Rw3mfCafReader {
    /// A reader of the files of the format; `Rw3mfCafReader::new()`.
    pub fn new() -> Self {
        let mut base = RwMeshCafReaderBase::default();
        base.coord_sys_converter
            .set_input_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
        Self { base }
    }
    fn take_header(&mut self, model: &ParsedModel) {
        self.base
            .coord_sys_converter
            .set_input_length_unit(model.unit.meters());
        for (name, text) in &model.metadata {
            self.base
                .metadata
                .add(AsciiString::new(name), AsciiString::new(text));
        }
    }
    fn build_shapes(&mut self, model: &ParsedModel) -> Result<(), Failure> {
        let converter = self.base.coord_sys_converter.clone();
        let mut builder = ShapeBuilder::new(model, &converter, &mut self.base.attrib_map);
        let shape = builder.build_shape()?;
        if !shape.is_null() {
            self.base.root_shapes.push(shape);
        }
        Ok(())
    }
}

fn report_omissions(model: &ParsedModel, file: &AsciiString) {
    let name = String::from_utf8_lossy(file.as_bytes());
    if model.has_unknown_properties {
        send_warning(&format!(
            "'{name}' has properties of an extension, such as color groups; they are not read"
        ));
    }
    if model.items.is_empty() {
        send_warning(&format!("'{name}' has no items to build; nothing is read"));
    }
}

impl RwMeshCafReader for Rw3mfCafReader {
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
        let limit = limit_in_bytes(self.base.memory_limit_mib);
        let bytes = bytes_of(stream, file, limit)?;
        let model = parse_model(&package::model_part(&bytes, limit)?)?;
        self.take_header(&model);
        if to_probe || progress.user_break() {
            return Ok(to_probe);
        }
        report_omissions(&model, file);
        self.build_shapes(&model)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::limit_in_bytes;

    #[test]
    fn a_negative_limit_is_none() {
        assert_eq!(limit_in_bytes(-1), usize::MAX);
        assert_eq!(limit_in_bytes(2), 2 << 20);
    }
}
