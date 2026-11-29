use super::glsl::{prepare_glsl, replace_identifier, split_combined_samplers};
use super::naga_ir::webgpu_binding;

#[test]
fn combined_samplers_split_into_texture_and_shifted_sampler() {
    let source = "layout(set=4, binding=2) uniform samplerCube env;\nvec3 c = textureLod(env, d, 1.0).rgb;\n";
    let split = split_combined_samplers(source);
    assert!(split.contains("layout(set=4, binding=2) uniform textureCube env_t;"));
    assert!(split.contains("layout(set=4, binding = 102) uniform sampler env_s;"));
    assert!(split.contains("textureLod(samplerCube(env_t, env_s), d, 1.0)"));
}

#[test]
fn identifiers_are_replaced_only_as_whole_words() {
    assert_eq!(
        replace_identifier("lut lut_t mylut lut2 (lut)", "lut", "X"),
        "X lut_t mylut lut2 (X)"
    );
}

#[test]
fn prepared_source_samples_level_zero_and_roots_the_wrapper() {
    let source = "#extension GL_GOOGLE_include_directive : require\n\
layout(location = 15) in vec4 PosLightSpace[4];\n\
layout(set=4, binding=0) uniform sampler2D lut;\n\
vec4 computeLighting(vec3 n, vec3 v, vec4 w, bool f, vec4 c) { return texture(lut, vec2(0.5)); }\n\
void main() { }\n";
    let prepared = prepare_glsl(source).unwrap();
    assert!(!prepared.contains("#extension"));
    assert!(prepared.contains("vec4 PosLightSpace[4];"));
    assert!(prepared.contains("textureLod(sampler2D(lut_t, lut_s), vec2(0.5), 0.0)"));
    assert!(prepared.contains("return computeLighting(normal, view, world, front, color);"));
    assert!(prepared.contains("vec4 martensiteShadowPosition(uint id, vec4 world)"));
    assert_eq!(prepared.matches("void main()").count(), 1);
}

#[test]
fn every_reference_set_maps_into_four_webgpu_groups() {
    assert_eq!(webgpu_binding(0, 0), Some((0, 2)));
    assert_eq!(webgpu_binding(4, 105), Some((2, 13)));
    assert_eq!(webgpu_binding(6, 1), Some((3, 2)));
    assert_eq!(webgpu_binding(5, 0), None);
    assert!(super::BINDINGS.iter().all(|(_, (group, _))| *group < 4));
}
