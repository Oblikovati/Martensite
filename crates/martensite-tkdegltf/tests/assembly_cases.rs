//! Products, instances, names and transforms.
use crate::support::*;
use martensite_tkdegltf::rw_gltf::RwGltfCafReader;
use martensite_tkmath::gp::{self, Transform3, Vector3};
use martensite_tkmath::toploc::Location;
use martensite_tkrwmesh::rw_mesh::{RwMesh, RwMeshCafReader as _, RwMeshCoordinateSystem};
use martensite_tkxcaf::xcaf_doc::XCAFDocShapeTool;

fn moved(x: f64, y: f64, z: f64) -> Location {
    let mut trsf = Transform3::rotation(gp::oz(), std::f64::consts::FRAC_PI_2).unwrap();
    trsf.set_translation_part(Vector3::new(x, y, z));
    Location::new(trsf)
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
    let second = tool
        .add_component(&assembly, &part, &moved(10.0, 0.0, 0.0))
        .unwrap();
    set_name(&second, "turned");
    tool.update_assemblies().unwrap();
    document
}

fn names(json: &serde_json::Value, list: &str) -> Vec<String> {
    let items = json[list].as_array().unwrap();
    items
        .iter()
        .map(|item| item["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn two_instances_have_one_mesh_and_a_node_each() {
    let json = json_of_glb(&written(&two_instances()));
    assert_eq!(json["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(names(&json, "meshes"), ["brick"]);
    // A node takes the name of its instance, which the kernel gives the unnamed one, else that
    // of its product, as the reference writer does.
    let nodes = names(&json, "nodes");
    assert_eq!([nodes[0].as_str(), nodes[2].as_str()], ["wall", "turned"]);
    assert!(!nodes[1].is_empty());
    assert_eq!(json["scenes"][0]["nodes"], serde_json::json!([0]));
    assert_eq!(json["nodes"][0]["children"], serde_json::json!([1, 2]));
    assert_eq!(json["nodes"][1]["mesh"], 0);
    assert_eq!(json["nodes"][2]["mesh"], 0);
    assert!(
        json["nodes"][1].get("matrix").is_none(),
        "the identity is left out"
    );
    // Z up to Y up turns the quarter turn about Z into one about Y; 10 inches are 0.254 m.
    let matrix: Vec<f64> = json["nodes"][2]["matrix"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let wanted = [
        0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.254, 0.0, 0.0, 1.0,
    ];
    for (value, wanted) in matrix.iter().zip(wanted) {
        assert!((value - wanted).abs() < 1e-15, "{matrix:?}");
    }
}

#[test]
fn instances_are_read_as_one_product_placed_twice() {
    let document = document_in(None);
    let mut reader = RwGltfCafReader::new();
    reader.set_system_length_unit(0.0254);
    reader.set_system_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
    reader.set_document(&document).unwrap();
    let read = read_with(&mut reader, &written(&two_instances()));
    assert_near(volume_of(&read), 12.0, 1e-6);
    assert!(is_closed(&read));
    let found = bounds(&read);
    for (value, wanted) in found.iter().flatten().zip([0.0, 0.0, 0.0, 10.0, 2.0, 3.0]) {
        assert!((value - wanted).abs() < 1e-5, "{found:?}");
    }
    let handle = shape_tool(&document);
    let roots = handle.get().unwrap().get_free_shapes().unwrap();
    assert_eq!(roots.len(), 1);
    let mut components = Vec::new();
    XCAFDocShapeTool::get_components(&roots[0], &mut components, false).unwrap();
    assert_eq!(components.len(), 2);
    let mut products = Vec::new();
    for component in &components {
        let mut product = component.clone();
        XCAFDocShapeTool::get_referred_shape(component, &mut product).unwrap();
        products.push(product.clone());
        let name = RwMesh::read_name_attribute(&product).unwrap();
        assert_eq!(name.as_bytes(), b"brick");
    }
    assert!(
        products[0].is_equal(&products[1]),
        "one product for both instances"
    );
    let name = RwMesh::read_name_attribute(&roots[0]).unwrap();
    assert_eq!(name.as_bytes(), b"wall");
}
