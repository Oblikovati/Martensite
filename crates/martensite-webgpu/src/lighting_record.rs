//! The Vulkan reference's lighting record for the WebGPU surface shader (#649).
//!
//! Vulkan is the reference renderer. Its lit shaders read `RenderLighting::encode_into` as a
//! std430 storage buffer; `surface.wgsl` declares the same layout and evaluates the same
//! equations, so both backends shade from identical bytes.
use martensite_render_core::RenderLighting;

/// Bytes of the record header: world and normal matrices, eye, ambient, eight material slots
/// and the settings word, before the light sources.
pub(crate) const LIGHTING_HEADER_BYTES: usize = 304;
/// Bytes of one light source record.
pub(crate) const LIGHT_SOURCE_BYTES: usize = 80;

/// The record of `lighting`, or a zero record (no lights, Unlit) for a draw without lighting.
/// WGSL sizes a runtime array binding with at least one element, so one source is always present.
/// Example: `let bytes = lighting_record_bytes(draw.lighting.as_ref());`.
pub(crate) fn lighting_record_bytes(lighting: Option<&RenderLighting>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(lighting) = lighting {
        lighting.encode_into(&mut bytes);
    }
    let minimum = LIGHTING_HEADER_BYTES + LIGHT_SOURCE_BYTES;
    if bytes.len() < minimum {
        bytes.resize(minimum, 0);
    }
    bytes
}

#[cfg(test)]
#[path = "lighting_record_tests.rs"]
mod tests;
