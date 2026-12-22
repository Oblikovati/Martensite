//! Reading and writing 3MF packages: a ZIP archive with one XML model of triangle meshes.
mod body_faces;
mod caf_reader;
mod caf_writer;
mod export_model;
mod material_table;
mod mesh_weld;
mod model_parser;
mod model_unit;
mod model_xml;
mod package;
mod parsed_model;
mod shape_builder;
mod xml_cursor;
mod zip_archive;
mod zip_writer;

pub use caf_reader::Rw3mfCafReader;
pub use caf_writer::Rw3mfCafWriter;

use martensite_tkernel::message::Message;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;

/// The XML namespace of the 3MF core specification.
const CORE_NAMESPACE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";

/// The failure of a package that breaks the format; `invalid_file("no model part")`.
fn invalid_file(text: &str) -> Failure {
    Failure::with_type("Rw3mf_InvalidFile", &format!("3MF: {text}"), "")
}

/// The failure of an export; `write_error("the stream refused the package")`.
fn write_error(text: &str) -> Failure {
    Failure::with_type("Rw3mf_WriteError", &format!("3MF: {text}"), "")
}

fn send_warning(text: &str) {
    Message::send_warning_text(&AsciiString::new(&format!("Warning: 3MF: {text}")));
}
