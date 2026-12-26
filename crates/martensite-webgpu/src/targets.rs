//! Offscreen render targets, MSAA, WBOIT, and async/blocking host readback (#634).
use crate::context::WebGpuContext;
use crate::depth_readback::{DepthPlaneSource, unpack_depth_rows};
use crate::realm::WebGpuRealm;
use martensite_render_core::{CapturePlanes, FrameCapture, RenderDeferredFrame, RenderError};
use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Standard scene color format matching Martensite's sRGB color convention.
pub const SCENE_COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Standard depth-stencil format guaranteed in WebGPU Core.
pub const SCENE_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// WBOIT accumulation format guaranteed in WebGPU Core (`Rgba16Float`).
pub const OIT_ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// WBOIT revealage format guaranteed in WebGPU Core (`R16Float`).
pub const OIT_REVEAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// Offscreen GPU attachments allocated for a target extent and sample count.
pub(crate) struct WebGpuTargets {
    pub extent: [u32; 2],
    pub sample_count: u32,
    pub color_tex: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    pub msaa_color_view: Option<wgpu::TextureView>,
    pub msaa_resolve_tex: Option<wgpu::Texture>,
    pub msaa_resolve_view: Option<wgpu::TextureView>,
    pub depth_tex: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    pub oit_accum_view: wgpu::TextureView,
    pub oit_reveal_view: wgpu::TextureView,
    pub rt_accum_views: [wgpu::TextureView; 2],
}

impl WebGpuTargets {
    /// Allocate or recreate all offscreen render targets for `extent` and `sample_count` (1 or 4).
    pub fn new(device: &wgpu::Device, extent: [u32; 2], sample_count: u32) -> Self {
        let samples = if sample_count >= 4 { 4 } else { 1 };
        let size = wgpu::Extent3d {
            width: extent[0].max(1),
            height: extent[1].max(1),
            depth_or_array_layers: 1,
        };
        let color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("martensite-scene-color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
            texture_binding_view_dimension: None,
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let (msaa_color_view, msaa_resolve_tex, msaa_resolve_view) = if samples > 1 {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("martensite-scene-msaa-color"),
                size,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_COLOR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let resolve = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("martensite-scene-msaa-resolve"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_COLOR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
                texture_binding_view_dimension: None,
            });
            let resolve_view = resolve.create_view(&wgpu::TextureViewDescriptor::default());
            (
                Some(tex.create_view(&wgpu::TextureViewDescriptor::default())),
                Some(resolve),
                Some(resolve_view),
            )
        } else {
            (None, None, None)
        };

        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("martensite-scene-depth"),
            size,
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let oit_accum_tex = create_2d_target(
            device,
            "martensite-oit-accum",
            size,
            OIT_ACCUM_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let oit_accum_view = oit_accum_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let oit_reveal_tex = create_2d_target(
            device,
            "martensite-oit-reveal",
            size,
            OIT_REVEAL_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let oit_reveal_view = oit_reveal_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let rt_usage = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
        let rt0 = create_2d_target(
            device,
            "martensite-rt-accum-0",
            size,
            OIT_ACCUM_FORMAT,
            rt_usage,
        );
        let rt1 = create_2d_target(
            device,
            "martensite-rt-accum-1",
            size,
            OIT_ACCUM_FORMAT,
            rt_usage,
        );
        let rt_accum_views = [
            rt0.create_view(&wgpu::TextureViewDescriptor::default()),
            rt1.create_view(&wgpu::TextureViewDescriptor::default()),
        ];

        Self {
            extent,
            sample_count: samples,
            color_tex,
            color_view,
            msaa_color_view,
            msaa_resolve_tex,
            msaa_resolve_view,
            depth_tex,
            depth_view,
            oit_accum_view,
            oit_reveal_view,
            rt_accum_views,
        }
    }
}

fn create_2d_target(
    device: &wgpu::Device,
    label: &str,
    size: wgpu::Extent3d,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Compute WebGPU-aligned bytes per row (multiple of `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT = 256`).
pub fn aligned_bytes_per_row(width: u32) -> u32 {
    let unpadded = width.saturating_mul(4);
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}

/// Deferred WebGPU frame holding a staged `MAP_READ` copy of the rendered scene color attachment (#634).
pub struct WebGpuDeferredFrame {
    extent: [u32; 2],
    padded_bytes_per_row: u32,
    staging: WebGpuRealm<wgpu::Buffer>,
    depth: Option<WebGpuRealm<DepthPlaneSource>>,
}

/// In-flight async buffer mappings for color and optional depth readback (#650).
pub(crate) struct PendingReadback {
    color_future: MapFuture,
    depth: Option<(WebGpuRealm<wgpu::Buffer>, MapFuture)>,
}

impl PendingReadback {
    /// Await all mapped staging buffers to complete.
    pub(crate) async fn wait(
        self,
    ) -> (
        Result<(), wgpu::BufferAsyncError>,
        Option<(
            WebGpuRealm<wgpu::Buffer>,
            Result<(), wgpu::BufferAsyncError>,
        )>,
    ) {
        let color_res = self.color_future.await;
        let depth_res = match self.depth {
            Some((buf, fut)) => Some((buf, fut.await)),
            None => None,
        };
        (color_res, depth_res)
    }
}

impl WebGpuDeferredFrame {
    /// Allocate a `MAP_READ | COPY_DST` staging buffer and record `copy_texture_to_buffer`.
    pub(crate) fn stage_copy(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color_tex: &wgpu::Texture,
        depth: Option<DepthPlaneSource>,
        extent: [u32; 2],
    ) -> Self {
        let padded_bytes_per_row = aligned_bytes_per_row(extent[0]);
        let byte_size = u64::from(padded_bytes_per_row) * u64::from(extent[1]);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("martensite-readback-staging"),
            size: byte_size.max(4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(extent[1]),
                },
            },
            wgpu::Extent3d {
                width: extent[0],
                height: extent[1],
                depth_or_array_layers: 1,
            },
        );
        Self {
            extent,
            padded_bytes_per_row,
            staging: WebGpuRealm::new(buffer),
            depth: depth.map(WebGpuRealm::new),
        }
    }

    /// Initiate asynchronous buffer mapping without holding any external lock across `.await` (#634).
    pub(crate) fn begin_map_async(
        &self,
        ctx: &WebGpuContext,
        planes: CapturePlanes,
    ) -> Result<PendingReadback, RenderError> {
        let color_future = map_buffer_async(self.staging.get("WebGpuDeferredFrame")?);
        let depth = if planes == CapturePlanes::ColorAndDepth {
            if let Some(ref source) = self.depth {
                let dev = ctx.state()?;
                let mut encoder =
                    dev.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("martensite-depth-readback-encoder"),
                        });
                let depth_buf = source
                    .get("WebGpuDeferredFrame")?
                    .stage(&dev.device, &mut encoder);
                dev.queue.submit(std::iter::once(encoder.finish()));
                let depth_future = map_buffer_async(&depth_buf);
                Some((WebGpuRealm::new(depth_buf), depth_future))
            } else {
                None
            }
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dev = ctx.state()?;
            let _ = dev.device.poll(wgpu::PollType::wait_indefinitely());
        }
        Ok(PendingReadback {
            color_future,
            depth,
        })
    }

    /// Finish unpacking mapped RGBA8 pixels and optional depth once `PendingReadback` completes (#634, #650).
    pub(crate) fn finish_map_capture(
        &self,
        color_result: Result<(), wgpu::BufferAsyncError>,
        depth_result: Option<(
            WebGpuRealm<wgpu::Buffer>,
            Result<(), wgpu::BufferAsyncError>,
        )>,
    ) -> Result<FrameCapture, RenderError> {
        color_result.map_err(|err| {
            RenderError::rejected(
                format!("WebGPU buffer map_async failed ({err})"),
                "a mappable staging buffer",
            )
        })?;
        let buffer = self.staging.get("WebGpuDeferredFrame")?;
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().map_err(|err| {
            RenderError::rejected(
                format!("WebGPU buffer get_mapped_range failed ({err})"),
                "a mapped staging buffer slice",
            )
        })?;
        let rgba = unpack_rgba_rows(&mapped, self.extent, self.padded_bytes_per_row);
        drop(mapped);
        buffer.unmap();
        let depth = match depth_result {
            Some((depth_realm, res)) => {
                res.map_err(|err| {
                    RenderError::rejected(
                        format!("WebGPU depth buffer map_async failed ({err})"),
                        "a mappable depth staging buffer",
                    )
                })?;
                let depth_buf = depth_realm.get("WebGpuDeferredFrame")?;
                let depth_slice = depth_buf.slice(..);
                let depth_mapped = depth_slice.get_mapped_range().map_err(|err| {
                    RenderError::rejected(
                        format!("WebGPU depth buffer get_mapped_range failed ({err})"),
                        "a mapped depth staging buffer slice",
                    )
                })?;
                let values =
                    unpack_depth_rows(&depth_mapped, self.extent, self.padded_bytes_per_row)?;
                drop(depth_mapped);
                depth_buf.unmap();
                values
            }
            None => Vec::new(),
        };
        Ok(FrameCapture {
            width: self.extent[0],
            height: self.extent[1],
            rgba,
            depth,
        })
    }

    /// Asynchronously map the staged color and depth buffers and unpack pixels (#634, #650).
    ///
    /// Never blocks the browser event loop on `wasm32`.
    pub async fn read_capture_async(
        &self,
        ctx: &WebGpuContext,
    ) -> Result<FrameCapture, RenderError> {
        let pending = self.begin_map_async(ctx, CapturePlanes::ColorAndDepth)?;
        let (color_res, depth_res) = pending.wait().await;
        self.finish_map_capture(color_res, depth_res)
    }

    /// Synchronously map and unpack pixels on native desktop platforms (#634, #650).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_capture_blocking(
        &self,
        ctx: &WebGpuContext,
        planes: CapturePlanes,
    ) -> Result<FrameCapture, RenderError> {
        let pending = self.begin_map_async(ctx, planes)?;
        let (color_res, depth_res) = crate::realm::block_on(pending.wait());
        self.finish_map_capture(color_res, depth_res)
    }
}

fn map_buffer_async(buffer: &wgpu::Buffer) -> MapFuture {
    let state = Arc::new(Mutex::new(MapSignal::default()));
    let signal = Arc::clone(&state);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            if let Ok(mut guard) = signal.lock() {
                guard.result = Some(result);
                if let Some(waker) = guard.waker.take() {
                    waker.wake();
                }
            }
        });
    MapFuture { state }
}

impl RenderDeferredFrame for WebGpuDeferredFrame {
    fn logical_size(&self) -> [u32; 2] {
        self.extent
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Default)]
struct MapSignal {
    result: Option<Result<(), wgpu::BufferAsyncError>>,
    waker: Option<Waker>,
}

pub(crate) struct MapFuture {
    state: Arc<Mutex<MapSignal>>,
}

impl Future for MapFuture {
    type Output = Result<(), wgpu::BufferAsyncError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Ok(mut guard) = self.state.lock() else {
            return Poll::Ready(Err(wgpu::BufferAsyncError));
        };
        if let Some(res) = guard.result.take() {
            return Poll::Ready(res);
        }
        guard.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

fn unpack_rgba_rows(mapped: &[u8], extent: [u32; 2], padded_row: u32) -> Vec<u8> {
    let row_bytes = (extent[0] as usize) * 4;
    let stride = padded_row as usize;
    let mut out = Vec::with_capacity(row_bytes * extent[1] as usize);
    for y in 0..extent[1] as usize {
        let start = y * stride;
        out.extend_from_slice(&mapped[start..start + row_bytes]);
    }
    out
}
