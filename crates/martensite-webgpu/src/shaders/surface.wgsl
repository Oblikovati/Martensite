// Martensite WebGPU Core surface shader (#634, #650).
// Lit draws evaluate the Vulkan reference's lighting: this source is concatenated with a module
// generated from martensite-vulkan/shaders/lighting.frag (shaders/generated/lighting_*.wgsl),
// which declares the lighting record, the shadow maps, the OpenPBR resources, and
// martensiteLitColor. This file adds clipping chains, barycentric mesh edges and WBOIT output.

override SHADING_MODE: u32 = 0u; // 0 = Unlit, 1 = Phong family, 2 = OpenPBR v1.1
override USE_WBOIT: bool = false;
override FLIP_Y: bool = false;

// GpuDrawUniforms: mode_clip_flags = [shading_mode, clip_count, flags, 0],
// edge_alpha = [edge_width, alpha_cutoff, 0, 0].
struct DrawUniforms {
    clip_matrix: mat4x4<f32>,
    mode_clip_flags: vec4<u32>,
    edge_color: vec4<f32>,
    edge_alpha: vec4<f32>,
};

struct SurfaceClips {
    clip_planes: array<vec4<f32>, 8>,
    clip_chains: array<vec4<u32>, 2>,
};

@group(0) @binding(0) var<uniform> draw_u: DrawUniforms;
@group(0) @binding(1) var<uniform> clips_u: SurfaceClips;
@group(1) @binding(0) var surface_tex: texture_2d<f32>;
@group(1) @binding(1) var surface_sampler: sampler;

struct VsIn {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) normal_edge: vec4<f32>,
    @location(3) uv_bary: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) bary: vec3<f32>,
    @location(5) view_dir: vec3<f32>,
    @location(6) front_color: vec4<f32>,
    @location(7) back_color: vec4<f32>,
    @location(8) shadow0: vec4<f32>,
    @location(9) shadow1: vec4<f32>,
    @location(10) shadow2: vec4<f32>,
    @location(11) shadow3: vec4<f32>,
};

@vertex
fn vs_main(input: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = draw_u.clip_matrix * input.position;
    if FLIP_Y {
        out.clip_pos.y = -out.clip_pos.y;
    }
    // Unlit draws carry no world transform: they clip in the coordinates of their vertices.
    out.world_pos = input.position;
    out.color = input.color;
    if SHADING_MODE != 0u {
        reference_vertex(input, &out);
    }
    out.uv = input.uv_bary.xy;
    let b0 = input.uv_bary.z;
    let b1 = input.uv_bary.w;
    out.bary = vec3<f32>(b0, b1, max(0.0, 1.0 - b0 - b1));
    return out;
}

// lighting.vert: world position, normal and view direction, the first four shadow positions
// (writeShadowPositions), and Gouraud colors (settings.x == 1), which the reference lights
// without shadow maps; Gouraud draws bind an empty shadow-map set for the same result.
fn reference_vertex(input: VsIn, out: ptr<function, VsOut>) {
    let world = lighting.worldFromObject * input.position;
    (*out).world_pos = world;
    let normal = martensiteNormalize((lighting.normalFromObject * vec4<f32>(input.normal_edge.xyz, 0.0)).xyz);
    (*out).world_normal = normal;
    var view = lighting.eye.xyz;
    if lighting.eye.w != 0.0 {
        view = martensiteNormalize(lighting.eye.xyz - world.xyz);
    }
    (*out).view_dir = view;
    (*out).shadow0 = martensiteShadowPosition(0u, world);
    (*out).shadow1 = martensiteShadowPosition(1u, world);
    (*out).shadow2 = martensiteShadowPosition(2u, world);
    (*out).shadow3 = martensiteShadowPosition(3u, world);
    if lighting.settings.x == 1u {
        let none = vec4<f32>(0.0);
        let one = vec4<f32>(1.0);
        (*out).front_color = martensiteLitColor(normal, view, world, true, input.color, one, none, none, none, none);
        (*out).back_color = martensiteLitColor(normal, view, world, false, input.color, one, none, none, none, none);
    }
}

// lit_fragment.glsl + surface.frag: Gouraud modulates after vertex lighting; Phong and OpenPBR
// modulate inside martensiteLitColor before adding emission.
fn reference_fragment(in: VsOut, front: bool, facet: vec3<f32>, texel: vec4<f32>) -> vec4<f32> {
    if lighting.settings.x == 1u {
        return select(in.back_color, in.front_color, front) * texel;
    }
    var normal = martensiteNormalize(in.world_normal);
    if lighting.settings.x == 0u {
        // The reference flat program normalizes its derived normal twice.
        normal = martensiteNormalize(select(-facet, facet, front));
    }
    return martensiteLitColor(normal, martensiteNormalize(in.view_dir), in.world_pos, front, in.color,
        texel, in.shadow0, in.shadow1, in.shadow2, in.shadow3);
}

fn chain_id_at(idx: u32) -> u32 {
    let vec_i = idx / 4u;
    let comp = idx % 4u;
    let v = clips_u.clip_chains[vec_i];
    if comp == 0u { return v.x; }
    if comp == 1u { return v.y; }
    if comp == 2u { return v.z; }
    return v.w;
}

fn is_clipped(world_pos: vec3<f32>, clip_count: u32) -> bool {
    if clip_count == 0u {
        return false;
    }
    // Each distinct chain_id is an AND-chain (clipped only if every plane in the chain clips).
    // Across distinct chains, any clipped chain discards the fragment (OR of chains).
    var i: u32 = 0u;
    loop {
        if i >= clip_count {
            break;
        }
        let cid = chain_id_at(i);
        var chain_all_outside = true;
        var j = i;
        loop {
            if j >= clip_count || chain_id_at(j) != cid {
                break;
            }
            let eq = clips_u.clip_planes[j];
            if dot(eq.xyz, world_pos) + eq.w >= 0.0 {
                chain_all_outside = false;
            }
            j = j + 1u;
        }
        if chain_all_outside {
            return true;
        }
        i = j;
    }
    return false;
}

fn shade_fragment(in: VsOut, front_facing: bool) -> vec4<f32> {
    // Evaluate all implicit-derivative builtins in uniform control flow before any discard.
    let texel = textureSample(surface_tex, surface_sampler, in.uv);
    let fw = fwidth(in.bary);
    // The reference's facet normal under top-left logical coordinates: cross(dFdx, -dFdy),
    // inverted when FLIP_Y mirrors the MSAA attachment.
    let point = in.world_pos.xyz / in.world_pos.w;
    let dy = select(-dpdy(point), dpdy(point), FLIP_Y);
    let facet = martensiteNormalize(cross(dpdx(point), dy));
    if is_clipped(in.world_pos.xyz, draw_u.mode_clip_flags.y) {
        discard;
    }
    let flags = draw_u.mode_clip_flags.z;
    let surf_texel = select(vec4<f32>(1.0), texel, (flags & 1u) != 0u);
    var color = in.color * surf_texel;
    if SHADING_MODE != 0u {
        color = reference_fragment(in, front_facing, facet, surf_texel);
    }
    if (flags & 4u) != 0u && color.a < draw_u.edge_alpha.y {
        discard;
    }
    return with_mesh_edges(in, fw, flags, color);
}

fn with_mesh_edges(in: VsOut, fw: vec3<f32>, flags: u32, color: vec4<f32>) -> vec4<f32> {
    if (flags & 2u) == 0u {
        return color;
    }
    let edge_dist = min(min(in.bary.x / max(fw.x, 1e-5), in.bary.y / max(fw.y, 1e-5)), in.bary.z / max(fw.z, 1e-5));
    let factor = 1.0 - smoothstep(0.0, max(draw_u.edge_alpha.x, 1.0), edge_dist);
    return vec4<f32>(mix(color.rgb, draw_u.edge_color.rgb, factor * draw_u.edge_color.a), color.a);
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    return shade_fragment(in, front_facing);
}

struct OitOut {
    @location(0) accum: vec4<f32>,
    @location(1) reveal: vec4<f32>,
};

@fragment
fn fs_wboit(in: VsOut, @builtin(front_facing) front_facing: bool) -> OitOut {
    let color = shade_fragment(in, front_facing);
    let a = clamp(color.a, 0.0, 1.0);
    let z = clamp(in.clip_pos.z, 0.0, 1.0);
    let weight = clamp(a * max(1e-2, 3e3 * pow(1.0 - z, 3.0)), 1e-2, 3e3);
    var out: OitOut;
    out.accum = vec4<f32>(color.rgb * a, a) * weight;
    out.reveal = vec4<f32>(a, 0.0, 0.0, 1.0);
    return out;
}
