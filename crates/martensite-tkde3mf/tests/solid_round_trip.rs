//! Solids written and read again: the same volume, and closed with shared vertices.
use crate::support::*;
use martensite_tkbo::brep_algo_api::BRepAlgoAPICut;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::{Axis2, Direction3, Point3};
use martensite_tkmath::poly::mesh_purpose;
use martensite_tkprim::brep_prim_api::{
    BRepPrimAPIMakeCone, BRepPrimAPIMakeCylinder, BRepPrimAPIMakeSphere, BRepPrimAPIMakeTorus,
};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape as _;
use std::collections::HashSet;
use std::f64::consts::PI;

/// The nodes and the triangles of the single face that an object without colors becomes.
fn mesh_size(shape: &Shape) -> (i32, i32) {
    let explorer = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let face = topods::face(explorer.current()).unwrap();
    let (mesh, _) = BRepTool::triangulation(&face, mesh_purpose::NONE).unwrap();
    let mesh = mesh.get().unwrap();
    (mesh.nb_nodes(), mesh.nb_triangles())
}

/// Each edge once in each direction, by the vertex indices of the file and not by coordinates.
fn assert_manifold_by_index(shape: &Shape) {
    let explorer = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let face = topods::face(explorer.current()).unwrap();
    let (mesh, _) = BRepTool::triangulation(&face, mesh_purpose::NONE).unwrap();
    let mesh = mesh.get().unwrap();
    let mut edges = HashSet::new();
    for index in 1..=mesh.nb_triangles() {
        let (a, b, c) = mesh.triangle(index).unwrap().get();
        for edge in [(a, b), (b, c), (c, a)] {
            assert!(
                edges.insert(edge),
                "edge {edge:?} has two triangles on a side"
            );
        }
    }
    assert!(edges.iter().all(|(from, to)| edges.contains(&(*to, *from))));
}

/// The round trip of a solid; `handles` is its genus, for the Euler number of the mesh.
fn assert_round_trip(solid: &Shape, handles: i32) -> f64 {
    let bytes = written(&part_document(solid));
    assert!(model_xml(&bytes).contains("type=\"model\""));
    let read = read_back(&bytes);
    assert_eq!(count_faces(&read), 1);
    assert_manifold_by_index(&read);
    let (nodes, triangles) = mesh_size(&read);
    assert_eq!(nodes - triangles / 2, 2 - 2 * handles, "Euler number");
    let volume = volume_of(&read);
    assert_near(volume, volume_of(solid));
    volume
}

/// A chord mesh is inside a convex solid, and near it for the deflection of the fixtures.
fn assert_near_below(volume: f64, exact: f64) {
    assert!(
        volume < exact && volume > 0.95 * exact,
        "{volume} for a solid of {exact}"
    );
}

#[test]
fn a_box_has_eight_vertices_and_its_exact_volume() {
    let solid = meshed_box(10.0, 20.0, 30.0);
    assert_near(assert_round_trip(&solid, 0), 6000.0);
    let read = read_back(&written(&part_document(&solid)));
    assert_eq!(mesh_size(&read), (8, 12));
}

#[test]
fn seams_and_poles_are_closed() {
    let mut cylinder = BRepPrimAPIMakeCylinder::new(5.0, 10.0);
    let volume = assert_round_trip(&meshed(cylinder.shape().unwrap().clone()), 0);
    assert_near_below(volume, 250.0 * PI);
    let mut sphere = BRepPrimAPIMakeSphere::new(5.0).unwrap();
    let volume = assert_round_trip(&meshed(sphere.shape().unwrap().clone()), 0);
    assert_near_below(volume, 4.0 / 3.0 * PI * 125.0);
    let mut cone = BRepPrimAPIMakeCone::new(5.0, 0.0, 10.0).unwrap();
    let volume = assert_round_trip(&meshed(cone.shape().unwrap().clone()), 0);
    assert_near_below(volume, 250.0 / 3.0 * PI);
    let mut torus = BRepPrimAPIMakeTorus::new(10.0, 3.0).unwrap();
    assert_round_trip(&meshed(torus.shape().unwrap().clone()), 1);
}

#[test]
fn a_plate_with_a_hole_is_closed() {
    let plate = meshed_box(20.0, 20.0, 5.0);
    let axes = Axis2::new(
        Point3::new(10.0, 10.0, -1.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let mut drill = BRepPrimAPIMakeCylinder::with_axes(axes, 4.0, 7.0);
    let cut = BRepAlgoAPICut::from_shapes(&plate, drill.shape().unwrap()).unwrap();
    let solid = meshed(cut.shape().to_shape());
    let volume = assert_round_trip(&solid, 1);
    let exact = 2000.0 - 80.0 * PI;
    assert!(volume > exact && volume < 1.02 * exact, "{volume}");
}

/// A mesh from a file has no edges, so only its coordinates can join it.
#[test]
fn a_mesh_that_was_read_is_written_again_with_the_same_bytes() {
    let first = written(&part_document(&meshed_box(1.0, 2.0, 3.0)));
    let second = written(&part_document(&read_back(&first)));
    assert_eq!(model_xml(&first), model_xml(&second));
    assert_eq!(first, second);
}

/// Two closed cubes that touch along an edge must not be joined there: four triangles would then
/// share the edge.
#[test]
fn loose_closed_meshes_that_touch_stay_apart() {
    let cube = |at: f64| -> String {
        (0..8)
            .map(|corner| {
                let place = |bit: i32| at + f64::from(corner >> bit & 1);
                format!(
                    "<vertex x='{}' y='{}' z='{}'/>",
                    place(0),
                    place(1),
                    f64::from(corner >> 2 & 1)
                )
            })
            .collect()
    };
    let faces = [
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6],
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3],
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5],
    ];
    let sides: String = [0, 8]
        .iter()
        .flat_map(|first| faces.map(|face| face.map(|corner| corner + first)))
        .map(|[a, b, c]| format!("<triangle v1='{a}' v2='{b}' v3='{c}'/>"))
        .collect();
    let model = format!(
        "<model xmlns='http://schemas.microsoft.com/3dmanufacturing/core/2015/02'><resources>\
         <object id='1'><mesh><vertices>{}{}</vertices><triangles>{sides}</triangles></mesh>\
         </object></resources><build><item objectid='1'/></build></model>",
        cube(0.0),
        cube(1.0)
    );
    let read = read_back(&package_of(&model));
    assert_near(volume_of(&read), 2.0);
    let again = model_xml(&written(&part_document(&read)));
    assert_eq!(again.matches("<vertex ").count(), 16);
    assert!(again.contains("type=\"model\""));
}
