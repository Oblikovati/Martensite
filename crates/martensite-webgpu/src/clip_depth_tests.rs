use super::webgpu_clip_matrix;
use crate::gpu_types::identity_mat4;

fn apply(m: [[f32; 4]; 4], v: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (row, value) in out.iter_mut().enumerate() {
        *value = (0..4).map(|column| m[column][row] * v[column]).sum();
    }
    out
}

/// A perspective projection with near 1 and far 10 in the OpenGL convention, column by column.
fn gl_perspective() -> [[f32; 4]; 4] {
    let (near, far) = (1.0_f32, 10.0_f32);
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, -(far + near) / (far - near), -1.0],
        [0.0, 0.0, -2.0 * far * near / (far - near), 0.0],
    ]
}

#[test]
fn near_and_far_planes_map_to_webgpu_depth_bounds() {
    let clip = webgpu_clip_matrix(gl_perspective());
    let near = apply(clip, [0.0, 0.0, -1.0, 1.0]);
    let far = apply(clip, [0.0, 0.0, -10.0, 1.0]);
    assert!(
        (near[2] / near[3]).abs() < 1e-6,
        "near depth {near:?}: expected 0"
    );
    assert!(
        (far[2] / far[3] - 1.0).abs() < 1e-6,
        "far depth {far:?}: expected 1"
    );
}

#[test]
fn window_depth_matches_vulkan_negative_one_to_one_and_keeps_xyw() {
    let gl = gl_perspective();
    let point = [0.3, -0.2, -4.0, 1.0];
    let (from_gl, remapped) = (apply(gl, point), apply(webgpu_clip_matrix(gl), point));
    let vulkan_window_depth = (from_gl[2] / from_gl[3] + 1.0) / 2.0;
    assert!((remapped[2] / remapped[3] - vulkan_window_depth).abs() < 1e-6);
    assert_eq!(
        [remapped[0], remapped[1], remapped[3]],
        [from_gl[0], from_gl[1], from_gl[3]]
    );
}

#[test]
fn overlay_depth_zero_maps_to_mid_range_inside_the_volume() {
    // An orthographic overlay at GL depth 0 must stay visible after the remap.
    let overlay = apply(webgpu_clip_matrix(identity_mat4()), [0.5, 0.5, 0.0, 1.0]);
    assert_eq!(overlay, [0.5, 0.5, 0.5, 1.0]);
}
