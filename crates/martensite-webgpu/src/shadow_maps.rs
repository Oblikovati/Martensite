//! Bind group 3 of the generated reference lighting: the frame's shadow maps (#650).
//!
//! Vulkan is the reference renderer. It does not rasterize shadow maps itself: render-core
//! renders one depth map per casting light (`RenderShadowMaps`) and the backend uploads the
//! texels as the layers of one R32F array image, sampled with the native depth-texture state
//! (nearest, clamped), and the `occShadowMapSizeBias` / `occShadowMapMatrices` storage block
//! (`ShadowMapContents` in martensite-vulkan). WebGPU uploads the same bytes, so both backends
//! compare against identical depths.
use std::any::Any;
use std::sync::{Arc, Weak};

use martensite_render_core::{
    RenderError, RenderShadowMapPass, RenderShadowMapResource, RenderShadowMaps,
};

use crate::lighting_record::MAX_LIGHTS;
use crate::realm::WebGpuRealm;

/// GPU-resident shadow-map bind group owned by WebGPU without host depth readback (#650).
pub(crate) struct WebGpuShadowMapResource {
    group: WebGpuRealm<wgpu::BindGroup>,
}

impl WebGpuShadowMapResource {
    pub(crate) fn new(group: wgpu::BindGroup) -> Self {
        Self {
            group: WebGpuRealm::new(group),
        }
    }

    pub(crate) fn bind_group(&self) -> Result<&wgpu::BindGroup, RenderError> {
        self.group.get("WebGpuShadowMapResource")
    }
}

impl RenderShadowMapResource for WebGpuShadowMapResource {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Bytes of the `ShadowMaps` block the generated lighting declares: `sizeBias` and one
/// light-space matrix per light the driver can shade (`MaxNbLights`).
pub(crate) const SHADOW_MAPS_BYTES: usize = 16 + MAX_LIGHTS * 64;

/// The texels (layer after layer) and the storage-block bytes of one set.
#[derive(Debug, PartialEq)]
pub(crate) struct ShadowMapContents {
    pub size: u32,
    pub layers: u32,
    pub texels: Vec<u8>,
    pub parameters: Vec<u8>,
}

impl ShadowMapContents {
    /// The contents of `maps`; without maps, one far-plane texel and a zero map count, which
    /// leaves every light unshadowed. Example: `ShadowMapContents::of(frame.shadow_maps.as_deref())?`.
    pub(crate) fn of(maps: Option<&RenderShadowMaps>) -> Result<Self, RenderError> {
        let Some(maps) = maps.filter(|maps| !maps.maps.is_empty()) else {
            return Ok(Self::empty());
        };
        if maps.maps.len() > MAX_LIGHTS {
            return Err(RenderError::rejected(
                format!("{} shadow maps", maps.maps.len()),
                "at most 8 shadow maps (the driver's MaxNbLights)",
            ));
        }
        Ok(Self {
            size: maps.resolution,
            layers: maps.maps.len() as u32,
            texels: shadow_texels(maps)?,
            parameters: shadow_parameters(maps),
        })
    }

    fn empty() -> Self {
        let mut parameters = vec![0; SHADOW_MAPS_BYTES];
        parameters[..4].copy_from_slice(&0f32.to_le_bytes());
        Self {
            size: 1,
            layers: 1,
            texels: 1f32.to_le_bytes().to_vec(),
            parameters,
        }
    }
}

fn shadow_texels(maps: &RenderShadowMaps) -> Result<Vec<u8>, RenderError> {
    let texel_count = maps.resolution as usize * maps.resolution as usize;
    let mut texels = Vec::with_capacity(texel_count * 4 * maps.maps.len());
    for map in &maps.maps {
        if map.depth.len() != texel_count {
            return Err(RenderError::rejected(
                format!("{} depth texels", map.depth.len()),
                format!("a shadow map of {texel_count} (resolution x resolution) depth texels")
                    .as_str(),
            ));
        }
        texels.extend(map.depth.iter().flat_map(|depth| depth.to_le_bytes()));
    }
    Ok(texels)
}

/// GlShaderManager::pushLightSourceState: `1 / size` of the maps, their bias and count, then the
/// light matrices, padded to the generated block's bound.
fn shadow_parameters(maps: &RenderShadowMaps) -> Vec<u8> {
    let header = [
        1. / maps.resolution as f32,
        maps.bias,
        maps.maps.len() as f32,
        0.,
    ];
    let matrices = maps.maps.iter().flat_map(|map| map.light_matrix);
    let mut parameters: Vec<u8> = header
        .into_iter()
        .chain(matrices)
        .flat_map(f32::to_le_bytes)
        .collect();
    parameters.resize(SHADOW_MAPS_BYTES, 0);
    parameters
}

/// The empty set and the group of the last frame's maps, kept while that frame's maps live, so
/// an unchanged scene uploads its maps once.
pub(crate) struct ShadowMapGroups {
    empty: wgpu::BindGroup,
    last: Option<(Weak<RenderShadowMaps>, wgpu::BindGroup)>,
}

impl ShadowMapGroups {
    /// The empty set on `layout`; example: `ShadowMapGroups::new(&device, &queue, &layout)`.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let empty = shadow_map_group(device, queue, layout, &ShadowMapContents::empty());
        Self { empty, last: None }
    }

    /// The group of `maps`, or the empty set for a frame without shadow maps.
    /// Example: `let shadows = groups.group(&device, &queue, &layout, frame.shadow_maps.as_ref())?;`.
    pub(crate) fn group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        maps: Option<&Arc<RenderShadowMaps>>,
    ) -> Result<wgpu::BindGroup, RenderError> {
        let Some(maps) = maps.filter(|maps| !maps.maps.is_empty()) else {
            return Ok(self.empty.clone());
        };
        if let Some(ref gpu) = maps.gpu_resource
            && let Some(webgpu) = gpu.0.as_any().downcast_ref::<WebGpuShadowMapResource>()
        {
            return Ok(webgpu.bind_group()?.clone());
        }
        // The weak reference keeps the allocation, so an equal pointer is the same maps.
        if let Some((source, group)) = &self.last
            && std::ptr::eq(source.as_ptr(), Arc::as_ptr(maps))
        {
            return Ok(group.clone());
        }
        let group = shadow_map_group(device, queue, layout, &ShadowMapContents::of(Some(maps))?);
        self.last = Some((Arc::downgrade(maps), group.clone()));
        Ok(group)
    }

    /// Empty shadow-map bind group (zero casters, far depth 1.0).
    pub(crate) fn empty_group(&self) -> wgpu::BindGroup {
        self.empty.clone()
    }
}

/// Build a bind group wrapping a GPU-rendered `R32Float` `2DArray` shadow-map texture (#650).
pub(crate) fn gpu_shadow_map_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    array_view: &wgpu::TextureView,
    resolution: u32,
    bias: f32,
    passes: &[RenderShadowMapPass],
) -> wgpu::BindGroup {
    let header = [1. / resolution as f32, bias, passes.len() as f32, 0.];
    let matrices = passes.iter().flat_map(|pass| pass.light_matrix);
    let mut parameters: Vec<u8> = header
        .into_iter()
        .chain(matrices)
        .flat_map(f32::to_le_bytes)
        .collect();
    parameters.resize(SHADOW_MAPS_BYTES, 0);
    let buffer = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("gpu-shadow-maps-params"),
            contents: &parameters,
            usage: wgpu::BufferUsages::STORAGE,
        },
    );
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("gpu-shadow-maps"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(array_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&depth_texture_sampler(device)),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: buffer.as_entire_binding(),
            },
        ],
    })
}

fn shadow_map_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    contents: &ShadowMapContents,
) -> wgpu::BindGroup {
    let view = shadow_map_view(device, queue, contents);
    let parameters = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("reference-shadow-maps"),
            contents: &contents.parameters,
            usage: wgpu::BufferUsages::STORAGE,
        },
    );
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("reference-shadow-maps"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&depth_texture_sampler(device)),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: parameters.as_entire_binding(),
            },
        ],
    })
}

fn shadow_map_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    contents: &ShadowMapContents,
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: contents.size,
        height: contents.size,
        depth_or_array_layers: contents.layers,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reference-shadow-maps"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
    });
    queue.write_texture(
        texture.as_image_copy(),
        &contents.texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(contents.size * 4),
            rows_per_image: Some(contents.size),
        },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// The native depth-texture sampler: Graphic3dTOTF_NEAREST, clamped (no repeat).
fn depth_texture_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("reference-shadow-maps"),
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        lod_max_clamp: 0.,
        ..Default::default()
    })
}

#[cfg(test)]
#[path = "shadow_maps_tests.rs"]
mod tests;
