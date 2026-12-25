//! Lazy WebGPU Core pipeline caches, bind-group layouts, and texture uploads (#634, #635).
use crate::depth_readback::DepthReadbackPipelines;
use crate::gpu_types::GpuSurfaceVertex;
use crate::lighting_bindings::LightingBindings;
use crate::raster_image_cache::RasterImageCache;
use crate::shaders;
use crate::targets::{OIT_ACCUM_FORMAT, OIT_REVEAL_FORMAT, SCENE_COLOR_FORMAT, SCENE_DEPTH_FORMAT};
use martensite_render_core::surface_texture::{
    SurfaceImageEncoding, SurfaceSamplerPolicy, SurfaceTextureImage,
};
use martensite_render_core::user_program::{UserProgramKey, WgslUserProgram};
use martensite_render_core::{RasterImage, RenderCappingPass, RenderError};
use martensite_tkservice::graphic3d::Graphic3dTypeOfTextureFilter;
use std::collections::BTreeMap;

/// Surface blend destination selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SurfaceBlendMode {
    Opaque,
    AlphaBlend,
    Wboit,
}

/// Cache key for unified `surface.wgsl` render pipelines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SurfacePipelineKey {
    pub shading_mode: u32,
    pub blend_mode: SurfaceBlendMode,
    pub cull_mode: u8, // 0=None, 1=Back, 2=Front
    pub sample_count: u32,
    pub depth_test: bool,
    pub depth_write: bool,
    pub capping: u8, // 0=None, 1=Mask, 2=Surface
    /// Polygon-offset `[units, factor]` as f32 bits, resolved per draw as the Vulkan reference does.
    pub depth_bias: [u32; 2],
}

/// Cache key for auxiliary pipelines (lines, points, grids, backgrounds, OIT, stereo, display).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct AuxKey {
    sample_count: u32,
    depth_test: bool,
    depth_write: bool,
    blend: bool,
}

/// Uploaded GPU texture view cached by resource identity + revision.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TextureCacheKey {
    id: Vec<u8>,
    revision: usize,
    extent: [u32; 2],
}

/// Owned `wgpu` shader modules, bind-group layouts, samplers, and lazy render pipelines.
pub(crate) struct WebGpuPipelines {
    surface_phong_module: wgpu::ShaderModule,
    surface_pbr_module: wgpu::ShaderModule,
    background_module: wgpu::ShaderModule,
    wide_line_module: wgpu::ShaderModule,
    point_sprite_module: wgpu::ShaderModule,
    oit_composite_module: wgpu::ShaderModule,
    grid_module: wgpu::ShaderModule,
    raytrace_display_module: wgpu::ShaderModule,
    stereo_subview_module: wgpu::ShaderModule,
    depth_reset_module: wgpu::ShaderModule,

    pub surface_uniform_bgl: wgpu::BindGroupLayout,
    pub surface_tex_bgl: wgpu::BindGroupLayout,
    pub background_bgl: wgpu::BindGroupLayout,
    pub wide_line_bgl: wgpu::BindGroupLayout,
    pub point_data_bgl: wgpu::BindGroupLayout,
    pub point_tex_bgl: wgpu::BindGroupLayout,
    pub oit_composite_bgl: wgpu::BindGroupLayout,
    pub grid_bgl: wgpu::BindGroupLayout,
    pub raytrace_display_bgl: wgpu::BindGroupLayout,
    pub stereo_subview_bgl: wgpu::BindGroupLayout,

    pub linear_sampler: wgpu::Sampler,
    pub nearest_sampler: wgpu::Sampler,
    linear_repeat_sampler: wgpu::Sampler,
    nearest_repeat_sampler: wgpu::Sampler,
    pub white_view: wgpu::TextureView,

    surface_pipelines: BTreeMap<SurfacePipelineKey, wgpu::RenderPipeline>,
    background_pipelines: BTreeMap<u32, wgpu::RenderPipeline>,
    wide_line_pipelines: BTreeMap<AuxKey, wgpu::RenderPipeline>,
    point_pipelines: BTreeMap<AuxKey, wgpu::RenderPipeline>,
    oit_composite_pipelines: BTreeMap<u32, wgpu::RenderPipeline>,
    grid_pipelines: BTreeMap<u32, wgpu::RenderPipeline>,
    raytrace_display_pipelines: BTreeMap<u32, wgpu::RenderPipeline>,
    stereo_subview_pipelines: BTreeMap<(u32, bool), wgpu::RenderPipeline>,
    depth_reset_pipelines: BTreeMap<u32, wgpu::RenderPipeline>,
    user_wgsl_pipelines: BTreeMap<(UserProgramKey, u32, bool), wgpu::RenderPipeline>,
    texture_cache: BTreeMap<TextureCacheKey, wgpu::TextureView>,
    raster_images: RasterImageCache<wgpu::TextureView>,
    /// Groups 2 and 3 of the generated reference lighting.
    pub lighting: LightingBindings,
    /// Single- and multi-sampled depth readback passes (#650).
    pub depth_readback: DepthReadbackPipelines,
    /// Bit-exact vertical flip pass for resolved MSAA attachments (#650).
    pub msaa_flip_bgl: wgpu::BindGroupLayout,
    pub msaa_flip_pipeline: wgpu::RenderPipeline,
}

impl WebGpuPipelines {
    /// Compile built-in WGSL shader modules and shared bind-group layouts on `device`.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let mk_shader = |label: &str, src: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let surface_phong_module = mk_shader(
            "surface.wgsl + lighting_phong.wgsl",
            &shaders::surface_source(shaders::LIGHTING_PHONG_WGSL),
        );
        let surface_pbr_module = mk_shader(
            "surface.wgsl + lighting_pbr.wgsl",
            &shaders::surface_source(shaders::LIGHTING_PBR_WGSL),
        );
        let background_module = mk_shader("background.wgsl", shaders::BACKGROUND_WGSL);
        let wide_line_module = mk_shader("wide_line.wgsl", shaders::WIDE_LINE_WGSL);
        let point_sprite_module = mk_shader("point_sprite.wgsl", shaders::POINT_SPRITE_WGSL);
        let oit_composite_module = mk_shader("oit_composite.wgsl", shaders::OIT_COMPOSITE_WGSL);
        let grid_module = mk_shader("grid.wgsl", shaders::GRID_WGSL);
        let raytrace_display_module =
            mk_shader("raytrace_display.wgsl", shaders::RAYTRACE_DISPLAY_WGSL);
        let stereo_subview_module = mk_shader("stereo_subview.wgsl", shaders::STEREO_SUBVIEW_WGSL);
        let depth_reset_module = mk_shader("depth_reset.wgsl", shaders::DEPTH_RESET_WGSL);
        let msaa_flip_module = mk_shader("msaa_flip.wgsl", shaders::MSAA_FLIP_WGSL);

        let surface_uniform_bgl =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("surface-uniform-bgl"),
                entries: &[
                    uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                    uniform_entry(1, wgpu::ShaderStages::VERTEX_FRAGMENT),
                    storage_ro_entry(2, wgpu::ShaderStages::VERTEX_FRAGMENT),
                ],
            });
        let surface_tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("surface-tex-bgl"),
            entries: &[
                tex2d_entry(0, wgpu::ShaderStages::FRAGMENT),
                sampler_entry(1, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let background_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("background-bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                tex2d_entry(1, wgpu::ShaderStages::FRAGMENT),
                sampler_entry(2, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let wide_line_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wide-line-bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                storage_ro_entry(1, wgpu::ShaderStages::VERTEX),
            ],
        });
        let point_data_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("point-data-bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                storage_ro_entry(1, wgpu::ShaderStages::VERTEX),
            ],
        });
        let point_tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("point-tex-bgl"),
            entries: &[
                tex2d_entry(0, wgpu::ShaderStages::FRAGMENT),
                sampler_entry(1, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let oit_composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("oit-composite-bgl"),
            entries: &[
                nonfilter_tex2d_entry(0, wgpu::ShaderStages::FRAGMENT),
                nonfilter_tex2d_entry(1, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let grid_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grid-bgl"),
            entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let raytrace_display_bgl =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("raytrace-display-bgl"),
                entries: &[nonfilter_tex2d_entry(0, wgpu::ShaderStages::FRAGMENT)],
            });
        let stereo_subview_bgl =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("stereo-subview-bgl"),
                entries: &[
                    uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                    tex2d_entry(1, wgpu::ShaderStages::FRAGMENT),
                    tex2d_entry(2, wgpu::ShaderStages::FRAGMENT),
                    sampler_entry(3, wgpu::ShaderStages::FRAGMENT),
                ],
            });
        let msaa_flip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("msaa-flip-bgl"),
            entries: &[nonfilter_tex2d_entry(0, wgpu::ShaderStages::FRAGMENT)],
        });
        let msaa_flip_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("msaa-flip-layout"),
            bind_group_layouts: &[Some(&msaa_flip_bgl)],
            immediate_size: 0,
        });
        let msaa_flip_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("msaa-flip-pipeline"),
            layout: Some(&msaa_flip_layout),
            vertex: wgpu::VertexState {
                module: &msaa_flip_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &msaa_flip_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            multiview_mask: None,
            cache: None,
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("martensite-linear-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("martensite-nearest-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let linear_repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("martensite-linear-repeat-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let nearest_repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("martensite-nearest-repeat-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let white_view = upload_rgba8_texture(
            device,
            queue,
            "martensite-white-1x1",
            [1, 1],
            &[255, 255, 255, 255],
        );

        Self {
            surface_phong_module,
            surface_pbr_module,
            lighting: LightingBindings::new(device, queue),
            depth_readback: DepthReadbackPipelines::new(device),
            msaa_flip_bgl,
            msaa_flip_pipeline,
            background_module,
            wide_line_module,
            point_sprite_module,
            oit_composite_module,
            grid_module,
            raytrace_display_module,
            stereo_subview_module,
            depth_reset_module,
            surface_uniform_bgl,
            surface_tex_bgl,
            background_bgl,
            wide_line_bgl,
            point_data_bgl,
            point_tex_bgl,
            oit_composite_bgl,
            grid_bgl,
            raytrace_display_bgl,
            stereo_subview_bgl,
            linear_sampler,
            nearest_sampler,
            linear_repeat_sampler,
            nearest_repeat_sampler,
            white_view,
            surface_pipelines: BTreeMap::new(),
            background_pipelines: BTreeMap::new(),
            wide_line_pipelines: BTreeMap::new(),
            point_pipelines: BTreeMap::new(),
            oit_composite_pipelines: BTreeMap::new(),
            grid_pipelines: BTreeMap::new(),
            raytrace_display_pipelines: BTreeMap::new(),
            stereo_subview_pipelines: BTreeMap::new(),
            depth_reset_pipelines: BTreeMap::new(),
            user_wgsl_pipelines: BTreeMap::new(),
            texture_cache: BTreeMap::new(),
            raster_images: RasterImageCache::default(),
        }
    }

    /// Get or lazily compile a `surface.wgsl` pipeline specialized for `key`.
    pub fn surface_pipeline(
        &mut self,
        device: &wgpu::Device,
        key: SurfacePipelineKey,
    ) -> &wgpu::RenderPipeline {
        let surface_uniform_bgl = &self.surface_uniform_bgl;
        let surface_tex_bgl = &self.surface_tex_bgl;
        let lighting = &self.lighting;
        let surface_pbr_module = &self.surface_pbr_module;
        let surface_phong_module = &self.surface_phong_module;
        self.surface_pipelines.entry(key).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("surface-layout"),
                bind_group_layouts: &[
                    Some(surface_uniform_bgl),
                    Some(surface_tex_bgl),
                    Some(&lighting.env_layout),
                    Some(&lighting.shadow_layout),
                ],
                immediate_size: 0,
            });
            // OpenPBR draws (shading mode 2) evaluate the generated PBR module.
            let module = if key.shading_mode == 2 {
                surface_pbr_module
            } else {
                surface_phong_module
            };
            build_surface_pipeline(device, &layout, module, key)
        })
    }

    /// Get or lazily compile the background pipeline for `sample_count`.
    pub fn background_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
    ) -> &wgpu::RenderPipeline {
        self.background_pipelines
            .entry(sample_count)
            .or_insert_with(|| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("background-layout"),
                    bind_group_layouts: &[Some(&self.background_bgl)],
                    immediate_size: 0,
                });
                build_fullscreen_pipeline(
                    device,
                    &layout,
                    &self.background_module,
                    "background",
                    sample_count,
                    None,
                    true,
                    sample_count > 1,
                )
            })
    }

    /// Get or lazily compile the instanced wide/stippled line pipeline.
    pub fn wide_line_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
        depth_test: bool,
        depth_write: bool,
        blend: bool,
    ) -> &wgpu::RenderPipeline {
        let key = AuxKey {
            sample_count,
            depth_test,
            depth_write,
            blend,
        };
        self.wide_line_pipelines.entry(key).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("wide-line-layout"),
                bind_group_layouts: &[Some(&self.wide_line_bgl)],
                immediate_size: 0,
            });
            let flip_constants = [("FLIP_Y", if sample_count > 1 { 1.0 } else { 0.0 })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("wide-line-pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.wide_line_module,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &flip_constants,
                        ..Default::default()
                    },
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    ..Default::default()
                },
                depth_stencil: Some(scene_depth_stencil(
                    depth_test,
                    depth_write,
                    RenderCappingPass::None,
                )),
                multisample: multisample_state(sample_count),
                fragment: Some(wgpu::FragmentState {
                    module: &self.wide_line_module,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &flip_constants,
                        ..Default::default()
                    },
                    targets: &[Some(color_target(blend))],
                }),
                multiview_mask: None,
                cache: None,
            })
        })
    }

    /// Get or lazily compile the mid-pass depth clear for an independent-depth layer.
    pub fn depth_reset_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
    ) -> &wgpu::RenderPipeline {
        self.depth_reset_pipelines
            .entry(sample_count)
            .or_insert_with(|| {
                build_depth_reset_pipeline(device, &self.depth_reset_module, sample_count)
            })
    }

    /// Get or lazily compile the instanced point/marker sprite pipeline.
    pub fn point_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
        depth_test: bool,
        depth_write: bool,
        blend: bool,
    ) -> &wgpu::RenderPipeline {
        let key = AuxKey {
            sample_count,
            depth_test,
            depth_write,
            blend,
        };
        self.point_pipelines.entry(key).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("point-sprite-layout"),
                bind_group_layouts: &[Some(&self.point_data_bgl), Some(&self.point_tex_bgl)],
                immediate_size: 0,
            });
            let flip_constants = [("FLIP_Y", if sample_count > 1 { 1.0 } else { 0.0 })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("point-sprite-pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.point_sprite_module,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &flip_constants,
                        ..Default::default()
                    },
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(scene_depth_stencil(
                    depth_test,
                    depth_write,
                    RenderCappingPass::None,
                )),
                multisample: multisample_state(sample_count),
                fragment: Some(wgpu::FragmentState {
                    module: &self.point_sprite_module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(color_target(blend))],
                }),
                multiview_mask: None,
                cache: None,
            })
        })
    }

    /// Get or lazily compile the WBOIT composite pipeline for `sample_count`.
    pub fn oit_composite_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
    ) -> &wgpu::RenderPipeline {
        self.oit_composite_pipelines
            .entry(sample_count)
            .or_insert_with(|| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("oit-composite-layout"),
                    bind_group_layouts: &[Some(&self.oit_composite_bgl)],
                    immediate_size: 0,
                });
                build_fullscreen_pipeline(
                    device,
                    &layout,
                    &self.oit_composite_module,
                    "oit-composite",
                    sample_count,
                    Some(wgpu::BlendState::ALPHA_BLENDING),
                    false,
                    false,
                )
            })
    }

    /// Get or lazily compile the procedural `RenderShaderGrid` pipeline.
    pub fn grid_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
    ) -> &wgpu::RenderPipeline {
        self.grid_pipelines.entry(sample_count).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("grid-layout"),
                bind_group_layouts: &[Some(&self.grid_bgl)],
                immediate_size: 0,
            });
            build_fullscreen_pipeline(
                device,
                &layout,
                &self.grid_module,
                "grid",
                sample_count,
                Some(wgpu::BlendState::ALPHA_BLENDING),
                true,
                sample_count > 1,
            )
        })
    }

    /// Get or lazily compile the compute raytrace `Rgba16Float` display pipeline.
    pub fn raytrace_display_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
    ) -> &wgpu::RenderPipeline {
        self.raytrace_display_pipelines
            .entry(sample_count)
            .or_insert_with(|| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("raytrace-display-layout"),
                    bind_group_layouts: &[Some(&self.raytrace_display_bgl)],
                    immediate_size: 0,
                });
                build_fullscreen_pipeline(
                    device,
                    &layout,
                    &self.raytrace_display_module,
                    "raytrace-display",
                    sample_count,
                    None,
                    true,
                    false,
                )
            })
    }

    /// Get or lazily compile the stereo pair / subview blit pipeline.
    pub fn stereo_subview_pipeline(
        &mut self,
        device: &wgpu::Device,
        sample_count: u32,
        has_depth_attachment: bool,
    ) -> &wgpu::RenderPipeline {
        self.stereo_subview_pipelines
            .entry((sample_count, has_depth_attachment))
            .or_insert_with(|| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("stereo-subview-layout"),
                    bind_group_layouts: &[Some(&self.stereo_subview_bgl)],
                    immediate_size: 0,
                });
                build_fullscreen_pipeline(
                    device,
                    &layout,
                    &self.stereo_subview_module,
                    "stereo-subview",
                    sample_count,
                    None,
                    has_depth_attachment,
                    false,
                )
            })
    }

    /// Compile and cache a WGSL user shader program pipeline (#635).
    pub fn user_wgsl_pipeline(
        &mut self,
        device: &wgpu::Device,
        key: UserProgramKey,
        wgsl: &WgslUserProgram,
        sample_count: u32,
        depth_test: bool,
    ) -> Result<&wgpu::RenderPipeline, RenderError> {
        let cache_key = (key, sample_count, depth_test);
        let surface_uniform_bgl = &self.surface_uniform_bgl;
        let surface_tex_bgl = &self.surface_tex_bgl;
        Ok(self
            .user_wgsl_pipelines
            .entry(cache_key)
            .or_insert_with(|| {
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("user-wgsl-program"),
                    source: wgpu::ShaderSource::Wgsl(wgsl.source.as_ref().into()),
                });
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("user-wgsl-layout"),
                    bind_group_layouts: &[Some(surface_uniform_bgl), Some(surface_tex_bgl)],
                    immediate_size: 0,
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("user-wgsl-pipeline"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some(wgsl.vertex_entry.as_ref()),
                        compilation_options: Default::default(),
                        buffers: &[Some(surface_vertex_layout())],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(scene_depth_stencil(
                        depth_test,
                        depth_test,
                        RenderCappingPass::None,
                    )),
                    multisample: multisample_state(sample_count),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(wgsl.fragment_entry.as_ref()),
                        compilation_options: Default::default(),
                        targets: &[Some(color_target(false))],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            }))
    }

    /// Select a cached surface sampler matching `policy` (`repeat` and `filter`).
    pub fn surface_sampler(&self, policy: &SurfaceSamplerPolicy) -> &wgpu::Sampler {
        let nearest = matches!(policy.filter, Graphic3dTypeOfTextureFilter::Nearest);
        match (policy.repeat, nearest) {
            (false, false) => &self.linear_sampler,
            (false, true) => &self.nearest_sampler,
            (true, false) => &self.linear_repeat_sampler,
            (true, true) => &self.nearest_repeat_sampler,
        }
    }

    /// Upload or reuse a cached `SurfaceTextureImage` as an RGBA8 texture view.
    pub fn upload_surface_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &SurfaceTextureImage,
    ) -> wgpu::TextureView {
        let key = TextureCacheKey {
            id: image.id.clone(),
            revision: image.revision,
            extent: image.extent,
        };
        self.texture_cache
            .entry(key)
            .or_insert_with(|| {
                let rgba = convert_surface_image_to_rgba8(image);
                let format = match image.encoding {
                    SurfaceImageEncoding::Srgb8 => wgpu::TextureFormat::Rgba8UnormSrgb,
                    _ => wgpu::TextureFormat::Rgba8Unorm,
                };
                upload_rgba8_texture_format(
                    device,
                    queue,
                    "surface-texture",
                    image.extent,
                    format,
                    &rgba,
                )
            })
            .clone()
    }

    /// The RGBA8 texture view of a `RasterImage` (text glyph atlas or marker sprite), uploaded
    /// on its first use and reused while the image's texels are shared.
    pub fn upload_raster_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &RasterImage,
    ) -> wgpu::TextureView {
        self.raster_images
            .view(image, |image| upload_raster_texels(device, queue, image))
    }
}

fn upload_raster_texels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    image: &RasterImage,
) -> wgpu::TextureView {
    let mut rgba = Vec::with_capacity(image.pixels().len() * 4);
    for px in image.pixels() {
        for c in px {
            rgba.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    upload_rgba8_texture(device, queue, "raster-image", image.extent, &rgba)
}

pub(crate) fn upload_rgba8_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    extent: [u32; 2],
    rgba: &[u8],
) -> wgpu::TextureView {
    upload_rgba8_texture_format(
        device,
        queue,
        label,
        extent,
        wgpu::TextureFormat::Rgba8Unorm,
        rgba,
    )
}

fn upload_rgba8_texture_format(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    extent: [u32; 2],
    format: wgpu::TextureFormat,
    rgba: &[u8],
) -> wgpu::TextureView {
    let w = extent[0].max(1);
    let h = extent[1].max(1);
    let expected = (w as usize) * (h as usize) * 4;
    let data = if rgba.len() >= expected {
        &rgba[..expected]
    } else {
        &[255u8; 4]
    };
    let (tw, th) = if rgba.len() >= expected {
        (w, h)
    } else {
        (1, 1)
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: tw,
            height: th,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(tw * 4),
            rows_per_image: Some(th),
        },
        wgpu::Extent3d {
            width: tw,
            height: th,
            depth_or_array_layers: 1,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn convert_surface_image_to_rgba8(image: &SurfaceTextureImage) -> std::borrow::Cow<'_, [u8]> {
    let px_count = (image.extent[0] as usize) * (image.extent[1] as usize);
    if image.alpha_only && image.bytes.len() >= px_count {
        let mut out = Vec::with_capacity(px_count * 4);
        for &a in &image.bytes[..px_count] {
            out.extend_from_slice(&[255, 255, 255, a]);
        }
        return std::borrow::Cow::Owned(out);
    }
    if matches!(
        image.encoding,
        SurfaceImageEncoding::Srgb8 | SurfaceImageEncoding::Linear8
    ) && image.bytes.len() >= px_count * 4
    {
        return std::borrow::Cow::Borrowed(&image.bytes[..px_count * 4]);
    }
    std::borrow::Cow::Owned(vec![255u8; px_count.max(1) * 4])
}

fn surface_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuSurfaceVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 32,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 48,
                shader_location: 3,
            },
        ],
    }
}

fn build_surface_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    key: SurfacePipelineKey,
) -> wgpu::RenderPipeline {
    let cull_mode = match key.cull_mode {
        1 => Some(wgpu::Face::Back),
        2 => Some(wgpu::Face::Front),
        _ => None,
    };
    let capping = match key.capping {
        1 => RenderCappingPass::MaskStart,
        2 => RenderCappingPass::Surface,
        _ => RenderCappingPass::None,
    };
    let is_wboit = key.blend_mode == SurfaceBlendMode::Wboit;
    let samples = if is_wboit { 1 } else { key.sample_count };
    let flip_y = samples > 1;
    let constants = [
        ("SHADING_MODE", f64::from(key.shading_mode)),
        ("USE_WBOIT", if is_wboit { 1.0 } else { 0.0 }),
        ("FLIP_Y", if flip_y { 1.0 } else { 0.0 }),
    ];
    let wboit_targets = [
        Some(wgpu::ColorTargetState {
            format: OIT_ACCUM_FORMAT,
            blend: Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            }),
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: OIT_REVEAL_FORMAT,
            blend: Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::OneMinusSrc,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            }),
            write_mask: wgpu::ColorWrites::RED,
        }),
    ];
    let single_target = [Some(wgpu::ColorTargetState {
        format: SCENE_COLOR_FORMAT,
        blend: (key.blend_mode == SurfaceBlendMode::AlphaBlend)
            .then_some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: if capping.is_mask() {
            wgpu::ColorWrites::empty()
        } else {
            wgpu::ColorWrites::ALL
        },
    })];
    let targets: &[Option<wgpu::ColorTargetState>] = if is_wboit {
        &wboit_targets
    } else {
        &single_target
    };
    let entry_point = if is_wboit { "fs_wboit" } else { "fs_main" };
    let depth_stencil = if is_wboit {
        None
    } else {
        let mut state = scene_depth_stencil(key.depth_test, key.depth_write, capping);
        state.bias = polygon_offset_bias(key.depth_bias);
        Some(state)
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
            buffers: &[Some(surface_vertex_layout())],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode,
            front_face: if flip_y {
                wgpu::FrontFace::Cw
            } else {
                wgpu::FrontFace::Ccw
            },
            ..Default::default()
        },
        depth_stencil,
        multisample: multisample_state(samples),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry_point),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_fullscreen_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    label: &str,
    sample_count: u32,
    blend: Option<wgpu::BlendState>,
    has_depth_attachment: bool,
    flip_y: bool,
) -> wgpu::RenderPipeline {
    let flip_constants = [("FLIP_Y", 1.0)];
    let vertex_constants: &[(&str, f64)] = if flip_y { &flip_constants } else { &[] };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: vertex_constants,
                ..Default::default()
            },
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: has_depth_attachment.then(|| wgpu::DepthStencilState {
            format: SCENE_DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: multisample_state(sample_count),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: SCENE_COLOR_FORMAT,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The reference records `vkCmdSetDepthBias(units, 0, factor)` (HardwareFormatV1). WebGPU's
/// constant term is an integer count of the same format-dependent units; the polygon offsets
/// Martensite emits are whole units, so rounding keeps them exact.
fn polygon_offset_bias([units, factor]: [u32; 2]) -> wgpu::DepthBiasState {
    wgpu::DepthBiasState {
        constant: f32::from_bits(units).round() as i32,
        slope_scale: f32::from_bits(factor),
        clamp: 0.0,
    }
}

fn build_depth_reset_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    sample_count: u32,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("depth-reset-layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("depth-reset-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: SCENE_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            // Masks of zero leave the stencil plane, like a depth-only clear.
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: multisample_state(sample_count),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: SCENE_COLOR_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn scene_depth_stencil(
    depth_test: bool,
    depth_write: bool,
    capping: RenderCappingPass,
) -> wgpu::DepthStencilState {
    let stencil = match capping {
        RenderCappingPass::MaskStart | RenderCappingPass::MaskContinue => wgpu::StencilState {
            front: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Always,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Invert,
            },
            back: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Always,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Invert,
            },
            read_mask: 0x01,
            write_mask: 0x01,
        },
        RenderCappingPass::Surface => wgpu::StencilState {
            front: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::NotEqual,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Keep,
            },
            back: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::NotEqual,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Keep,
            },
            read_mask: 0x01,
            write_mask: 0x00,
        },
        RenderCappingPass::None => wgpu::StencilState::default(),
    };
    wgpu::DepthStencilState {
        format: SCENE_DEPTH_FORMAT,
        depth_write_enabled: Some(if capping.is_mask() {
            false
        } else {
            depth_write
        }),
        depth_compare: Some(if capping.is_mask() || !depth_test {
            wgpu::CompareFunction::Always
        } else {
            wgpu::CompareFunction::LessEqual
        }),
        stencil,
        bias: wgpu::DepthBiasState::default(),
    }
}

fn color_target(blend: bool) -> wgpu::ColorTargetState {
    wgpu::ColorTargetState {
        format: SCENE_COLOR_FORMAT,
        blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    }
}

fn multisample_state(sample_count: u32) -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: if sample_count >= 4 { 4 } else { 1 },
        mask: !0,
        alpha_to_coverage_enabled: false,
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_ro_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn tex2d_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn nonfilter_tex2d_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
