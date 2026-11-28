//! Bind groups 2 and 3 of the generated reference lighting (shaders/generated/lighting_*.wgsl):
//! group 2 holds the OpenPBR LUTs and environment, group 3 the shadow maps (#650).
//!
//! The neutral groups bind zero-initialized 1x1 resources and a shadow-map set of count zero,
//! which the reference reads as "no shadow" (`lightShadow` returns 1.0).

/// Bytes of the reference's `ShadowMaps` block: `sizeBias` and eight light-space matrices.
pub(crate) const SHADOW_MAPS_BYTES: u64 = 16 + 8 * 64;

/// Layouts and neutral bind groups of the generated lighting's groups 2 and 3.
pub(crate) struct LightingBindings {
    pub env_layout: wgpu::BindGroupLayout,
    pub shadow_layout: wgpu::BindGroupLayout,
    pub neutral_env: wgpu::BindGroup,
    pub no_shadows: wgpu::BindGroup,
}

impl LightingBindings {
    /// Create the layouts and neutral groups; example: `LightingBindings::new(&device)`.
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let env_layout = env_layout(device);
        let shadow_layout = shadow_layout(device);
        let neutral_env = neutral_env(device, &env_layout);
        let no_shadows = no_shadows(device, &shadow_layout);
        Self {
            env_layout,
            shadow_layout,
            neutral_env,
            no_shadows,
        }
    }
}

/// The OpenPBR LUT and environment images (bindings 0..=5) and their samplers (8..=13).
/// The 9x1 spherical-harmonics image is RGBA32F, which WebGPU Core samples only unfiltered.
const ENV_IMAGES: [(wgpu::TextureViewDimension, wgpu::TextureFormat, bool); 6] = [
    (
        wgpu::TextureViewDimension::D2,
        wgpu::TextureFormat::Rg16Float,
        true,
    ),
    (
        wgpu::TextureViewDimension::D2,
        wgpu::TextureFormat::Rgba32Float,
        false,
    ),
    (
        wgpu::TextureViewDimension::Cube,
        wgpu::TextureFormat::Rgba16Float,
        true,
    ),
    (
        wgpu::TextureViewDimension::D3,
        wgpu::TextureFormat::Rg16Float,
        true,
    ),
    (
        wgpu::TextureViewDimension::D2,
        wgpu::TextureFormat::R16Float,
        true,
    ),
    (
        wgpu::TextureViewDimension::D2,
        wgpu::TextureFormat::Rgba16Float,
        true,
    ),
];

fn env_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let mut entries = Vec::new();
    for (binding, (dimension, _, filterable)) in ENV_IMAGES.iter().enumerate() {
        entries.push(image_entry(binding as u32, *dimension, *filterable));
        entries.push(sampler_entry(binding as u32 + 8, *filterable));
    }
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("reference-lighting-env-bgl"),
        entries: &entries,
    })
}

fn shadow_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("reference-shadow-maps-bgl"),
        entries: &[
            image_entry(0, wgpu::TextureViewDimension::D2Array, false),
            sampler_entry(1, false),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn image_entry(
    binding: u32,
    view_dimension: wgpu::TextureViewDimension,
    filterable: bool,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32, filtering: bool) -> wgpu::BindGroupLayoutEntry {
    let kind = if filtering {
        wgpu::SamplerBindingType::Filtering
    } else {
        wgpu::SamplerBindingType::NonFiltering
    };
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    }
}

fn neutral_view(
    device: &wgpu::Device,
    dimension: wgpu::TextureViewDimension,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let (texture_dimension, layers) = match dimension {
        wgpu::TextureViewDimension::D3 => (wgpu::TextureDimension::D3, 1),
        wgpu::TextureViewDimension::Cube => (wgpu::TextureDimension::D2, 6),
        _ => (wgpu::TextureDimension::D2, 1),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reference-lighting-neutral"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: texture_dimension,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(dimension),
        ..Default::default()
    })
}

fn sampler(device: &wgpu::Device, filtering: bool) -> wgpu::Sampler {
    let filter = if filtering {
        wgpu::FilterMode::Linear
    } else {
        wgpu::FilterMode::Nearest
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("reference-lighting-neutral"),
        mag_filter: filter,
        min_filter: filter,
        ..Default::default()
    })
}

fn neutral_env(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> wgpu::BindGroup {
    let views: Vec<_> = ENV_IMAGES
        .iter()
        .map(|(dimension, format, _)| neutral_view(device, *dimension, *format))
        .collect();
    let samplers: Vec<_> = ENV_IMAGES
        .iter()
        .map(|(_, _, filterable)| sampler(device, *filterable))
        .collect();
    let mut entries = Vec::new();
    for (binding, (view, sampler)) in views.iter().zip(&samplers).enumerate() {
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
        label: Some("reference-lighting-neutral-env"),
        layout,
        entries: &entries,
    })
}

fn no_shadows(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> wgpu::BindGroup {
    let view = neutral_view(
        device,
        wgpu::TextureViewDimension::D2Array,
        wgpu::TextureFormat::R32Float,
    );
    let sampler = sampler(device, false);
    let maps = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("reference-no-shadow-maps"),
        size: SHADOW_MAPS_BYTES,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("reference-no-shadows"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: maps.as_entire_binding(),
            },
        ],
    })
}
