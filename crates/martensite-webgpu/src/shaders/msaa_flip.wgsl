// Bit-exact vertical flip of a resolved MSAA attachment (#650).
// WebGPU Core has no VK_EXT_sample_locations, so multisampled scenes render Y-flipped so hardware
// standard samples land at Vulkan's mirrored (x, 1 - y) positions, then flip back into color_tex.
@group(0) @binding(0) var resolved_tex: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let dims = textureDimensions(resolved_tex, 0);
    let coord = vec2<i32>(i32(pixel.x), i32(dims.y) - 1 - i32(pixel.y));
    return textureLoad(resolved_tex, coord, 0);
}
