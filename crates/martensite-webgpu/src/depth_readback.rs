//! Depth plane of a WebGPU capture (#650).
//!
//! `FrameCapture::depth` carries window depth in `[0, 1]` as the Vulkan reference reads it back,
//! and render-core builds shadow maps from it. A `Depth24PlusStencil8` attachment cannot be copied
//! to a buffer in WebGPU, so a full-screen pass (shaders/depth_readback.wgsl) loads the depth into
//! an `R32Float` target, which is copied. The pass runs only when a caller reads the depth plane.
use martensite_render_core::RenderError;

/// The format the depth plane is copied through.
const DEPTH_PLANE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

/// The readback pipelines, for single-sampled (normal + bottom-up shadow layer) and multisampled depth targets.
#[derive(Clone)]
pub(crate) struct DepthReadbackPipelines {
    single: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    single_flipped: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    multi: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
}

impl DepthReadbackPipelines {
    /// Compile all depth readback pipelines; example: `DepthReadbackPipelines::new(&device)`.
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("depth_readback.wgsl"),
            source: wgpu::ShaderSource::Wgsl(crate::shaders::DEPTH_READBACK_WGSL.into()),
        });
        Self {
            single: readback_pipeline(device, &module, false, "fs_single"),
            single_flipped: readback_pipeline(device, &module, false, "fs_single_flipped"),
            multi: readback_pipeline(device, &module, true, "fs_multi"),
        }
    }

    /// Quantize a single-sampled depth attachment into an `R32Float` shadow-map layer (bottom-up).
    pub(crate) fn record_flipped_layer(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        depth_tex: &wgpu::Texture,
        target_layer: &wgpu::TextureView,
    ) {
        let (layout, pipeline) = &self.single_flipped;
        let depth = depth_tex.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow-depth-layer"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&depth),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("martensite-shadow-depth-layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_layer,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn readback_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    multisampled: bool,
    entry: &str,
) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("depth-readback-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: u32::from(multisampled),
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled,
            },
            count: None,
        }],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("depth-readback-layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("depth-readback-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(DEPTH_PLANE_FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    (layout, pipeline)
}

/// A frame's depth attachment and the pipelines that read it.
pub(crate) struct DepthPlaneSource {
    pub texture: wgpu::Texture,
    pub pipelines: DepthReadbackPipelines,
}

impl DepthPlaneSource {
    /// Record the readback pass and the copy into a new `MAP_READ` buffer, rows padded to
    /// `aligned_bytes_per_row`. Example: `let buffer = source.stage(&device, &mut encoder);`.
    pub(crate) fn stage(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let size = self.texture.size();
        let plane = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("martensite-depth-plane"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_PLANE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        self.record_pass(device, encoder, &plane.create_view(&Default::default()));
        copy_plane(device, encoder, &plane)
    }

    fn record_pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        let multisampled = self.texture.sample_count() > 1;
        let (layout, pipeline) = if multisampled {
            &self.pipelines.multi
        } else {
            &self.pipelines.single
        };
        let depth = self.texture.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("depth-readback"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: u32::from(multisampled),
                resource: wgpu::BindingResource::TextureView(&depth),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("martensite-depth-readback"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn copy_plane(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    plane: &wgpu::Texture,
) -> wgpu::Buffer {
    let size = plane.size();
    let row = crate::targets::aligned_bytes_per_row(size.width);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("martensite-depth-readback"),
        size: (u64::from(row) * u64::from(size.height)).max(4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        plane.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    buffer
}

/// The depth values of mapped rows, row-major from the top left like the color plane.
/// Example: `unpack_depth_rows(&mapped, [w, h], aligned_bytes_per_row(w))?`.
pub(crate) fn unpack_depth_rows(
    mapped: &[u8],
    extent: [u32; 2],
    padded_row: u32,
) -> Result<Vec<f32>, RenderError> {
    let width = extent[0] as usize;
    let rows = extent[1] as usize;
    let stride = padded_row as usize;
    if mapped.len() < stride * rows.saturating_sub(1) + width * 4 {
        return Err(RenderError::rejected(
            format!("{} mapped depth bytes", mapped.len()),
            "padded rows of width x height R32Float depth texels",
        ));
    }
    let mut depth = Vec::with_capacity(width * rows);
    for y in 0..rows {
        let row = &mapped[y * stride..y * stride + width * 4];
        depth.extend(
            row.as_chunks::<4>()
                .0
                .iter()
                .map(|texel| f32::from_le_bytes(*texel)),
        );
    }
    Ok(depth)
}

#[cfg(test)]
#[path = "depth_readback_tests.rs"]
mod tests;
