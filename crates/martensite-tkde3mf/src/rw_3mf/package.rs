//! The parts of a 3MF package and the relationship that names its model.
use super::export_model::ExportModel;
use super::xml_cursor::XmlCursor;
use super::zip_archive::ZipArchive;
use super::zip_writer::ZipWriter;
use super::{invalid_file, model_xml};
use martensite_tkernel::standard::Failure;
use std::io::Write as _;

const CONTENT_TYPES_PART: &str = "[Content_Types].xml";
const RELATIONSHIPS_PART: &str = "_rels/.rels";
const MODEL_PART: &str = "3D/3dmodel.model";
const RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships";
const MODEL_RELATIONSHIP: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\
</Types>
";

fn relationships() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Relationships xmlns=\"{RELATIONSHIPS_NAMESPACE}\">\
         <Relationship Id=\"rel0\" Target=\"/{MODEL_PART}\" Type=\"{MODEL_RELATIONSHIP}\"/>\
         </Relationships>\n"
    )
}

/// The bytes of a package with one model; `let bytes = package_of(&model)?;`.
pub(super) fn package_of(model: &ExportModel) -> Result<Vec<u8>, Failure> {
    let mut archive = ZipWriter::default();
    archive.add_entry(CONTENT_TYPES_PART, |sink| {
        sink.write_all(CONTENT_TYPES.as_bytes())
    })?;
    archive.add_entry(RELATIONSHIPS_PART, |sink| {
        sink.write_all(relationships().as_bytes())
    })?;
    archive.add_entry(MODEL_PART, |sink| model_xml::write_model(sink, model))?;
    archive.finish()
}

/// The name of the part that the package gives as its model.
fn model_part_name(archive: &ZipArchive<'_>, limit: usize) -> Result<String, Failure> {
    let bytes = archive.part(RELATIONSHIPS_PART, limit)?;
    let mut cursor = XmlCursor::new(&bytes, RELATIONSHIPS_NAMESPACE)?;
    cursor.next_child()?;
    while let Some(relationship) = cursor.next_child()? {
        if relationship.required("Type")? == MODEL_RELATIONSHIP {
            let target = relationship.required("Target")?;
            return Ok(target.trim_start_matches('/').to_string());
        }
        cursor.skip()?;
    }
    Err(invalid_file(&format!(
        "{RELATIONSHIPS_PART} has no relationship of type {MODEL_RELATIONSHIP}; expected one"
    )))
}

/// The XML of the model of a package, of at most `limit` bytes; `model_part(&bytes, limit)?`.
pub(super) fn model_part(package: &[u8], limit: usize) -> Result<Vec<u8>, Failure> {
    let archive = ZipArchive::open(package)?;
    let name = model_part_name(&archive, limit)?;
    archive.part(&name, limit)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A package with a model text in a part of any name.
    pub(in crate::rw_3mf) fn package_with(part: &'static str, model: &str) -> Vec<u8> {
        let mut archive = ZipWriter::default();
        let links = relationships().replace(MODEL_PART, part);
        archive
            .add_entry(RELATIONSHIPS_PART, |sink| sink.write_all(links.as_bytes()))
            .unwrap();
        archive
            .add_entry(part, |sink| sink.write_all(model.as_bytes()))
            .unwrap();
        archive.finish().unwrap()
    }

    #[test]
    fn the_model_is_found_by_its_relationship() {
        let bytes = package_with("other/name.model", "<x/>");
        assert_eq!(model_part(&bytes, 1 << 20).unwrap(), b"<x/>");
    }

    #[test]
    fn a_package_without_a_model_is_refused() {
        let mut archive = ZipWriter::default();
        archive
            .add_entry(RELATIONSHIPS_PART, |sink| {
                write!(sink, "<Relationships xmlns=\"{RELATIONSHIPS_NAMESPACE}\"/>")
            })
            .unwrap();
        let failure = model_part(&archive.finish().unwrap(), 1 << 20).unwrap_err();
        assert!(failure.message().contains("no relationship"), "{failure:?}");
    }
}
