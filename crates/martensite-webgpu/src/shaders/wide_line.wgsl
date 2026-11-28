// One-pixel CAD lines drawn as device lines, as the Vulkan reference draws them (#650).
// Wider lines are replayed one pixel at a time through shifted viewports (WideLineReplay).

struct LineSegment {
    p0: vec4<f32>,
    p1: vec4<f32>,
    c0: vec4<f32>,
    c1: vec4<f32>,
};

struct LineUniforms {
    params: vec4<f32>,   // [viewport_w, viewport_h, width_px, stipple_factor]
    stipple: vec4<u32>,  // [pattern_u16, 0, 0, 0]
};

@group(0) @binding(0) var<uniform> line_u: LineUniforms;
@group(0) @binding(1) var<storage, read> segments: array<LineSegment>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) dist_px: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    let seg = segments[iid];
    let end = f32(vid & 1u);
    let vp = max(line_u.params.xy, vec2<f32>(1.0, 1.0));
    let s0 = seg.p0.xy / max(abs(seg.p0.w), 1e-6) * vp * 0.5;
    let s1 = seg.p1.xy / max(abs(seg.p1.w), 1e-6) * vp * 0.5;
    var out: VsOut;
    out.pos = mix(seg.p0, seg.p1, end);
    out.color = mix(seg.c0, seg.c1, end);
    out.dist_px = end * length(s1 - s0);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let pattern = line_u.stipple.x & 0xffffu;
    if pattern != 0xffffu {
        let factor = max(line_u.params.w, 1.0);
        let bit = u32(floor(in.dist_px / factor)) % 16u;
        if ((pattern >> bit) & 1u) == 0u {
            discard;
        }
    }
    return in.color;
}
