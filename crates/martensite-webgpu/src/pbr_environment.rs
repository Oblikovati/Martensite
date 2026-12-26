//! The Vulkan reference's cleared OpenPBR environment for WebGPU (#650).
//!
//! Vulkan is the reference renderer. Without an environment cube map it binds
//! `PbrEnvironment::cleared`: the precomputed OpenPBR LUTs, a diffuse SH map whose constant
//! term is unit radiance, and a specular cube cleared to one on every level. This module builds
//! the same images and samplers for bind group 2 of the generated lighting.
use martensite_render_core::openpbr_luts::{
    DIELECTRIC_LUT_SIZE, GGX_LUT_SIZE, SHEEN_LUT_SIZE, THIN_FILM_LUT_SIZE, cached_openpbr_luts,
};

/// Unit radiance of the cleared environment (`submit_cleared` in the Vulkan backend).
const CLEARED_RADIANCE: [f32; 3] = [1., 1., 1.];
/// `PbrEnvSpecMapNbLevels` of the default environment size (`PbrEnvironmentSize::default`).
pub(crate) const DEFAULT_SPEC_LEVELS: u32 = 6;
/// Half-float one, the value of every cleared specular texel channel.
const HALF_ONE: [u8; 2] = 0x3C00_u16.to_le_bytes();
/// Zero texels large enough for every 1x1 placeholder texture (6 cube faces * 8 bytes = 48).
const ZERO_PLACEHOLDER_BYTES: [u8; 48] = [0; 48];

/// One environment image: view dimension, format, extent, level count and texel bytes.
struct EnvironmentImage {
    dimension: wgpu::TextureViewDimension,
    format: wgpu::TextureFormat,
    extent: wgpu::Extent3d,
    levels: u32,
    texel_bytes: u32,
}

/// The cleared environment group with `spec_levels` specular levels.
/// Example: `cleared_environment(&device, &queue, &layout, DEFAULT_SPEC_LEVELS)`.
pub(crate) fn cleared_environment(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    spec_levels: u32,
) -> wgpu::BindGroup {
    let views = cleared_views(device, queue, spec_levels);
    let samplers = environment_samplers(device, spec_levels);
    environment_bind_group(
        device,
        layout,
        "reference-lighting-cleared-env",
        &views,
        &samplers,
    )
}

/// Lightweight 1x1 group-2 bind group for non-OpenPBR draws (#675).
/// Example: `placeholder_environment(&device, &queue, &layout)`.
pub(crate) fn placeholder_environment(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::BindGroup {
    let views = placeholder_views(device, queue);
    let samplers = environment_samplers(device, 1);
    environment_bind_group(
        device,
        layout,
        "reference-lighting-placeholder-env",
        &views,
        &samplers,
    )
}

fn environment_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    views: &[wgpu::TextureView],
    samplers: &[wgpu::Sampler],
) -> wgpu::BindGroup {
    let mut entries = Vec::with_capacity(views.len() * 2);
    for (binding, (view, sampler)) in views.iter().zip(samplers).enumerate() {
        entries.push(wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: wgpu::BindingResource::TextureView(view),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: binding as u32 + 8,
            resource: wgpu::BindingResource::Sampler(sampler),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &entries,
    })
}

fn placeholder_views(device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<wgpu::TextureView> {
    placeholder_images()
        .iter()
        .map(|image| upload_image(device, queue, image, &ZERO_PLACEHOLDER_BYTES))
        .collect()
}

fn placeholder_images() -> [EnvironmentImage; 6] {
    [
        lut_2d(wgpu::TextureFormat::Rg16Float, 1, 1, 4),
        lut_2d(wgpu::TextureFormat::Rgba32Float, 1, 1, 16),
        specular_image(1),
        lut_3d(wgpu::TextureFormat::Rg16Float, 1, 4),
        lut_2d(wgpu::TextureFormat::R16Float, 1, 1, 2),
        lut_2d(wgpu::TextureFormat::Rgba16Float, 1, 1, 8),
    ]
}

fn cleared_views(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    spec_levels: u32,
) -> Vec<wgpu::TextureView> {
    let luts = cached_openpbr_luts();
    let specular = specular_image(spec_levels);
    let specular_bytes = cleared_specular_bytes(&specular);
    let sh = cleared_diffuse_sh(CLEARED_RADIANCE);
    let images: [(EnvironmentImage, &[u8]); 6] = [
        (
            lut_2d(
                wgpu::TextureFormat::Rg16Float,
                GGX_LUT_SIZE,
                GGX_LUT_SIZE,
                4,
            ),
            &luts.ggx_rg16f,
        ),
        (lut_2d(wgpu::TextureFormat::Rgba32Float, 9, 1, 16), &sh),
        (specular, &specular_bytes),
        (dielectric_lut(), &luts.dielectric_rg16f),
        (
            lut_2d(
                wgpu::TextureFormat::R16Float,
                SHEEN_LUT_SIZE,
                SHEEN_LUT_SIZE,
                2,
            ),
            &luts.sheen_r16f,
        ),
        (
            lut_2d(wgpu::TextureFormat::Rgba16Float, THIN_FILM_LUT_SIZE, 1, 8),
            &luts.thin_film_rgba16f,
        ),
    ];
    images
        .iter()
        .map(|(image, bytes)| upload_image(device, queue, image, bytes))
        .collect()
}

fn lut_2d(
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    texel_bytes: u32,
) -> EnvironmentImage {
    EnvironmentImage {
        dimension: wgpu::TextureViewDimension::D2,
        format,
        extent: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        levels: 1,
        texel_bytes,
    }
}

fn dielectric_lut() -> EnvironmentImage {
    lut_3d(wgpu::TextureFormat::Rg16Float, DIELECTRIC_LUT_SIZE, 4)
}

fn lut_3d(format: wgpu::TextureFormat, size: u32, texel_bytes: u32) -> EnvironmentImage {
    EnvironmentImage {
        dimension: wgpu::TextureViewDimension::D3,
        format,
        extent: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
        levels: 1,
        texel_bytes,
    }
}

/// The specular cube. The reference sizes it `2^PbrEnvPow2Size`; a cleared cube holds one
/// value on every texel, so its smallest size with `spec_levels` levels samples identically
/// (the shader reads only the level count) and saves the 12 MiB of a 512 cube.
fn specular_image(spec_levels: u32) -> EnvironmentImage {
    let levels = spec_levels.max(1);
    let size = 1 << (levels - 1);
    EnvironmentImage {
        dimension: wgpu::TextureViewDimension::Cube,
        format: wgpu::TextureFormat::Rgba16Float,
        extent: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        levels,
        texel_bytes: 8,
    }
}

/// Every level of the cleared specular cube, level after level, each with six faces of ones.
fn cleared_specular_bytes(image: &EnvironmentImage) -> Vec<u8> {
    let texels: u32 = (0..image.levels)
        .map(|level| level_extent(image, level))
        .map(|extent| extent.width * extent.height * extent.depth_or_array_layers)
        .sum();
    HALF_ONE.repeat(texels as usize * 4)
}

/// Diffuse SH map: constant term `color`, higher bands `(0, 0, 0, 1)` (the Vulkan
/// backend's `cleared_diffuse_sh`).
pub(crate) fn cleared_diffuse_sh(color: [f32; 3]) -> Vec<u8> {
    let first = [color[0], color[1], color[2], 1.];
    std::iter::once(first)
        .chain(std::iter::repeat_n([0., 0., 0., 1.], 8))
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect()
}

fn level_extent(image: &EnvironmentImage, level: u32) -> wgpu::Extent3d {
    image
        .extent
        .mip_level_size(level, texture_dimension(image.dimension))
}

fn texture_dimension(dimension: wgpu::TextureViewDimension) -> wgpu::TextureDimension {
    match dimension {
        wgpu::TextureViewDimension::D3 => wgpu::TextureDimension::D3,
        _ => wgpu::TextureDimension::D2,
    }
}

fn upload_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    image: &EnvironmentImage,
    bytes: &[u8],
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reference-lighting-env"),
        size: image.extent,
        mip_level_count: image.levels,
        sample_count: 1,
        dimension: texture_dimension(image.dimension),
        format: image.format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: Some(image.dimension),
    });
    let mut offset = 0;
    for level in 0..image.levels {
        offset += write_level(queue, &texture, image, level, &bytes[offset..]);
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(image.dimension),
        ..Default::default()
    })
}

/// Upload one level from the start of `bytes`; returns the bytes it consumed.
fn write_level(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    image: &EnvironmentImage,
    level: u32,
    bytes: &[u8],
) -> usize {
    let extent = level_extent(image, level);
    let row = extent.width * image.texel_bytes;
    let size = (row * extent.height * extent.depth_or_array_layers) as usize;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes[..size],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: Some(extent.height),
        },
        extent,
    );
    size
}

/// The reference samplers (`create_samplers`): clamp to edge everywhere; linear with nearest
/// mips and `max_lod` 0 for the LUTs, nearest for the SH map, trilinear over every specular level.
fn environment_samplers(device: &wgpu::Device, spec_levels: u32) -> Vec<wgpu::Sampler> {
    let linear = (
        wgpu::FilterMode::Linear,
        wgpu::MipmapFilterMode::Nearest,
        0.,
    );
    let nearest = (
        wgpu::FilterMode::Nearest,
        wgpu::MipmapFilterMode::Nearest,
        0.,
    );
    let trilinear = (
        wgpu::FilterMode::Linear,
        wgpu::MipmapFilterMode::Linear,
        spec_levels.saturating_sub(1) as f32,
    );
    [linear, nearest, trilinear, linear, linear, linear]
        .iter()
        .map(|(filter, mipmap, max_lod)| environment_sampler(device, *filter, *mipmap, *max_lod))
        .collect()
}

fn environment_sampler(
    device: &wgpu::Device,
    filter: wgpu::FilterMode,
    mipmap: wgpu::MipmapFilterMode,
    max_lod: f32,
) -> wgpu::Sampler {
    let clamp = wgpu::AddressMode::ClampToEdge;
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("reference-lighting-env"),
        address_mode_u: clamp,
        address_mode_v: clamp,
        address_mode_w: clamp,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: mipmap,
        lod_min_clamp: 0.,
        lod_max_clamp: max_lod,
        ..Default::default()
    })
}

#[cfg(test)]
#[path = "pbr_environment_tests.rs"]
mod tests;
