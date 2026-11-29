//! Raster images (glyph atlases, marker sprites) are immutable and shared through an `Arc`,
//! so each one is converted and uploaded once and its texture is reused while that `Arc` lives.
//! Uploading per draw call cost about 115 ms of every browser frame with 3D text in view.
use martensite_render_core::RasterImage;
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

/// Upper bound on retained texture bytes; past it the cache starts over from the next upload.
const MAX_RETAINED_BYTES: u64 = 64 << 20;

/// Texel allocation address and extent; a hit also requires the same live allocation.
type RasterImageKey = (usize, [u32; 2]);

struct UploadedRasterImage<V> {
    // Weak: the cache must not keep a dropped image's texels alive.
    source: Weak<Vec<[f32; 4]>>,
    view: V,
    bytes: u64,
}

/// Uploaded views of live raster images, generic over the view type so tests need no device.
pub(crate) struct RasterImageCache<V> {
    entries: BTreeMap<RasterImageKey, UploadedRasterImage<V>>,
    bytes: u64,
}

impl<V> Default for RasterImageCache<V> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            bytes: 0,
        }
    }
}

impl<V: Clone> RasterImageCache<V> {
    /// Return the uploaded view of `image`, calling `upload` only for an image not yet cached.
    /// Example: `cache.view(&style.image, |image| upload_raster_texels(device, queue, image))`.
    pub(crate) fn view(
        &mut self,
        image: &RasterImage,
        upload: impl FnOnce(&RasterImage) -> V,
    ) -> V {
        let key = (Arc::as_ptr(&image.pixels).addr(), image.extent());
        if let Some(view) = self.live_view(key, image) {
            return view;
        }
        let view = upload(image);
        self.insert(key, image, view.clone());
        view
    }

    /// Number of retained uploads; example: `assert_eq!(cache.len(), 1)`.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    fn live_view(&self, key: RasterImageKey, image: &RasterImage) -> Option<V> {
        let entry = self.entries.get(&key)?;
        let source = entry.source.upgrade()?;
        Arc::ptr_eq(&source, &image.pixels).then(|| entry.view.clone())
    }

    fn insert(&mut self, key: RasterImageKey, image: &RasterImage, view: V) {
        self.retire_dropped();
        let bytes = u64::from(image.extent()[0]) * u64::from(image.extent()[1]) * 4;
        if self.bytes.saturating_add(bytes) > MAX_RETAINED_BYTES {
            self.entries.clear();
            self.bytes = 0;
        }
        let entry = UploadedRasterImage {
            source: Arc::downgrade(&image.pixels),
            view,
            bytes,
        };
        if let Some(replaced) = self.entries.insert(key, entry) {
            self.bytes -= replaced.bytes;
        }
        self.bytes += bytes;
    }

    fn retire_dropped(&mut self) {
        let mut retired = 0;
        self.entries.retain(|_, entry| {
            let live = entry.source.strong_count() > 0;
            if !live {
                retired += entry.bytes;
            }
            live
        });
        self.bytes -= retired;
    }
}

#[cfg(test)]
#[path = "raster_image_cache_tests.rs"]
mod tests;
