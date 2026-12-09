//! Portable offscreen Vulkan/MoltenVK render regressions (#672).
//!
//! Exercises GUI-only layers, `VerticalGradient` + GUI composition, lit 3D Phong
//! geometry, >64 KiB `GeometryPage` offsets, and multi-frame retained redraws on
//! both bare-metal and virtualized (`Apple Paravirtual device`) Metal GPUs.
#[path = "support/gui_packets.rs"]
mod gui_packets;

use martensite_tkernel::{
    quantity::{Color, ColorSpace},
    standard::Handle,
};
use martensite_tkmath::gp::{Direction3, Point3};
use martensite_tkservice::{
    aspect::{AspectGradientFillMethod, AspectNeutralWindow, AspectWindowMembers},
    graphic3d::*,
};
use martensite_tkv3d::v3d::{V3dViewSource, V3dViewer};
use martensite_vulkan::{
    Graphic3dRenderDriver, Graphic3dRenderView, RenderGuiSurfacePolicy, RenderPipelinePolicies,
    RenderUnlitFaceColorPolicy, VulkanOptions,
};

const CLEAR_RGBA: [u8; 4] = [31, 31, 36, 255];

fn driver(validation: bool) -> Handle<Graphic3dRenderDriver> {
    Graphic3dRenderDriver::with_pipeline_configuration(
        VulkanOptions {
            validation,
            device_index: None,
        },
        RenderPipelinePolicies {
            gui_surface: RenderGuiSurfacePolicy::CheckedV2,
            unlit_faces: RenderUnlitFaceColorPolicy::SideColorsV2,
            ..Default::default()
        },
    )
    .unwrap()
}

fn assert_clean_validation(drv: &Graphic3dRenderDriver, validation: bool, label: &str) {
    if validation {
        let errs = drv.validation_errors().unwrap();
        assert!(errs.is_empty(), "{label} validation errors: {errs:?}");
    }
}

fn open_view(
    driver: &Handle<Graphic3dRenderDriver>,
    extent: [u32; 2],
) -> (
    Handle<V3dViewer>,
    Handle<dyn V3dViewSource>,
    Handle<AspectNeutralWindow>,
    Handle<Graphic3dRenderView>,
) {
    let viewer = V3dViewer::new(&driver.cast()).unwrap();
    let view = viewer.create_view().unwrap();
    view.set_immediate_update(false);
    let window = Handle::new(AspectNeutralWindow::default());
    window.set_virtual(true);
    window.set_size(extent[0] as i32, extent[1] as i32);
    view.set_window(&window.cast(), 0).unwrap();
    view.set_auto_z_fit_mode(false, 1.).unwrap();
    view.set_background_color(Color::new(0.0137, 0.0137, 0.0176, ColorSpace::Rgb).unwrap());
    let render_view: Handle<Graphic3dRenderView> = view.get().unwrap().view().cast();
    (viewer, view, window, render_view)
}

fn setup_orthographic_lit_scene(viewer: &Handle<V3dViewer>, view: &Handle<dyn V3dViewSource>) {
    let camera = view.camera();
    camera.set_eye(&Point3::new(0., 0., 20.)).unwrap();
    camera.set_center(&Point3::default()).unwrap();
    camera.set_up(&Direction3::new(0., 1., 0.).unwrap());
    camera.set_projection_type(Graphic3dCameraProjection::Orthographic);
    camera.set_scale(20.);
    camera.set_aspect(1.);
    camera.set_z_range(1., 100.).unwrap();
    let light = Handle::new(Graphic3dCLight::new(
        Graphic3dTypeOfLightSource::Directional,
    ));
    light.set_direction_coords(0., 0., -1.).unwrap();
    light.set_enabled(true);
    viewer.add_light(&light.cast());
    viewer.set_light_on().unwrap();
}

fn triangle_array(corners: [[f32; 3]; 3]) -> Handle<Graphic3dArrayOfPrimitives> {
    let array = Handle::new(
        Graphic3dArrayOfPrimitives::new(Graphic3dTypeOfPrimitiveArray::Triangles, 3, 0, 3, 0)
            .unwrap(),
    );
    for [x, y, z] in corners {
        array.add_vertex(x, y, z).unwrap();
    }
    array.add_edges3(1, 2, 3).unwrap();
    array
}

fn padded_triangle_array(pad_tris: usize) -> Handle<Graphic3dArrayOfPrimitives> {
    let total_verts = ((pad_tris + 1) * 3) as i32;
    let array = Handle::new(
        Graphic3dArrayOfPrimitives::new(
            Graphic3dTypeOfPrimitiveArray::Triangles,
            total_verts,
            0,
            total_verts,
            0,
        )
        .unwrap(),
    );
    for i in 0..pad_tris {
        let base = (i * 3 + 1) as i32;
        for _ in 0..3 {
            array.add_vertex(100., 100., 0.).unwrap();
        }
        array.add_edges3(base, base + 1, base + 2).unwrap();
    }
    let last = (pad_tris * 3 + 1) as i32;
    for [x, y, z] in [[-8., -8., 0.], [8., -8., 0.], [0., 8., 0.]] {
        array.add_vertex(x, y, z).unwrap();
    }
    array.add_edges3(last, last + 1, last + 2).unwrap();
    array
}

fn add_phong_structure(
    viewer: &Handle<V3dViewer>,
    rgb: [f64; 3],
    array: &Handle<Graphic3dArrayOfPrimitives>,
) -> Handle<Graphic3dStructure> {
    let structure =
        Graphic3dStructure::new(&viewer.structure_manager(), &Handle::default()).unwrap();
    let group = structure.new_group().unwrap();
    let aspect = Handle::new(Graphic3dAspects::default());
    aspect.set_shading_model(Graphic3dTypeOfShadingModel::Phong);
    aspect.set_interior_color(Color::new(rgb[0], rgb[1], rgb[2], ColorSpace::Rgb).unwrap());
    group.set_group_primitives_aspect(&aspect.cast());
    group.add_primitive_array(&array.upcast(), true);
    structure.display();
    structure
}

fn run_gui_only(validation: bool) {
    let drv = driver(validation);
    let (_viewer, view, _window, render_view) = open_view(&drv, [128, 128]);
    let layer = gui_packets::gui_quad([128, 128], [0.007, 0.08, 0.35, 1.0], [16., 16., 64., 64.]);
    render_view.attach_gui_layer([128, 128], layer).unwrap();
    render_view.try_redraw().unwrap();
    let capture = render_view.capture().unwrap();
    let gui = capture.pixel(32, 32).unwrap();
    let bg = capture.pixel(100, 100).unwrap();
    assert_clean_validation(&drv, validation, "gui_only");
    view.remove();
    assert_ne!(gui, CLEAR_RGBA, "GUI quad missing");
    assert_eq!(bg, CLEAR_RGBA);
}

fn run_gradient_and_gui(validation: bool) {
    let drv = driver(validation);
    let (_viewer, view, _window, render_view) = open_view(&drv, [128, 128]);
    let top = Color::new(20. / 255., 22. / 255., 27. / 255., ColorSpace::Srgb).unwrap();
    let bottom = Color::new(30. / 255., 33. / 255., 42. / 255., ColorSpace::Srgb).unwrap();
    view.view_base()
        .set_bg_gradient_colors(top, bottom, AspectGradientFillMethod::Vertical, false);
    let layer = gui_packets::gui_quad([128, 128], [0.007, 0.08, 0.35, 1.0], [16., 16., 64., 64.]);
    render_view.attach_gui_layer([128, 128], layer).unwrap();
    render_view.try_redraw().unwrap();
    let capture = render_view.capture().unwrap();
    let gui = capture.pixel(32, 32).unwrap();
    let bg_top = capture.pixel(100, 8).unwrap();
    let bg_bot = capture.pixel(100, 120).unwrap();
    assert_clean_validation(&drv, validation, "gradient+gui");
    view.remove();
    assert_ne!(gui, CLEAR_RGBA, "GUI quad missing over VerticalGradient");
    assert_ne!(bg_top, bg_bot, "VerticalGradient background missing");
}

fn run_phong_triangle(validation: bool) {
    let drv = driver(validation);
    let (viewer, view, _window, render_view) = open_view(&drv, [128, 128]);
    setup_orthographic_lit_scene(&viewer, &view);
    let tri = triangle_array([[-8., -8., 0.], [8., -8., 0.], [0., 8., 0.]]);
    let _structure = add_phong_structure(&viewer, [0.8, 0.1, 0.1], &tri);
    render_view.try_redraw().unwrap();
    let capture = render_view.capture().unwrap();
    let center = capture.pixel(64, 64).unwrap();
    assert_clean_validation(&drv, validation, "phong_triangle");
    view.remove();
    assert_ne!(center, CLEAR_RGBA, "3D Phong triangle missing");
    assert!(
        center[0] > center[1] && center[0] > center[2],
        "expected red-dominant lit triangle, got {center:?}"
    );
}

#[test]
fn gui_only_over_clear_color() {
    run_gui_only(false);
    run_gui_only(true);
}

#[test]
fn gradient_and_gui_over_clear_color() {
    run_gradient_and_gui(false);
    run_gradient_and_gui(true);
}

#[test]
fn phong_triangle_over_clear_color() {
    run_phong_triangle(false);
    run_phong_triangle(true);
}

#[test]
fn large_3d_mesh_over_64k_buffer_offset() {
    let drv = driver(true);
    let (viewer, view, _window, render_view) = open_view(&drv, [128, 128]);
    setup_orthographic_lit_scene(&viewer, &view);
    // 6000 padding triangles place vertex and index offsets past 64 KiB inside a GeometryPage.
    let mesh = padded_triangle_array(6000);
    let _structure = add_phong_structure(&viewer, [0.1, 0.7, 0.2], &mesh);
    render_view.try_redraw().unwrap();
    let capture = render_view.capture().unwrap();
    let center = capture.pixel(64, 64).unwrap();
    assert_clean_validation(&drv, true, "large_3d_mesh");
    view.remove();
    assert_ne!(center, CLEAR_RGBA, "Large 3D triangle missing");
    assert!(
        center[1] > center[0] && center[1] > center[2],
        "expected green-dominant lit triangle, got {center:?}"
    );
}

#[test]
fn multiple_retained_structures_and_multi_frame_redraw() {
    let drv = driver(true);
    let (viewer, view, window, render_view) = open_view(&drv, [128, 128]);
    setup_orthographic_lit_scene(&viewer, &view);
    let top = Color::new(20. / 255., 22. / 255., 27. / 255., ColorSpace::Srgb).unwrap();
    let bottom = Color::new(30. / 255., 33. / 255., 42. / 255., ColorSpace::Srgb).unwrap();
    view.view_base()
        .set_bg_gradient_colors(top, bottom, AspectGradientFillMethod::Vertical, false);
    let left_tri = triangle_array([[-9., -4., 0.], [-1., -4., 0.], [-5., 6., 0.]]);
    let right_tri = triangle_array([[1., -4., 0.], [9., -4., 0.], [5., 6., 0.]]);
    let _left = add_phong_structure(&viewer, [0.8, 0.1, 0.1], &left_tri);
    let _right = add_phong_structure(&viewer, [0.1, 0.2, 0.85], &right_tri);
    let layer = gui_packets::gui_quad([128, 128], [0.05, 0.7, 0.1, 1.0], [4., 4., 24., 24.]);
    render_view.attach_gui_layer([128, 128], layer).unwrap();
    render_view.try_redraw().unwrap();

    // Resize and redraw a second frame to exercise retained buffer reuse and target recreation.
    window.set_size(160, 160);
    view.must_be_resized();
    let layer2 = gui_packets::gui_quad([160, 160], [0.05, 0.7, 0.1, 1.0], [4., 4., 28., 28.]);
    render_view.attach_gui_layer([160, 160], layer2).unwrap();
    render_view.try_redraw().unwrap();
    let capture = render_view.capture().unwrap();
    let gui = capture.pixel(16, 16).unwrap();
    let left = capture.pixel(40, 80).unwrap();
    let right = capture.pixel(120, 80).unwrap();
    let bg_top = capture.pixel(80, 4).unwrap();
    let bg_bot = capture.pixel(80, 156).unwrap();
    assert_clean_validation(&drv, true, "multi_frame_redraw");
    view.remove();
    assert!(
        gui[1] > gui[0] && gui[1] > gui[2],
        "GUI quad missing: {gui:?}"
    );
    assert!(left[0] > left[2], "left red triangle missing: {left:?}");
    assert!(
        right[2] > right[0],
        "right blue triangle missing: {right:?}"
    );
    assert_ne!(bg_top, bg_bot, "VerticalGradient missing after resize");
}
