//! Solids written and read again: the same volume, closed, in meters and Y up.
use crate::support::*;
use martensite_tkbrep::topods::Shape;
use martensite_tkdegltf::rw_gltf::{RwGltfCafReader, RwGltfCafWriter};
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeCone, BRepPrimAPIMakeCylinder, BRepPrimAPIMakeSphere, BRepPrimAPIMakeTorus,
};
use martensite_tkrwmesh::rw_mesh::{RwMeshCafReader as _, RwMeshCoordinateSystem};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape as _;
use std::f64::consts::PI;

/// Positions are single floats in meters, so a millimeter body keeps about 7 digits.
const FLOAT_ROUNDOFF: f64 = 1e-6;

/// A reader into a Z up millimeter system, the system of the documents that were written.
fn read_z_up(bytes: &[u8]) -> Shape {
    let mut reader = RwGltfCafReader::new();
    reader.set_system_length_unit(0.001);
    reader.set_system_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
    read_with(&mut reader, bytes)
}

/// The round trip of a solid in both forms of the file: closed, with the volume of its mesh.
fn assert_round_trip(solid: &Shape) -> f64 {
    let document = part_document(solid);
    let mut volumes = Vec::new();
    for is_binary in [true, false] {
        let read = read_z_up(&write_with(&RwGltfCafWriter::new(is_binary), &document));
        assert!(is_closed(&read), "binary: {is_binary}");
        assert_near(volume_of(&read), volume_of(solid), FLOAT_ROUNDOFF);
        volumes.push(volume_of(&read));
    }
    assert_eq!(volumes[0], volumes[1], "both forms store the same floats");
    volumes[0]
}

#[test]
fn a_box_keeps_its_exact_volume_and_its_bounds() {
    let solid = meshed_box(10.0, 20.0, 30.0);
    assert_near(assert_round_trip(&solid), 6000.0, FLOAT_ROUNDOFF);
    let found = bounds(&read_z_up(&written(&part_document(&solid))));
    for (value, wanted) in found
        .iter()
        .flatten()
        .zip([0.0, 0.0, 0.0, 10.0, 20.0, 30.0])
    {
        assert!((value - wanted).abs() < 1e-5, "{found:?}");
    }
}

/// The file is in meters and Y up: Z of the document is Y of the file, and Y is minus Z.
#[test]
fn the_file_is_in_meters_and_y_up() {
    let json = json_of_glb(&written(&part_document(&meshed_box(10.0, 20.0, 30.0))));
    let accessor = &json["accessors"][0];
    let floats = |key: &str| -> Vec<f32> {
        accessor[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect()
    };
    assert_eq!(floats("min"), [0.0, 0.0, -0.02]);
    assert_eq!(floats("max"), [0.01, 0.03, 0.0]);
    assert_eq!(accessor["count"], 8, "the box has shared vertices");
}

#[test]
fn seams_and_poles_are_closed() {
    let mut cylinder = BRepPrimAPIMakeCylinder::new(5.0, 10.0);
    let volume = assert_round_trip(&meshed(cylinder.shape().unwrap().clone()));
    assert!(
        volume < 250.0 * PI && volume > 0.95 * 250.0 * PI,
        "{volume}"
    );
    let mut sphere = BRepPrimAPIMakeSphere::new(5.0).unwrap();
    let volume = assert_round_trip(&meshed(sphere.shape().unwrap().clone()));
    let exact = 4.0 / 3.0 * PI * 125.0;
    assert!(volume < exact && volume > 0.95 * exact, "{volume}");
    let mut cone = BRepPrimAPIMakeCone::new(5.0, 0.0, 10.0).unwrap();
    assert_round_trip(&meshed(cone.shape().unwrap().clone()));
    let mut torus = BRepPrimAPIMakeTorus::new(10.0, 3.0).unwrap();
    let volume = assert_round_trip(&meshed(torus.shape().unwrap().clone()));
    let exact = 2.0 * PI * PI * 10.0 * 9.0;
    assert!(volume < exact && volume > 0.95 * exact, "{volume}");
}

/// A mesh that was read has no edges, so its file vertices are joined by their coordinates.
#[test]
fn a_file_that_was_read_is_written_again_with_the_same_bytes() {
    let first = written(&part_document(&meshed_box(1.0, 2.0, 3.0)));
    let mut reader = RwGltfCafReader::new();
    let read = read_with(&mut reader, &first);
    let document = document_in(Some(1.0));
    add_part(&document, &read, "part");
    let mut writer = RwGltfCafWriter::new(true);
    let mut converter = martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystemConverter::new();
    converter.set_input_coordinate_system_kind(RwMeshCoordinateSystem::GLTF);
    writer.set_coordinate_system_converter(&converter);
    assert_eq!(write_with(&writer, &document), first);
}

#[test]
fn the_same_document_gives_the_same_bytes() {
    let document = part_document(&meshed_box(1.0, 2.0, 3.0));
    assert_eq!(written(&document), written(&document));
    let text = write_with(&RwGltfCafWriter::new(false), &document);
    assert!(text.starts_with(b"{\"accessors\":"));
}
