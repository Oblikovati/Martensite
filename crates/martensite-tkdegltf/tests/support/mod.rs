//! Documents, transfers in memory and mesh measures for the suites.
pub mod memory_stream;

use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkdegltf::rw_gltf::{RwGltfCafReader, RwGltfCafWriter};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::{AsciiString, ExtendedString};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tklcaf::tdata_std::TDataStdName;
use martensite_tklcaf::tdf::TdfLabel;
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkmath::gp::{Point3, Xyz};
use martensite_tkmath::poly::mesh_purpose;
use martensite_tkmesh::brep_mesh::BRepMeshIncrementalMesh;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
use martensite_tkxcaf::xcaf_doc::{XCAFDocDocumentTool, XCAFDocShapeTool};
use std::collections::HashMap;
use std::io::Cursor;

/// A handle to an exchange document.
pub type Document = Handle<TDocStdDocument>;
/// The file information of a writer.
pub type Information = IndexedDataMap<AsciiString, AsciiString>;
type Triangle = [[f64; 3]; 3];

/// A progress without an indicator.
pub fn progress() -> ProgressRange<'static> {
    ProgressRange::default()
}

/// A document in meters per unit, or without a unit.
pub fn document_in(unit: Option<f64>) -> Document {
    let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF")).unwrap();
    if let Some(unit) = unit {
        XCAFDocDocumentTool::set_length_unit(&document, unit).unwrap();
    }
    document
}

/// The shape tool of a document.
pub fn shape_tool(document: &Document) -> Handle<XCAFDocShapeTool> {
    let main = document.get().unwrap().main().unwrap();
    XCAFDocDocumentTool::shape_tool(&main).unwrap()
}

/// Names a label.
pub fn set_name(label: &TdfLabel, name: &str) {
    TDataStdName::set(label, &ExtendedString::from_utf8(name)).unwrap();
}

/// Adds a shape as one part with a name.
pub fn add_part(document: &Document, shape: &Shape, name: &str) -> TdfLabel {
    let label = shape_tool(document)
        .get()
        .unwrap()
        .add_shape(shape, false, true)
        .unwrap();
    set_name(&label, name);
    label
}

/// Computes the triangulation of a shape.
pub fn meshed(shape: Shape) -> Shape {
    BRepMeshIncrementalMesh::with_shape(&shape, 0.05, false, 0.3, false).unwrap();
    shape
}

/// A box with a corner at the origin and a triangulation.
pub fn meshed_box(x: f64, y: f64, z: f64) -> Shape {
    let solid = BRepPrimAPIMakeBox::from_points(Point3::default(), Point3::new(x, y, z))
        .unwrap()
        .solid()
        .unwrap()
        .into_shape();
    meshed(solid)
}

/// A millimeter document with one named part.
pub fn part_document(shape: &Shape) -> Document {
    let document = document_in(Some(0.001));
    add_part(&document, shape, "part");
    document
}

/// The file that a writer makes of a document.
pub fn write_with(writer: &RwGltfCafWriter, document: &Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    let is_written = writer
        .write_stream(&mut bytes, document, &Information::default(), &progress())
        .unwrap();
    assert!(is_written);
    bytes
}

/// The `.glb` file that a default writer makes of a document.
pub fn written(document: &Document) -> Vec<u8> {
    write_with(&RwGltfCafWriter::new(true), document)
}

/// The JSON text of a `.glb` file, read without the code of the crate.
pub fn json_of_glb(file: &[u8]) -> serde_json::Value {
    let length = u32::from_le_bytes([file[12], file[13], file[14], file[15]]) as usize;
    serde_json::from_slice(&file[20..20 + length]).unwrap()
}

/// The shape that a reader makes of a file.
pub fn read_with(reader: &mut RwGltfCafReader, bytes: &[u8]) -> Shape {
    let mut stream = Cursor::new(bytes.to_vec());
    let is_read = reader
        .perform_stream(&mut stream, &progress(), &"memory".into())
        .unwrap();
    assert!(is_read);
    reader.single_shape().unwrap()
}

/// A shape in millimeters, read without a document.
pub fn read_back(bytes: &[u8]) -> Shape {
    let mut reader = RwGltfCafReader::new();
    reader.set_system_length_unit(0.001);
    read_with(&mut reader, bytes)
}

/// The triangles of all faces, placed and turned as the faces are.
pub fn triangles_of(shape: &Shape) -> Vec<Triangle> {
    let mut triangles = Vec::new();
    let mut explorer = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    while explorer.more() {
        let face = topods::face(explorer.current()).unwrap();
        let (mesh, location) = BRepTool::triangulation(&face, mesh_purpose::NONE).unwrap();
        let mesh = mesh.get().unwrap();
        let trsf = location.transformation();
        let is_turned = face.orientation() == Orientation::Reversed;
        for index in 1..=mesh.nb_triangles() {
            let (a, b, c) = mesh.triangle(index).unwrap().get();
            let [a, b, c] = [a, b, c].map(|node| {
                let point = Xyz::from(mesh.node(node).unwrap().transformed(trsf));
                [point.x(), point.y(), point.z()]
            });
            triangles.push(if is_turned { [a, c, b] } else { [a, b, c] });
        }
        explorer.next().unwrap();
    }
    triangles
}

/// The volume by the divergence theorem.
pub fn volume_of(shape: &Shape) -> f64 {
    let six_fold: f64 = triangles_of(shape)
        .iter()
        .map(|[a, b, c]| {
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum();
    six_fold / 6.0
}

/// True when each edge, by the exact coordinates of its ends, has as many triangles in one
/// direction as in the other.
pub fn is_closed(shape: &Shape) -> bool {
    let key = |point: [f64; 3]| point.map(|value| (value + 0.0).to_bits());
    let mut balance: HashMap<_, i32> = HashMap::new();
    for [a, b, c] in triangles_of(shape) {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            *balance.entry((key(from), key(to))).or_default() += 1;
            *balance.entry((key(to), key(from))).or_default() -= 1;
        }
    }
    !balance.is_empty() && balance.values().all(|count| *count == 0)
}

/// The bounds of the triangles of a shape.
pub fn bounds(shape: &Shape) -> [[f64; 3]; 2] {
    let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for point in triangles_of(shape).iter().flatten() {
        for axis in 0..3 {
            bounds[0][axis] = bounds[0][axis].min(point[axis]);
            bounds[1][axis] = bounds[1][axis].max(point[axis]);
        }
    }
    bounds
}

/// Checks a value within a relative error.
pub fn assert_near(value: f64, expected: f64, relative: f64) {
    let error = (value - expected).abs();
    assert!(
        error <= relative * expected.abs().max(1.0),
        "{value} is not {expected}"
    );
}
