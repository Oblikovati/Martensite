//! Writing and reading glTF 2.0: one JSON scene of nodes and triangle meshes, and one binary buffer.
mod base64_text;
mod caf_writer;
mod export_scene;
mod glb_container;
mod gltf_json;
mod material_table;
mod scene_json;

pub use caf_writer::RwGltfCafWriter;

use martensite_tkernel::message::Message;
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;

/// The failure of an export; `write_error("the stream refused the file")`.
fn write_error(text: &str) -> Failure {
    Failure::with_type("RwGltf_WriteError", &format!("glTF: {text}"), "")
}

fn send_warning(text: &str) {
    Message::send_warning_text(&AsciiString::new(&format!("Warning: glTF: {text}")));
}
