//! Writing and reading glTF 2.0: one JSON scene of nodes and triangle meshes, and one binary buffer.
mod accessor_data;
mod base64_text;
mod caf_reader;
mod caf_writer;
mod export_scene;
mod glb_container;
mod gltf_json;
mod json_fields;
mod material_table;
mod parsed_gltf;
mod scene_builder;
mod scene_json;

pub use caf_reader::RwGltfCafReader;
pub use caf_writer::RwGltfCafWriter;

use martensite_tkernel::message::Message;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;

/// The failure of a file that breaks the format; `invalid_file("no asset")`.
fn invalid_file(text: &str) -> Failure {
    Failure::with_type("RwGltf_InvalidFile", &format!("glTF: {text}"), "")
}

/// The failure of an export; `write_error("the stream refused the file")`.
fn write_error(text: &str) -> Failure {
    Failure::with_type("RwGltf_WriteError", &format!("glTF: {text}"), "")
}

fn send_warning(text: &str) {
    Message::send_warning_text(&AsciiString::new(&format!("Warning: glTF: {text}")));
}
