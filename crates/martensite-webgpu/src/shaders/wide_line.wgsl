// One-pixel CAD lines drawn as device lines, as the Vulkan reference draws them (#650).
// Wider lines are replayed one pixel at a time through shifted viewports (WideLineReplay).

override FLIP_Y: bool = false;

struct LineSegment {
    p0: vec4<f32>,
    p1: vec4<f32>,
    c0: vec4<f32>,
    c1: vec4<f32>,
};

struct LineUniforms {
    params: vec4<f32>,   // [viewport_w, viewport_h, width_px, 0]
    stipple: vec4<u32>,  // [pattern_u16, factor | axis << 16, 0, 0]
};

@group(0) @binding(0) var<uniform> line_u: LineUniforms;
@group(0) @binding(1) var<storage, read> segments: array<LineSegment>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) screen: vec2<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    let seg = segments[iid];
    let end = f32(vid & 1u);
    var out: VsOut;
    out.pos = mix(seg.p0, seg.p1, end);
    if FLIP_Y {
        out.pos.y = -out.pos.y;
    }
    out.color = mix(seg.c0, seg.c1, end);
    out.screen = (out.pos.xy / out.pos.w * 0.5 + 0.5) * line_u.params.xy;
    return out;
}

// line.frag: the stipple phase follows the dominant screen axis of the fragment, not a counter
// restarted at each segment; Y is the logical visual window row of the top-left convention.
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let x_major = abs(dpdx(in.screen.x)) - abs(dpdy(in.screen.y)) > 0.001;
    let pattern = line_u.stipple.x & 0xffffu;
    let height = line_u.params.y;
    let logical_y = select(in.pos.y, height - in.pos.y, FLIP_Y);
    var coordinate = height + (height % 2.0) - logical_y;
    let axis = line_u.stipple.y >> 16u;
    if axis == 1u || (axis == 0u && x_major) {
        coordinate = in.pos.x;
    }
    let factor = f32(line_u.stipple.y & 65535u);
    let bit = u32(floor(coordinate / factor + 0.5)) & 15u;
    if (pattern & (1u << bit)) == 0u {
        discard;
    }
    return in.color;
}
