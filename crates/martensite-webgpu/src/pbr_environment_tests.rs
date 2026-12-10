use super::{
    ZERO_PLACEHOLDER_BYTES, cleared_diffuse_sh, cleared_specular_bytes, placeholder_images,
    specular_image,
};

#[test]
fn placeholder_images_fit_zero_buffer_and_match_binding_dimensions() {
    let images = placeholder_images();
    let dims = images.each_ref().map(|img| img.dimension);
    assert_eq!(
        dims,
        [
            wgpu::TextureViewDimension::D2,
            wgpu::TextureViewDimension::D2,
            wgpu::TextureViewDimension::Cube,
            wgpu::TextureViewDimension::D3,
            wgpu::TextureViewDimension::D2,
            wgpu::TextureViewDimension::D2,
        ]
    );
    for image in &images {
        assert_eq!(image.levels, 1);
        let bytes = image.extent.width
            * image.extent.height
            * image.extent.depth_or_array_layers
            * image.texel_bytes;
        assert!((bytes as usize) <= ZERO_PLACEHOLDER_BYTES.len());
    }
}

#[test]
fn cleared_sh_keeps_only_the_constant_coefficient() {
    let bytes = cleared_diffuse_sh([1., 1., 1.]);
    let values: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect();
    assert_eq!(values.len(), 36);
    assert_eq!(&values[..4], &[1., 1., 1., 1.]);
    assert!(values[4..].chunks(4).all(|band| band == [0., 0., 0., 1.]));
}

#[test]
fn the_cleared_specular_cube_has_the_requested_levels_of_half_float_ones() {
    let image = specular_image(6);
    assert_eq!((image.levels, image.extent.width), (6, 32));
    let bytes = cleared_specular_bytes(&image);
    let texels: usize = (0..6).map(|level| (32usize >> level).pow(2) * 6).sum();
    assert_eq!(bytes.len(), texels * 8);
    assert!(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .all(|half| *half == [0x00, 0x3C])
    );
}
