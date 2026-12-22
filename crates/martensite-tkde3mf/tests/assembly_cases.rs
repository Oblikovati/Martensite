//! Instances, components, names and transforms.
use crate::support::*;
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Compound, Shape};
use martensite_tkde3mf::rw_3mf::Rw3mfCafReader;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::{self, Transform3, Vector3};
use martensite_tkmath::toploc::Location;
use martensite_tkrwmesh::rw_mesh::{RwMesh, RwMeshCafReader as _};
use martensite_tkxcaf::xcaf_doc::{XCAFDocDocumentTool, XCAFDocShapeTool};

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";

/// A tetrahedron of volume 1/6 as object 1.
const TETRAHEDRON: &str = "<object id='1' name='tip'><mesh><vertices><vertex x='0' y='0' z='0'/>\
    <vertex x='1' y='0' z='0'/><vertex x='0' y='1' z='0'/><vertex x='0' y='0' z='1'/></vertices>\
    <triangles><triangle v1='0' v2='2' v3='1'/><triangle v1='0' v2='1' v3='3'/>\
    <triangle v1='1' v2='2' v3='3'/><triangle v1='2' v2='0' v3='3'/></triangles></mesh></object>";

fn moved(x: f64, y: f64, z: f64) -> Location {
    let mut trsf = Transform3::rotation(gp::oz(), std::f64::consts::FRAC_PI_2).unwrap();
    trsf.set_translation_part(Vector3::new(x, y, z));
    Location::new(trsf)
}

fn package(resources: &str, build: &str) -> Vec<u8> {
    package_of(&format!(
        "<model unit='millimeter' xmlns='{CORE}'><resources>{TETRAHEDRON}{resources}</resources>\
         <build>{build}</build></model>"
    ))
}

/// The lowest and the highest coordinates.
fn bounds(shape: &Shape) -> [[f64; 3]; 2] {
    let points = triangles_of(shape).into_iter().flatten();
    points.fold([[f64::MAX; 3], [f64::MIN; 3]], |[low, high], point| {
        [
            std::array::from_fn(|axis| low[axis].min(point[axis])),
            std::array::from_fn(|axis| high[axis].max(point[axis])),
        ]
    })
}

fn assert_bounds(shape: &Shape, expected: [[f64; 3]; 2]) {
    let found = bounds(shape);
    for (value, wanted) in found.iter().flatten().zip(expected.iter().flatten()) {
        assert!((value - wanted).abs() < 1e-12, "{found:?}");
    }
}

/// An assembly in inches with two instances of a part of 1 x 2 x 3.
fn two_instances() -> Document {
    let document = document_in(Some(0.0254));
    let part = add_part(&document, &meshed_box(1.0, 2.0, 3.0), "brick");
    let handle = shape_tool(&document);
    let tool = handle.get().unwrap();
    let assembly = tool.new_shape().unwrap();
    set_name(&assembly, "wall");
    tool.add_component(&assembly, &part, &Location::default())
        .unwrap();
    tool.add_component(&assembly, &part, &moved(10.0, 0.0, 0.0))
        .unwrap();
    tool.update_assemblies().unwrap();
    document
}

#[test]
fn instances_share_an_object_and_have_an_item_each() {
    let bytes = written(&two_instances());
    let xml = model_xml(&bytes);
    assert_eq!(xml.matches("<object ").count(), 1);
    assert!(xml.contains("name=\"brick\""));
    assert!(xml.contains("<item objectid=\"1\"/>"));
    assert_eq!(xml.matches("<item objectid=\"1\" transform=\"").count(), 1);
    let mut reader = Rw3mfCafReader::new();
    reader.set_system_length_unit(0.0254);
    let read = read_with(&mut reader, &bytes);
    assert_near(volume_of(&read), 12.0);
    assert!(is_closed(&read));
    // The quarter turn about Z takes 1 x 2 to -2..0 x 0..1, before the shift of 10.
    assert_bounds(&read, [[0.0, 0.0, 0.0], [10.0, 2.0, 3.0]]);
}

#[test]
fn a_document_that_was_read_has_the_names_and_the_unit() {
    let document = document_in(None);
    let mut reader = Rw3mfCafReader::new();
    reader.set_system_length_unit(0.001);
    reader.set_document(&document).unwrap();
    read_with(&mut reader, &written(&two_instances()));
    let mut unit = 0.0;
    assert!(XCAFDocDocumentTool::get_length_unit(&document, &mut unit).unwrap());
    assert_eq!(unit, 0.001);
    let handle = shape_tool(&document);
    let roots = handle.get().unwrap().get_free_shapes().unwrap();
    assert_eq!(roots.len(), 1);
    let mut components = Vec::new();
    XCAFDocShapeTool::get_components(&roots[0], &mut components, false).unwrap();
    assert_eq!(components.len(), 2);
    for component in &components {
        let mut product = component.clone();
        XCAFDocShapeTool::get_referred_shape(component, &mut product).unwrap();
        let name = RwMesh::read_name_attribute(&product).unwrap();
        assert_eq!(text_of(&name), "brick");
    }
    let mut shape = Shape::default();
    XCAFDocShapeTool::get_shape(&roots[0], &mut shape).unwrap();
    assert_near(volume_of(&shape), 12.0 * 25.4 * 25.4 * 25.4);
}

/// The names of the objects after a file went through a document.
fn names_through_a_document(bytes: &[u8]) -> Vec<String> {
    let document = document_in(Some(0.001));
    let mut reader = Rw3mfCafReader::new();
    reader.set_document(&document).unwrap();
    read_with(&mut reader, bytes);
    let xml = model_xml(&written(&document));
    let objects = xml.split("<object ").skip(1);
    objects
        .map(|object| {
            let name = object.split("name=\"").nth(1).unwrap_or_default();
            name.split('"').next().unwrap_or_default().to_string()
        })
        .collect()
}

/// Names are optional. Two bodies without one must not become one part.
#[test]
fn objects_without_a_name_stay_apart() {
    let second = TETRAHEDRON.replace("id='1' name='tip'", "id='5'");
    let far = "transform='1 0 0 0 1 0 0 0 1 9 0 0'";
    let bytes = package(
        &second,
        &format!("<item objectid='5'/><item objectid='1' {far}/>"),
    );
    assert_eq!(names_through_a_document(&bytes), ["Object 5", "tip"]);
}

/// An object with a single component must not rename it.
#[test]
fn an_object_of_one_component_keeps_both_names() {
    let holder =
        "<object id='2' name='holder'><components><component objectid='1'/></components></object>";
    let bytes = package(holder, "<item objectid='2'/><item objectid='1'/>");
    assert_eq!(names_through_a_document(&bytes), ["tip"]);
}

#[test]
fn several_solids_in_a_part_are_several_objects() {
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    let solid = meshed_box(1.0, 1.0, 1.0);
    builder.add(&mut compound, &solid).unwrap();
    let second = solid.located(&moved(5.0, 0.0, 0.0), true).unwrap();
    builder.add(&mut compound, &second).unwrap();
    let bytes = written(&part_document(&compound.into_shape()));
    let xml = model_xml(&bytes);
    assert!(xml.contains("name=\"part [1]\"") && xml.contains("name=\"part [2]\""));
    assert_eq!(xml.matches("type=\"model\"").count(), 2);
    assert_eq!(xml.matches("<item ").count(), 2);
    let read = read_back(&bytes);
    assert_near(volume_of(&read), 2.0);
    assert_bounds(&read, [[0.0, 0.0, 0.0], [5.0, 1.0, 1.0]]);
}

#[test]
fn components_place_objects_in_objects() {
    let assembly = "<object id='2' name='pair'><components><component objectid='1'/>\
        <component objectid='1' transform='0 1 0 -1 0 0 0 0 1 5 0 0'/></components></object>";
    let bytes = package(
        assembly,
        "<item objectid='2' transform='1 0 0 0 1 0 0 0 1 0 0 7'/>",
    );
    let read = read_back(&bytes);
    assert_eq!(read.shape_type().unwrap(), ShapeEnum::Compound);
    assert_near(volume_of(&read), 1.0 / 3.0);
    assert_bounds(&read, [[0.0, 0.0, 7.0], [5.0, 1.0, 8.0]]);
}

/// A scale or a mirror cannot be a location, so the vertices take it. The format keeps the solid
/// solid in a mirror.
#[test]
fn scales_and_mirrors_keep_the_mesh_closed_and_the_volume_positive() {
    for (matrix, volume) in [
        ("2 0 0 0 3 0 0 0 4 0 0 0", 4.0),
        ("-1 0 0 0 1 0 0 0 1 0 0 0", 1.0 / 6.0),
        ("1 0 0 0.5 1 0 0 0 -2 0 0 0", 1.0 / 3.0),
    ] {
        let item = format!("<item objectid='1' transform='{matrix}'/>");
        let read = read_back(&package("", &item));
        assert_near(volume_of(&read), volume);
        assert!(is_closed(&read), "{matrix}");
    }
}

/// A scale inside a rotation has to reach the vertices through both levels.
#[test]
fn a_scaled_item_of_components_is_the_product_of_both_matrices() {
    let assembly = "<object id='2'><components>\
        <component objectid='1' transform='1 0 0 0 1 0 0 0 1 1 0 0'/></components></object>";
    let item = "<item objectid='2' transform='2 0 0 0 2 0 0 0 -2 0 0 0'/>";
    let read = read_back(&package(assembly, item));
    assert_near(volume_of(&read), 8.0 / 6.0);
    assert_bounds(&read, [[2.0, 0.0, -2.0], [4.0, 2.0, 0.0]]);
}

#[test]
fn an_object_without_an_item_is_not_read() {
    let mut reader = Rw3mfCafReader::new();
    assert!(read_with(&mut reader, &package("", "")).is_null());
}

/// A mirrored instance in the document: the writer states the mirror in the item.
#[test]
fn a_mirrored_instance_keeps_its_volume() {
    let document = document_in(Some(0.001));
    let part = add_part(&document, &meshed_box(1.0, 2.0, 3.0), "brick");
    let mirror = Transform3::mirror_plane(gp::xoy());
    let handle = shape_tool(&document);
    let tool = handle.get().unwrap();
    let assembly = tool.new_shape().unwrap();
    tool.add_component(&assembly, &part, &Location::new(mirror))
        .unwrap();
    tool.update_assemblies().unwrap();
    let read = read_back(&written(&document));
    assert_near(volume_of(&read), 6.0);
    assert!(is_closed(&read));
    assert_bounds(&read, [[0.0, 0.0, -3.0], [1.0, 2.0, 0.0]]);
}
