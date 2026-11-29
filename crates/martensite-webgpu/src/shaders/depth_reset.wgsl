// Mid-pass depth clear for a layer with independent depth (Topmost, OSD) (#650).
// WebGPU cannot clear an attachment inside a render pass; this fullscreen triangle writes the
// clear depth 1.0 with an Always test and no color or stencil writes.

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(positions[vid], 1.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
