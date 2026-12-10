//! Bind groups 2 and 3 of the generated reference lighting (shaders/generated/lighting_*.wgsl):
//! group 2 holds the OpenPBR LUTs and environment, group 3 the shadow maps (#650).
//!
//! Non-OpenPBR draws (unlit and Phong family) bind a 1x1 placeholder group 2 so pipeline creation
//! and UI/Phong startup do not eagerly precompute OpenPBR LUTs (#675); the first OpenPBR or custom
//! user-program draw lazily builds and caches `cleared_environment`.

use std::sync::OnceLock;

/// Layouts and default bind groups of the generated lighting's groups 2 and 3.
pub(crate) struct LightingBindings {
    pub env_layout: wgpu::BindGroupLayout,
    pub shadow_layout: wgpu::BindGroupLayout,
    placeholder_env: wgpu::BindGroup,
    cleared_env: OnceLock<wgpu::BindGroup>,
    pub shadow_maps: crate::shadow_maps::ShadowMapGroups,
}

impl LightingBindings {
    /// Create the layouts and default groups; example: `LightingBindings::new(&device, &queue)`.
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let env_layout = env_layout(device);
        let shadow_layout = shadow_layout(device);
        let placeholder_env =
            crate::pbr_environment::placeholder_environment(device, queue, &env_layout);
        let shadow_maps = crate::shadow_maps::ShadowMapGroups::new(device, queue, &shadow_layout);
        Self {
            env_layout,
            shadow_layout,
            placeholder_env,
            cleared_env: OnceLock::new(),
            shadow_maps,
        }
    }

    /// Return the group-2 environment bind group, lazily uploading OpenPBR LUTs on demand (#675).
    /// Example: `bindings.env_bind_group(&device, &queue, shading_mode == 2)`.
    pub(crate) fn env_bind_group(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        needs_openpbr: bool,
    ) -> &wgpu::BindGroup {
        if !needs_openpbr {
            return &self.placeholder_env;
        }
        self.cleared_env.get_or_init(|| {
            crate::pbr_environment::cleared_environment(
                device,
                queue,
                &self.env_layout,
                crate::pbr_environment::DEFAULT_SPEC_LEVELS,
            )
        })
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

#[cfg(test)]
mod tests {
    use super::LightingBindings;
    use crate::{WebGpuContext, WebGpuOptions, realm::block_on};

    #[test]
    fn openpbr_environment_is_deferred_until_requested() {
        let options = WebGpuOptions {
            validation: true,
            ..WebGpuOptions::default()
        };
        let ctx = block_on(WebGpuContext::new_async(options)).expect("WebGPU context");
        let state = ctx.state.get("lighting_bindings_test").expect("same realm");
        let bindings = LightingBindings::new(&state.device, &state.queue);
        assert!(bindings.cleared_env.get().is_none());
        let _placeholder = bindings.env_bind_group(&state.device, &state.queue, false);
        assert!(bindings.cleared_env.get().is_none());
        let _openpbr = bindings.env_bind_group(&state.device, &state.queue, true);
        assert!(bindings.cleared_env.get().is_some());
    }
}
