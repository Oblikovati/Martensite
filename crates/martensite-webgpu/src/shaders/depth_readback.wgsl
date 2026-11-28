// Depth readback (#650): WebGPU cannot copy a Depth24PlusStencil8 attachment to a buffer, so
// this pass loads each depth texel (sample 0 of a multisampled target, as the Vulkan
// reference's SAMPLE_ZERO resolve) into an R32Float target that can be copied.
// The value is rounded to 24-bit unsigned normalized depth: the reference stores
// GL_DEPTH24_STENCIL8-equivalent depth and reads it back as bits / 0xffffff.

@group(0) @binding(0) var single_depth: texture_depth_2d;
@group(0) @binding(1) var multi_depth: texture_depth_multisampled_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn unorm24(depth: f32) -> vec4<f32> {
    let scale = 16777215.0;
    return vec4<f32>(round(clamp(depth, 0.0, 1.0) * scale) / scale, 0.0, 0.0, 1.0);
}

@fragment
fn fs_single(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return unorm24(textureLoad(single_depth, vec2<i32>(pixel.xy), 0));
}

@fragment
fn fs_single_flipped(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    // Bottom-up row order for GPU-resident shadow-map array layers (matching bottom_up_rows).
    let dims = textureDimensions(single_depth, 0);
    let coord = vec2<i32>(i32(pixel.x), i32(dims.y) - 1 - i32(pixel.y));
    return unorm24(textureLoad(single_depth, coord, 0));
}

@fragment
fn fs_multi(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    // Multisampled scenes render Y-flipped for mirrored sample parity, so flip back on readback.
    let dims = textureDimensions(multi_depth);
    let coord = vec2<i32>(i32(pixel.x), i32(dims.y) - 1 - i32(pixel.y));
    return unorm24(textureLoad(multi_depth, coord, 0));
}
