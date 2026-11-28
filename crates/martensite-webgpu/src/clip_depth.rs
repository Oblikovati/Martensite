//! Martensite projects clip space with OpenGL depth (-w..w). The Vulkan backend keeps that
//! range through `VK_EXT_depth_clip_control` (`negative_one_to_one`); WebGPU Core has no such
//! control and clips depth to 0..w, so without this remap every depth-tested draw was clipped
//! away in the browser while overlays at z = 0 still showed.
//!
//! `z' = (z + w) / 2` gives the window depth Vulkan derives from the same clip position,
//! `(z_ndc + 1) / 2`, and the same clip volume, so depth tests, depth bias and shadow lookups
//! match the Vulkan backend.

/// Rewrite a column-major OpenGL-depth clip matrix to WebGPU depth.
/// Example: `let clip = webgpu_clip_matrix(mat4_from_slice(draw.clip_transform));`.
pub(crate) fn webgpu_clip_matrix(gl_clip: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut clip = gl_clip;
    for column in &mut clip {
        column[2] = 0.5 * (column[2] + column[3]);
    }
    clip
}

#[cfg(test)]
#[path = "clip_depth_tests.rs"]
mod tests;
