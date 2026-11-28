//! The Vulkan reference's lighting record for the WebGPU surface shader (#649, #650).
//!
//! Vulkan is the reference renderer. Its lit shaders read `RenderLighting::encode_into` as a
//! std430 storage buffer; the generated lighting modules (shaders/generated/lighting_*.wgsl)
//! declare the same layout with arrays bounded by the driver's light limit, so both backends
//! shade from identical bytes.
use martensite_render_core::{RenderError, RenderLighting};

/// Bytes of the record header: world and normal matrices, eye, ambient, eight material slots
/// and the settings word, before the light sources.
pub(crate) const LIGHTING_HEADER_BYTES: usize = 304;
/// Bytes of one light source record.
pub(crate) const LIGHT_SOURCE_BYTES: usize = 80;
/// The driver's light limit (`MaxNbLights`), which bounds the generated arrays.
pub(crate) const MAX_LIGHTS: usize = 8;
/// Bytes of the larger generated record: the PBR tail of five vec4 per light and two
/// sixteen-vec4 material records (the Phong form needs `MAX_LIGHTS * LIGHT_SOURCE_BYTES`).
pub(crate) const LIGHTING_RECORD_BYTES: usize = LIGHTING_HEADER_BYTES + (MAX_LIGHTS * 5 + 32) * 16;
const _: () =
    assert!(LIGHTING_RECORD_BYTES >= LIGHTING_HEADER_BYTES + MAX_LIGHTS * LIGHT_SOURCE_BYTES);

/// The record of `lighting` padded to the generated layout, or a zero record (no lights) for a
/// draw without lighting. Example: `let bytes = lighting_record_bytes(draw.lighting.as_ref())?;`.
pub(crate) fn lighting_record_bytes(
    lighting: Option<&RenderLighting>,
) -> Result<Vec<u8>, RenderError> {
    let mut bytes = Vec::with_capacity(LIGHTING_RECORD_BYTES);
    if let Some(lighting) = lighting {
        let lights = lighting.lights.source_count();
        if lights > MAX_LIGHTS {
            return Err(RenderError::rejected(
                format!("{lights} light sources"),
                "at most 8 light sources (the driver's MaxNbLights)",
            ));
        }
        lighting.encode_into(&mut bytes);
    }
    bytes.resize(bytes.len().max(LIGHTING_RECORD_BYTES), 0);
    Ok(bytes)
}

#[cfg(test)]
#[path = "lighting_record_tests.rs"]
mod tests;
