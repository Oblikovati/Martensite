//! Colors of the document as materials of the file, and back.
use crate::support::*;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkdegltf::rw_gltf::RwGltfCafReader;
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkxcaf::xcaf_doc::{XCAFDocColorType, XCAFDocDocumentTool};

/// A box whose first face is half transparent red; the other faces have no color.
pub fn painted_box_document() -> Document {
    let document = document_in(Some(0.001));
    let solid = meshed_box(1.0, 1.0, 1.0);
    let part = add_part(&document, &solid, "box");
    let face = Explorer::new(&solid, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let label = shape_tool(&document)
        .get()
        .unwrap()
        .add_sub_shape(&part, face.current())
        .unwrap();
    let main = document.get().unwrap().main().unwrap();
    let tool = XCAFDocDocumentTool::color_tool(&main).unwrap();
    let red = ColorRgba::new(1.0, 0.0, 0.0, 0.5).unwrap();
    tool.get()
        .unwrap()
        .set_color(&label, &red, XCAFDocColorType::ColorSurf)
        .unwrap();
    document
}

#[test]
fn a_face_color_is_a_material_of_its_own_primitive() {
    let bytes = written(&painted_box_document());
    let json = json_of_glb(&bytes);
    let primitives = json["meshes"][0]["primitives"].as_array().unwrap();
    assert_eq!(primitives.len(), 2, "the red face and the rest");
    assert_eq!(primitives[0]["material"], 0);
    assert!(primitives[1].get("material").is_none());
    assert_eq!(
        primitives[0]["attributes"], primitives[1]["attributes"],
        "shared positions"
    );
    let material = &json["materials"][0];
    assert_eq!(
        material["pbrMetallicRoughness"]["baseColorFactor"],
        serde_json::json!([1.0, 0.0, 0.0, 0.5])
    );
    assert_eq!(material["alphaMode"], "BLEND");
    let mut reader = RwGltfCafReader::new();
    let read = read_with(&mut reader, &bytes);
    assert!(
        is_closed(&read),
        "the two primitives join into a closed box"
    );
    assert_near(volume_of(&read), 1e-9, 1e-6);
}
