//! Documents, transfers in memory and mesh measures for the suites.
pub mod memory_stream;

use flate2::read::DeflateDecoder;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape};
use martensite_tkde3mf::rw_3mf::{Rw3mfCafReader, Rw3mfCafWriter};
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
use std::io::{Cursor, Read as _};

/// A handle to an exchange document.
pub type Document = Handle<TDocStdDocument>;
/// The file information of a writer.
pub type Information = IndexedDataMap<AsciiString, AsciiString>;
type Triangle = [[f64; 3]; 3];

/// The text of a kernel string.
pub fn text_of(text: &AsciiString) -> String {
    String::from_utf8_lossy(text.as_bytes()).into_owned()
}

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

/// The label of the tools of a document.
pub fn main_label(document: &Document) -> TdfLabel {
    document.get().unwrap().main().unwrap()
}

/// The shape tool of a document.
pub fn shape_tool(document: &Document) -> Handle<XCAFDocShapeTool> {
    XCAFDocDocumentTool::shape_tool(&main_label(document)).unwrap()
}

/// Names a label.
pub fn set_name(label: &TdfLabel, name: &str) {
    TDataStdName::set(label, &ExtendedString::from_utf8(name)).unwrap();
}

/// Adds a shape as one part with a name.
pub fn add_part(document: &Document, shape: &Shape, name: &str) -> TdfLabel {
    let tool = shape_tool(document);
    let label = tool.get().unwrap().add_shape(shape, false, true).unwrap();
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

/// The package that a writer makes of a document.
pub fn write_with(writer: &Rw3mfCafWriter, document: &Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    let is_written = writer
        .write_stream(&mut bytes, document, &Information::default(), &progress())
        .unwrap();
    assert!(is_written);
    bytes
}

/// The package that a default writer makes of a document.
pub fn written(document: &Document) -> Vec<u8> {
    write_with(&Rw3mfCafWriter::new(), document)
}

/// The XML of the model, taken from the archive without the code of the crate: the local headers
/// follow one another and the model is the last part.
pub fn model_xml(package: &[u8]) -> String {
    let name = b"3D/3dmodel.model";
    let at = package
        .windows(name.len())
        .position(|window| window == name)
        .unwrap();
    let mut text = String::new();
    DeflateDecoder::new(&package[at + name.len()..])
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// A stored (not compressed) package around a model text, with the CRC of the archive.
pub fn package_of(model: &str) -> Vec<u8> {
    let links = "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>\
        <Relationship Id='r' Target='/3D/3dmodel.model' \
        Type='http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel'/></Relationships>";
    let (mut bytes, mut directory) = (Vec::new(), Vec::new());
    for (name, text) in [("_rels/.rels", links), ("3D/3dmodel.model", model)] {
        let mut crc = flate2::Crc::new();
        crc.update(text.as_bytes());
        let mut fields = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        fields.extend_from_slice(&crc.sum().to_le_bytes());
        fields.extend_from_slice(&(text.len() as u32).to_le_bytes());
        fields.extend_from_slice(&(text.len() as u32).to_le_bytes());
        fields.extend_from_slice(&[name.len() as u8, 0, 0, 0]);
        directory.extend_from_slice(b"PK\x01\x02\x14\0");
        directory.extend_from_slice(&fields);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(b"PK\x03\x04");
        bytes.extend_from_slice(&fields);
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(text.as_bytes());
    }
    let start = bytes.len() as u32;
    bytes.extend_from_slice(&directory);
    bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0\x02\0\x02\0");
    bytes.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&start.to_le_bytes());
    bytes.extend_from_slice(&[0, 0]);
    bytes
}

/// The shape that a reader makes of a package.
pub fn read_with(reader: &mut Rw3mfCafReader, bytes: &[u8]) -> Shape {
    let is_read = reader
        .perform_stream(
            &mut Cursor::new(bytes.to_vec()),
            &progress(),
            &"memory".into(),
        )
        .unwrap();
    assert!(is_read);
    reader.single_shape().unwrap()
}

/// A shape in millimeters, read without a document.
pub fn read_back(bytes: &[u8]) -> Shape {
    let mut reader = Rw3mfCafReader::new();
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
        for index in 1..=mesh.nb_triangles() {
            let (a, b, c) = mesh.triangle(index).unwrap().get();
            let corners = [a, b, c].map(|node| {
                let point = Xyz::from(mesh.node(node).unwrap().transformed(trsf));
                [point.x(), point.y(), point.z()]
            });
            let [a, b, c] = corners;
            let is_turned = face.orientation() == Orientation::Reversed;
            triangles.push(if is_turned { [a, c, b] } else { corners });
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

/// True when each edge of a shape, by the exact coordinates of its ends, has as many triangles in
/// one direction as in the other.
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

/// The number of faces of a shape.
pub fn count_faces(shape: &Shape) -> usize {
    let mut explorer = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut count = 0;
    while explorer.more() {
        count += 1;
        explorer.next().unwrap();
    }
    count
}

/// Checks a value within a relative roundoff.
pub fn assert_near(value: f64, expected: f64) {
    let error = (value - expected).abs();
    assert!(
        error <= 1e-12 * expected.abs().max(1.0),
        "{value} is not {expected}"
    );
}
