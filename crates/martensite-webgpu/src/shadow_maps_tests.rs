use super::{SHADOW_MAPS_BYTES, ShadowMapContents};
use martensite_render_core::{RenderShadowMap, RenderShadowMaps};
use martensite_tkernel::standard::Handle;
use martensite_tkservice::graphic3d::{
    Graphic3dCLight, Graphic3dCLightSource, Graphic3dTypeOfLightSource,
};

fn map(depth: Vec<f32>, first: f32) -> RenderShadowMap {
    let light: Handle<dyn Graphic3dCLightSource> = Handle::new(Graphic3dCLight::new(
        Graphic3dTypeOfLightSource::Directional,
    ))
    .cast();
    let mut light_matrix = [0.; 16];
    light_matrix[0] = first;
    RenderShadowMap {
        light,
        light_matrix,
        depth,
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect()
}

#[test]
fn a_frame_without_maps_binds_one_far_texel_and_a_zero_count() {
    let contents = ShadowMapContents::of(None).unwrap();
    assert_eq!((contents.size, contents.layers), (1, 1));
    assert_eq!(floats(&contents.texels), [1.]);
    assert_eq!(contents.parameters, vec![0; SHADOW_MAPS_BYTES]);
}

#[test]
fn maps_pack_layer_after_layer_with_size_bias_count_and_matrices() {
    let maps = RenderShadowMaps {
        resolution: 2,
        bias: 0.005,
        maps: vec![map(vec![0.1, 0.2, 0.3, 0.4], 7.), map(vec![0.5; 4], 9.)],
        gpu_resource: None,
    };
    let contents = ShadowMapContents::of(Some(&maps)).unwrap();
    assert_eq!((contents.size, contents.layers), (2, 2));
    assert_eq!(
        floats(&contents.texels),
        [0.1, 0.2, 0.3, 0.4, 0.5, 0.5, 0.5, 0.5]
    );
    let parameters = floats(&contents.parameters);
    assert_eq!(parameters.len() * 4, SHADOW_MAPS_BYTES);
    assert_eq!(&parameters[..4], &[0.5, 0.005, 2., 0.]);
    assert_eq!((parameters[4], parameters[20]), (7., 9.));
    assert!(parameters[36..].iter().all(|value| *value == 0.));
}

#[test]
fn a_map_with_the_wrong_texel_count_is_rejected() {
    let maps = RenderShadowMaps {
        resolution: 2,
        bias: 0.,
        maps: vec![map(vec![0.; 3], 1.)],
        gpu_resource: None,
    };
    assert!(ShadowMapContents::of(Some(&maps)).is_err());
}

#[test]
fn more_maps_than_the_light_limit_are_rejected() {
    let maps = RenderShadowMaps {
        resolution: 1,
        bias: 0.,
        maps: (0..9).map(|_| map(vec![1.], 1.)).collect(),
        gpu_resource: None,
    };
    assert!(ShadowMapContents::of(Some(&maps)).is_err());
}
