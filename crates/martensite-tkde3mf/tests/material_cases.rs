//! Names and colors of the document in the file, and back.
use crate::support::*;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::Shape;
use martensite_tkde3mf::rw_3mf::Rw3mfCafReader;
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::{AsciiString, HAsciiString};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tklcaf::tdf::TdfLabel;
use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
use martensite_tkxcaf::xcaf_doc::{
    XCAFDocColorType, XCAFDocDocumentTool, XCAFDocVisMaterial, XCAFDocVisMaterialCommon,
};

fn rgba(hex: &str) -> ColorRgba {
    ColorRgba::from_hex(hex, false).unwrap()
}

fn paint(document: &Document, label: &TdfLabel, hex: &str) {
    let tool = XCAFDocDocumentTool::color_tool(&main_label(document)).unwrap();
    tool.get()
        .unwrap()
        .set_color(label, &rgba(hex), XCAFDocColorType::ColorSurf)
        .unwrap();
}

/// Colors the first face of a part.
fn paint_face(document: &Document, part: &TdfLabel, solid: &Shape, hex: &str) {
    let face = Explorer::new(solid, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let tool = shape_tool(document);
    let label = tool
        .get()
        .unwrap()
        .add_sub_shape(part, face.current())
        .unwrap();
    paint(document, &label, hex);
}

#[test]
fn a_part_color_is_the_material_of_its_object() {
    let document = document_in(Some(0.001));
    let part = add_part(&document, &meshed_box(1.0, 1.0, 1.0), "a <b> \"é\"");
    paint(&document, &part, "#FF8000");
    let xml = model_xml(&written(&document));
    assert!(
        xml.contains("<base name=\"#FF8000FF\" displaycolor=\"#FF8000FF\"/>"),
        "{xml}"
    );
    assert!(xml.contains("name=\"a &lt;b&gt; &quot;é&quot;\" pid=\"1\" pindex=\"0\""));
    assert!(
        !xml.contains("p1="),
        "the triangles take that of the object"
    );
}

#[test]
fn a_face_color_is_on_its_triangles_and_the_mesh_stays_closed() {
    for (body, expected) in [(Some("#0000FF"), "#0000FFFF"), (None, "#FFFFFFFF")] {
        let document = document_in(Some(0.001));
        let solid = meshed_box(1.0, 2.0, 3.0);
        let part = add_part(&document, &solid, "part");
        if let Some(hex) = body {
            paint(&document, &part, hex);
        }
        paint_face(&document, &part, &solid, "#FF000080");
        let bytes = written(&document);
        let xml = model_xml(&bytes);
        assert_eq!(xml.matches("<vertex ").count(), 8);
        assert_eq!(xml.matches(" p1=").count(), 10, "{xml}");
        assert!(xml.contains("#FF000080") && xml.contains(expected));
        let read = read_back(&bytes);
        assert_eq!(count_faces(&read), 2);
        assert!(is_closed(&read));
        assert_near(volume_of(&read), 6.0);
    }
}

#[test]
fn a_material_keeps_its_name() {
    let document = document_in(Some(0.001));
    let part = add_part(&document, &meshed_box(1.0, 1.0, 1.0), "part");
    let material = XCAFDocVisMaterial::new();
    material
        .set_common_material(&XCAFDocVisMaterialCommon {
            diffuse_color: *rgba("#204060").rgb(),
            transparency: 0.5,
            ..XCAFDocVisMaterialCommon::default()
        })
        .unwrap();
    let name = HAsciiString::from(AsciiString::new("brass"));
    material.set_raw_name(&Handle::new(name));
    let tool = XCAFDocDocumentTool::vis_material_tool(&main_label(&document)).unwrap();
    let tool = tool.get().unwrap();
    let label = tool
        .add_material_attribute(&Handle::new(material), &AsciiString::new("brass"))
        .unwrap();
    tool.set_shape_material(&part, &label).unwrap();
    let bytes = written(&document);
    assert!(model_xml(&bytes).contains("<base name=\"brass\" displaycolor=\"#20406080\"/>"));

    let target = document_in(Some(0.001));
    let mut reader = Rw3mfCafReader::new();
    reader.set_document(&target).unwrap();
    read_with(&mut reader, &bytes);
    assert_eq!(model_xml(&written(&target)), model_xml(&bytes));
}

/// Two instances with their own colors cannot share an object.
#[test]
fn instances_with_different_colors_are_different_objects() {
    let document = document_in(Some(0.001));
    let part = add_part(&document, &meshed_box(1.0, 1.0, 1.0), "part");
    let handle = shape_tool(&document);
    let tool = handle.get().unwrap();
    let assembly = tool.new_shape().unwrap();
    for hex in ["#FF0000", "#00FF00", "#FF0000"] {
        let place = martensite_tkmath::toploc::Location::default();
        let instance = tool.add_component(&assembly, &part, &place).unwrap();
        paint(&document, &instance, hex);
    }
    tool.update_assemblies().unwrap();
    let xml = model_xml(&written(&document));
    assert_eq!(xml.matches("<object ").count(), 2);
    assert_eq!(xml.matches("<item ").count(), 3);
    assert_eq!(xml.matches("<base ").count(), 2);
}
