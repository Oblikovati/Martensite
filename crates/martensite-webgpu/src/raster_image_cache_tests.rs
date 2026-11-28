use super::RasterImageCache;
use martensite_render_core::RasterImage;
use std::cell::Cell;

fn image(value: f32) -> RasterImage {
    RasterImage::new([2, 1], vec![[value; 4]; 2]).unwrap()
}

/// Returns the cached view and counts how many uploads the cache asked for.
fn view(cache: &mut RasterImageCache<u32>, image: &RasterImage, uploads: &Cell<u32>) -> u32 {
    cache.view(image, |_| {
        uploads.set(uploads.get() + 1);
        uploads.get()
    })
}

#[test]
fn shared_image_uploads_once() {
    let mut cache = RasterImageCache::default();
    let uploads = Cell::new(0);
    let atlas = image(0.5);
    let shared = atlas.clone();
    assert_eq!(view(&mut cache, &atlas, &uploads), 1);
    assert_eq!(view(&mut cache, &atlas, &uploads), 1);
    assert_eq!(view(&mut cache, &shared, &uploads), 1);
    assert_eq!(uploads.get(), 1);
}

#[test]
fn distinct_allocations_upload_separately_even_with_equal_texels() {
    let mut cache = RasterImageCache::default();
    let uploads = Cell::new(0);
    let (first, second) = (image(0.5), image(0.5));
    assert_eq!(view(&mut cache, &first, &uploads), 1);
    assert_eq!(view(&mut cache, &second, &uploads), 2);
    assert_eq!(cache.len(), 2);
}

#[test]
fn dropped_image_is_retired_and_never_matched() {
    let mut cache = RasterImageCache::default();
    let uploads = Cell::new(0);
    view(&mut cache, &image(0.25), &uploads);
    // The next image may reuse the freed address; it must still get its own upload.
    let next = image(0.75);
    assert_eq!(view(&mut cache, &next, &uploads), 2);
    assert_eq!(cache.len(), 1);
}
