//! Vulkan is the reference renderer; WebGPU must draw the same `V3dViewer` scene identically (#650).
//!
//! Each case builds one scene on both drivers, captures the RGB buffer through the shared
//! `buffer_dump` path, and compares the images per pixel. Set `MARTENSITE_PARITY_DUMP_DIR` to
//! write both images of every case as PPM files for inspection.
use martensite_tkbrep::topods::Shape;
use martensite_tkernel::ncollection::Vec4;
use martensite_tkernel::quantity::{Color, NamedColor};
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::ExtendedString;
use martensite_tkmath::gp::Point3;
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakeBox, BRepPrimAPIMakeSphere};
use martensite_tkservice::aspect::{
    AspectGradientFillMethod, AspectNeutralWindow, AspectTypeOfLine, AspectWindowMembers as _,
};
use martensite_tkservice::graphic3d::{
    GRAPHIC3D_ZLAYER_ID_TOPMOST, Graphic3dAspectsMembers as _, Graphic3dAspectsRenderMembers as _,
    Graphic3dBufferType, Graphic3dCLightSource, Graphic3dClipPlane, Graphic3dGraphicDriver,
    Graphic3dTexture2D, Graphic3dTypeOfLightSource, Graphic3dTypeOfShadingModel,
};
use martensite_tkservice::image::{ImageFormat, ImagePixMap};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape as _;
use martensite_tkv3d::ais::{AisInteractiveContext, AisInteractiveObject, AisShape, AisTextLabel};
use martensite_tkv3d::prs_mgr::{PrsMgrDisplayStatus, PrsMgrPresentableObjectMembers as _};
use martensite_tkv3d::prs3d::{Prs3dLineAspect, Prs3dVertexDrawMode};
use martensite_tkv3d::v3d::{V3dDirectionalLight, V3dTypeOfOrientation, V3dView, V3dViewer};
use martensite_vulkan::{
    Graphic3dRenderDriver, RenderCoordinateConvention, RenderDeviceOptions, RenderLineWidthPolicy,
    RenderPipelinePolicies, VulkanOptions,
};
use martensite_webgpu::WebGpuOptions;

const SIZE: (usize, usize) = (160, 120);
/// Largest channel difference still counted as equal.
const CHANNEL_TOLERANCE: u8 = 2;

/// One scene: a shape, its display mode, the shading model, the view direction and a decoration.
#[derive(Clone, Copy, Debug)]
struct ParityCase {
    name: &'static str,
    shape: Solid,
    display_mode: i32,
    shading: Graphic3dTypeOfShadingModel,
    orientation: V3dTypeOfOrientation,
    decoration: Decoration,
}

#[derive(Clone, Copy, Debug)]
enum Solid {
    Box,
    Sphere,
}

/// What the case changes on the displayed shape, or the text label it adds beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Decoration {
    Plain,
    Width3,
    FaceBoundaries,
    Transparent,
    Label,
    /// A sphere in the Topmost Z layer, whose independent depth must not be hidden by the box.
    TopmostSphere,
    /// Dashed shared edges (the unfree boundary aspect).
    Dashed,
    /// Every vertex drawn as a marker.
    Vertices,
    /// A view clip plane through the shape.
    ClipPlane,
    /// The same clip plane with a colored cap.
    Capping,
    /// The first light casts shadow maps.
    Shadows,
    /// A slab under the shape and an oblique directional light, so cast shadows are visible.
    CastShadow,
    /// Four-sample multisampling.
    Msaa,
    /// A vertical two-color background gradient.
    Gradient,
    /// A checkerboard 2D surface texture with emissive color (verifies pre-emission texture order).
    Textured,
}

/// Pixels that differ by more than `CHANNEL_TOLERANCE` and the largest channel difference.
#[derive(Debug, PartialEq)]
struct ImageDifference {
    pixels: usize,
    max_channel: u8,
}

/// Both drivers draw aspect line widths, so wide-line cases exercise widths above one pixel.
fn driver(options: impl RenderDeviceOptions) -> Handle<Graphic3dRenderDriver> {
    Graphic3dRenderDriver::with_line_width_configuration(
        options,
        RenderPipelinePolicies::default(),
        RenderCoordinateConvention::default(),
        RenderLineWidthPolicy::AspectWidthsV1,
    )
    .expect("render driver")
}

fn vulkan_driver() -> Handle<Graphic3dRenderDriver> {
    driver(VulkanOptions {
        validation: true,
        device_index: None,
    })
}

fn webgpu_driver() -> Handle<Graphic3dRenderDriver> {
    driver(WebGpuOptions {
        validation: true,
        ..WebGpuOptions::default()
    })
}

fn shape_of(solid: Solid) -> Shape {
    match solid {
        Solid::Box => BRepPrimAPIMakeBox::from_sizes(3.0, 4.0, 0.8)
            .expect("box")
            .shape()
            .expect("box shape")
            .clone(),
        Solid::Sphere => BRepPrimAPIMakeSphere::new(1.0)
            .expect("sphere")
            .shape()
            .expect("sphere shape")
            .clone(),
    }
}

fn decorated_shape(case: ParityCase) -> Handle<dyn AisInteractiveObject> {
    let shape: Handle<dyn AisInteractiveObject> = AisShape::new(&shape_of(case.shape)).cast();
    let object = shape.get().expect("shape");
    object.set_display_mode(case.display_mode);
    match case.decoration {
        Decoration::Width3 => object.set_width(3.0).expect("width"),
        Decoration::FaceBoundaries => object.attributes().set_face_boundary_draw(true),
        Decoration::Transparent => object.set_transparency(0.5).expect("transparency"),
        Decoration::Dashed => {
            let dashed = Prs3dLineAspect::new(
                Color::named(NamedColor::YELLOW),
                AspectTypeOfLine::Dash,
                1.0,
            )
            .expect("dashed aspect");
            object
                .attributes()
                .set_un_free_boundary_aspect(Handle::new(dashed));
        }
        Decoration::Vertices => object
            .attributes()
            .set_vertex_draw_mode(Prs3dVertexDrawMode::All),
        Decoration::Textured => {
            let drawer = object.attributes();
            drawer
                .setup_own_shading_aspect(&Handle::default())
                .expect("shading aspect");
            let aspect = drawer.shading_aspect().aspect();
            let mut material = aspect.front_material();
            material.set_emissive_color(Color::named(NamedColor::BLUE));
            aspect.set_front_material(material);
            aspect.set_texture_map_on(true);
            aspect.set_texture_map(checker_texture().cast());
        }
        _ => {}
    }
    shape
}

/// A 4x4 sRGB checkerboard texture so lit surfaces exercise sampling and pre-emission modulation.
fn checker_texture() -> Handle<Graphic3dTexture2D> {
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for y in 0..4 {
        for x in 0..4 {
            let dark = (x + y) % 2 == 0;
            let px = if dark {
                [40u8, 40, 40, 255]
            } else {
                [235u8, 190, 90, 255]
            };
            rgba.extend_from_slice(&px);
        }
    }
    let image = Handle::new(ImagePixMap::default());
    assert!(image.init_wrapper(ImageFormat::Rgba, Some(rgba), 4, 4, 16));
    image.set_top_down(true);
    Handle::new(Graphic3dTexture2D::from_pix_map(image.cast()))
}

/// A shaded slab below the unit sphere that receives its shadow.
fn slab() -> Handle<dyn AisInteractiveObject> {
    let slab = BRepPrimAPIMakeBox::at_point(Point3::new(-2.5, -2.5, -1.6), 5.0, 5.0, 0.3)
        .expect("slab")
        .shape()
        .expect("slab shape")
        .clone();
    let slab: Handle<dyn AisInteractiveObject> = AisShape::new(&slab).cast();
    slab.get().expect("slab").set_display_mode(1);
    slab
}

/// A directional light from above at an angle, which is not a headlight.
fn oblique_light() -> Handle<dyn Graphic3dCLightSource> {
    let white = Color::named(NamedColor::WHITE);
    let light = V3dDirectionalLight::new(V3dTypeOfOrientation::XposYnegZneg, white, false)
        .expect("oblique light");
    Handle::new(light).cast()
}

fn label() -> Handle<dyn AisInteractiveObject> {
    let label = AisTextLabel::new();
    label.set_text(&ExtendedString::new("Parity 42"));
    label.set_position(Point3::new(0.0, 0.0, 1.0));
    label.cast()
}

/// View-level decorations: clipping, capping, shadows, multisampling and background.
fn decorate_view(view: &V3dView, viewer: &Handle<V3dViewer>, decoration: Decoration) {
    match decoration {
        Decoration::ClipPlane | Decoration::Capping => {
            let plane = Graphic3dClipPlane::from_equation(Vec4::new(0.3, -1.0, 0.0, 0.5))
                .expect("clip plane");
            if decoration == Decoration::Capping {
                plane.set_capping(true);
                plane
                    .set_capping_color(Color::named(NamedColor::GREEN))
                    .expect("capping color");
            }
            view.add_clip_plane(&Handle::new(plane));
        }
        Decoration::Shadows | Decoration::CastShadow => {
            for light in viewer.active_lights() {
                // Only directional lights cast shadow maps.
                if let Some(light) = light
                    .get()
                    .filter(|light| light.light_type() == Graphic3dTypeOfLightSource::Directional)
                {
                    light.set_cast_shadows(true).expect("shadow caster");
                }
            }
        }
        Decoration::Msaa => {
            view.change_rendering_params(&mut |params| params.nb_msaa_samples = 4);
        }
        Decoration::Gradient => view.set_bg_gradient_colors(
            Color::named(NamedColor::BLUE),
            Color::named(NamedColor::BLACK),
            AspectGradientFillMethod::Vertical,
            false,
        ),
        _ => {}
    }
}

/// Render `case` on `driver` and return its RGB rows, top row first.
fn render(driver: &Handle<Graphic3dRenderDriver>, case: ParityCase) -> Vec<u8> {
    let graphic: Handle<dyn Graphic3dGraphicDriver> = driver.clone().cast();
    let viewer = V3dViewer::new(&graphic).expect("viewer");
    viewer.set_default_background_color(Color::named(NamedColor::BLACK));
    viewer.set_default_lights().expect("lights");
    if case.decoration == Decoration::CastShadow {
        viewer.add_light(&oblique_light());
    }
    viewer.set_light_on().expect("light on");
    let window = Handle::new(AspectNeutralWindow::default());
    window.set_size(SIZE.0 as i32, SIZE.1 as i32);
    window.set_virtual(true);
    let view = viewer.create_view().expect("view");
    view.set_window(&window.cast(), 0).expect("window");
    let context = AisInteractiveContext::new(&viewer).expect("context");
    let mut objects = vec![(decorated_shape(case), case.display_mode)];
    if case.decoration == Decoration::Label {
        objects.push((label(), 0));
    }
    if case.decoration == Decoration::CastShadow {
        objects.push((slab(), 1));
    }
    let overlay = (case.decoration == Decoration::TopmostSphere).then(|| {
        let sphere: Handle<dyn AisInteractiveObject> =
            AisShape::new(&shape_of(Solid::Sphere)).cast();
        sphere.get().expect("sphere").set_display_mode(1);
        sphere
    });
    if let Some(sphere) = &overlay {
        objects.push((sphere.clone(), 1));
    }
    for (object, mode) in &objects {
        context
            .display_with_modes(object, *mode, 0, false, PrsMgrDisplayStatus::None)
            .expect("display");
    }
    if let Some(sphere) = &overlay {
        context.set_z_layer(sphere, GRAPHIC3D_ZLAYER_ID_TOPMOST);
    }
    let v3d = view.get().expect("view").view_base();
    decorate_view(v3d, &viewer, case.decoration);
    v3d.set_proj_orientation(case.orientation, false)
        .expect("orientation");
    v3d.fit_all(0.05, false).expect("fit");
    v3d.change_rendering_params(&mut |params| params.shading_model = case.shading);
    view.redraw();
    let image = ImagePixMap::default();
    image.set_top_down(true);
    assert!(image.init_zero(ImageFormat::Rgb, SIZE.0, SIZE.1, 0, 0));
    assert!(
        v3d.view().buffer_dump(&image, &Graphic3dBufferType::Rgb),
        "{case:?}: buffer dump"
    );
    view.remove();
    assert_eq!(
        driver.validation_errors().expect("validation"),
        Vec::<String>::new()
    );
    let storage = image.data();
    (0..SIZE.1)
        .flat_map(|y| storage.data.row(y).expect("dump row")[..SIZE.0 * 3].to_vec())
        .collect()
}

fn pixel_matches(a: [u8; 3], b: [u8; 3]) -> bool {
    (0..3).all(|i| a[i].abs_diff(b[i]) <= CHANNEL_TOLERANCE)
}

fn has_matching_neighbor(image: &[[u8; 3]], x: usize, y: usize, target: [u8; 3]) -> bool {
    let x0 = x.saturating_sub(1);
    let x1 = (x + 1).min(SIZE.0 - 1);
    let y0 = y.saturating_sub(1);
    let y1 = (y + 1).min(SIZE.1 - 1);
    (y0..=y1).any(|ny| (x0..=x1).any(|nx| pixel_matches(image[ny * SIZE.0 + nx], target)))
}

/// Symmetric 1-pixel neighborhood difference for device-line scenes.
///
/// Vulkan explicitly requests `VK_LINE_RASTERIZATION_MODE_BRESENHAM` for 1x lines, whereas
/// WebGPU Core exposes no line-rasterization mode and inherits the driver default (Bresenham
/// on hardware GPUs, strict rectangular on Mesa lavapipe). Every pixel outside the 1-pixel
/// Bresenham-vs-rectangular tie-break must still match identically.
fn line_neighborhood_difference(reference: &[u8], candidate: &[u8]) -> usize {
    let (ref_px, cand_px) = (reference.as_chunks::<3>().0, candidate.as_chunks::<3>().0);
    let mut mismatches = 0;
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let idx = y * SIZE.0 + x;
            let (a, b) = (ref_px[idx], cand_px[idx]);
            if pixel_matches(a, b) {
                continue;
            }
            if !has_matching_neighbor(ref_px, x, y, b) || !has_matching_neighbor(cand_px, x, y, a) {
                mismatches += 1;
            }
        }
    }
    mismatches
}

fn uses_device_lines(case: ParityCase) -> bool {
    case.display_mode == 0 || case.decoration == Decoration::FaceBoundaries
}

fn difference(reference: &[u8], candidate: &[u8]) -> ImageDifference {
    let mut result = ImageDifference {
        pixels: 0,
        max_channel: 0,
    };
    for (a, b) in reference
        .as_chunks::<3>()
        .0
        .iter()
        .zip(candidate.as_chunks::<3>().0)
    {
        let worst = (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
        result.max_channel = result.max_channel.max(worst);
        result.pixels += usize::from(worst > CHANNEL_TOLERANCE);
    }
    result
}

fn write_dump(name: &str, backend: &str, rgb: &[u8]) {
    let Some(directory) = std::env::var_os("MARTENSITE_PARITY_DUMP_DIR") else {
        return;
    };
    let mut ppm = format!("P6\n{} {}\n255\n", SIZE.0, SIZE.1).into_bytes();
    ppm.extend_from_slice(rgb);
    let path = std::path::Path::new(&directory).join(format!("{name}-{backend}.ppm"));
    std::fs::write(&path, ppm).unwrap_or_else(|error| panic!("{path:?}: {error}"));
}

fn case(
    name: &'static str,
    shape: Solid,
    display_mode: i32,
    shading: Graphic3dTypeOfShadingModel,
    decoration: Decoration,
) -> ParityCase {
    ParityCase {
        name,
        shape,
        display_mode,
        shading,
        orientation: V3dTypeOfOrientation::XposYnegZpos,
        decoration,
    }
}

fn shading_cases() -> Vec<ParityCase> {
    use Graphic3dTypeOfShadingModel as Model;
    let mut cases = Vec::new();
    for (shading, label) in [
        (Model::Unlit, "unlit"),
        (Model::Gouraud, "gouraud"),
        (Model::Phong, "phong"),
        (Model::PhongFacet, "phong-facet"),
        (Model::Pbr, "pbr"),
        (Model::PbrFacet, "pbr-facet"),
    ] {
        for (shape, orientation, view) in [
            (Solid::Box, V3dTypeOfOrientation::Zpos, "box-front"),
            (Solid::Box, V3dTypeOfOrientation::XposYnegZpos, "box-iso"),
            (
                Solid::Sphere,
                V3dTypeOfOrientation::XposYnegZpos,
                "sphere-iso",
            ),
        ] {
            let name = Box::leak(format!("{view}-{label}").into_boxed_str());
            let mut entry = case(name, shape, 1, shading, Decoration::Plain);
            entry.orientation = orientation;
            cases.push(entry);
        }
    }
    cases
}

fn cases() -> Vec<ParityCase> {
    use Decoration as D;
    use Graphic3dTypeOfShadingModel as Model;
    let mut cases = shading_cases();
    cases.extend([
        case("box-iso-wireframe", Solid::Box, 0, Model::Phong, D::Plain),
        case(
            "box-iso-wireframe-width3",
            Solid::Box,
            0,
            Model::Phong,
            D::Width3,
        ),
        case(
            "box-iso-face-boundaries",
            Solid::Box,
            1,
            Model::Phong,
            D::FaceBoundaries,
        ),
        case(
            "box-iso-transparent",
            Solid::Box,
            1,
            Model::Phong,
            D::Transparent,
        ),
        case("box-iso-label", Solid::Box, 1, Model::Phong, D::Label),
        case(
            "box-iso-topmost-sphere",
            Solid::Box,
            1,
            Model::Phong,
            D::TopmostSphere,
        ),
        case("box-iso-dashed", Solid::Box, 0, Model::Phong, D::Dashed),
        case("box-iso-vertices", Solid::Box, 0, Model::Phong, D::Vertices),
        case(
            "sphere-iso-clip-plane",
            Solid::Sphere,
            1,
            Model::Phong,
            D::ClipPlane,
        ),
        case(
            "sphere-iso-capping",
            Solid::Sphere,
            1,
            Model::Phong,
            D::Capping,
        ),
        case("box-iso-shadows", Solid::Box, 1, Model::Phong, D::Shadows),
        case(
            "sphere-iso-cast-shadow",
            Solid::Sphere,
            1,
            Model::Phong,
            D::CastShadow,
        ),
        case(
            "sphere-iso-cast-shadow-pbr",
            Solid::Sphere,
            1,
            Model::Pbr,
            D::CastShadow,
        ),
        case("sphere-iso-msaa", Solid::Sphere, 1, Model::Phong, D::Msaa),
        case("box-iso-gradient", Solid::Box, 1, Model::Phong, D::Gradient),
        case("box-iso-textured", Solid::Box, 1, Model::Phong, D::Textured),
        case(
            "box-iso-textured-pbr",
            Solid::Box,
            1,
            Model::Pbr,
            D::Textured,
        ),
    ]);
    cases
}

#[test]
fn webgpu_matches_the_vulkan_reference() {
    let (reference, candidate) = (vulkan_driver(), webgpu_driver());
    let mut failures = Vec::new();
    for case in cases() {
        let (expected, actual) = (render(&reference, case), render(&candidate, case));
        write_dump(case.name, "vulkan", &expected);
        write_dump(case.name, "webgpu", &actual);
        let lit = expected
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| p.iter().any(|c| *c > 0))
            .count();
        assert!(
            lit > 100,
            "{}: reference drew only {lit} pixels; expected a visible scene",
            case.name
        );
        let diff = difference(&expected, &actual);
        let effective = if uses_device_lines(case) {
            line_neighborhood_difference(&expected, &actual)
        } else {
            diff.pixels
        };
        println!(
            "parity {:<26} differing pixels {:>6} (effective {:>4}) max channel {:>3}",
            case.name, diff.pixels, effective, diff.max_channel
        );
        if effective > 0 {
            failures.push(format!("{}: {diff:?} (effective {effective})", case.name));
        }
    }
    assert!(
        failures.is_empty(),
        "WebGPU differs from the Vulkan reference: {failures:#?}"
    );
}
