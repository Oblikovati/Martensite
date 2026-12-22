//! Models written by hand: what the core specification allows, and what it refuses.
use super::parse_model;
use crate::rw_3mf::CORE_NAMESPACE;
use crate::rw_3mf::model_unit::ModelUnit;
use crate::rw_3mf::parsed_model::{ObjectContent, ParsedModel};
use martensite_tkernel::quantity::ColorRgba;

const FACE: &str = "<mesh><vertices><vertex x='0' y='0' z='0'/><vertex x='1' y='0' z='0'/>\
    <vertex x=' .5e1 ' y='1' z='0'/></vertices><triangles>TRIANGLES</triangles></mesh>";

fn model_with(attributes: &str, resources: &str, build: &str) -> String {
    format!(
        "<model xmlns='{CORE_NAMESPACE}' {attributes}><resources>{resources}</resources>\
         <build>{build}</build></model>"
    )
}

fn face(triangles: &str) -> String {
    FACE.replace("TRIANGLES", triangles)
}

fn message_of(text: &str) -> String {
    let result: Result<ParsedModel, _> = parse_model(text.as_bytes());
    result.err().unwrap().message().to_string()
}

#[test]
fn units_metadata_and_the_default_unit() {
    let plain = parse_model(model_with("", "", "").as_bytes()).unwrap();
    assert_eq!(plain.unit, ModelUnit::Millimeter);
    let text = format!(
        "<model unit='inch' xmlns='{CORE_NAMESPACE}'><metadata name='Title'>a &lt; b</metadata>\
         <resources/><build/></model>"
    );
    let model = parse_model(text.as_bytes()).unwrap();
    assert_eq!(model.unit, ModelUnit::Inch);
    assert_eq!(model.metadata, [("Title".into(), "a < b".into())]);
    assert!(message_of(&model_with("unit='yard'", "", "")).contains("yard"));
}

#[test]
fn a_triangle_takes_its_own_material_or_that_of_the_object() {
    let resources = format!(
        "<basematerials id='7'><base name='a' displaycolor='#FF0000'/>\
         <base name='b' displaycolor='#00FF0080'/></basematerials>\
         <object id='2' pid='7' pindex='1'>{}</object>",
        face(
            "<triangle v1='0' v2='1' v3='2' p1='0'/><triangle v1='2' v2='1' v3='0'/>\
             <triangle v1='0' v2='1' v3='2' pid='99' p1='0'/>"
        )
    );
    let model = parse_model(model_with("", &resources, "<item objectid='2'/>").as_bytes()).unwrap();
    let ObjectContent::Mesh(mesh) = &model.objects[&2].content else {
        panic!("expected a mesh");
    };
    assert_eq!(mesh.materials, [Some(0), Some(1), None]);
    assert!(model.has_unknown_properties, "group 99 is of an extension");
    assert_eq!(mesh.vertices[2], [5.0, 1.0, 0.0]);
    let clear = ColorRgba::from_hex("#00FF0080", false).unwrap();
    assert!(model.materials[1].color == clear);
}

#[test]
fn optional_extensions_are_passed_and_required_ones_refused() {
    let optional = model_with(
        "xmlns:m='urn:other'",
        &format!(
            "<m:colorgroup id='1'><m:color color='#FF0000'/></m:colorgroup><object id='2'>{}</object>",
            face("<triangle v1='0' v2='1' v3='2' m:x='1'/>")
        ),
        "<item objectid='2'/>",
    );
    assert_eq!(parse_model(optional.as_bytes()).unwrap().items.len(), 1);
    let required = optional.replace("xmlns:m", "requiredextensions='m' xmlns:m");
    assert!(message_of(&required).contains("requires extension m (urn:other)"));
}

#[test]
fn bad_references_and_indices_are_named() {
    let object = |triangles: &str| {
        model_with(
            "",
            &format!("<object id='2'>{}</object>", face(triangles)),
            "",
        )
    };
    assert!(message_of(&object("<triangle v1='0' v2='1' v3='3'/>")).contains("[0, 1, 3]"));
    assert!(message_of(&object("<triangle v1='0' v2='1' v3='1'/>")).contains("[0, 1, 1]"));
    assert!(message_of(&object("<triangle v1='0' v2='1'/>")).contains("no attribute v3"));
    assert!(message_of(&object("<triangle v1='0' v2='1' v3='-2'/>")).contains("-2"));
    assert!(message_of(&model_with("", "", "<item objectid='5'/>")).contains("object 5"));
    let itself = "<object id='3'><components><component objectid='3'/></components></object>";
    assert!(message_of(&model_with("", itself, "")).contains("object 3"));
    assert!(
        message_of(&model_with("", "<object id='4'/>", "")).contains("object 4 has no content")
    );
    let twice = format!(
        "<object id='2'>{0}</object><object id='2'>{0}</object>",
        face("")
    );
    assert!(message_of(&model_with("", &twice, "")).contains("two objects"));
    assert!(message_of("<model/>").contains("no root <model>"));
    let bad_number = model_with("", &format!("<object id='2'>{}</object>", face("")), "")
        .replace("x='1'", "x='inf'");
    assert!(message_of(&bad_number).contains("finite number"));
}

#[test]
fn a_cut_model_is_refused() {
    let whole = model_with("", &format!("<object id='2'>{}</object>", face("")), "");
    let end = whole.find("</mesh>").unwrap();
    assert!(message_of(&whole[..end]).contains("ends inside"));
}

/// Each object has ten of the one before, so twelve levels ask for 10^11 meshes.
#[test]
fn objects_that_multiply_are_refused() {
    let mut resources = format!("<object id='1'>{}</object>", face(""));
    for id in 2..14 {
        let part = format!("<component objectid='{}'/>", id - 1).repeat(10);
        resources += &format!("<object id='{id}'><components>{part}</components></object>");
    }
    assert!(message_of(&model_with("", &resources, "")).contains("components make"));
}
