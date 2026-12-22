//! STL from and to memory.
//! The same tests run natively and in wasm32, where `tests/wasm_exchange` includes this file (#689).
use martensite_tkbrep::topods::Shape;
use martensite_tkbrep::{brep::BRepTool, topexp::Explorer, topods};
use martensite_tkde::de::{
    DeConfigurationNode, DeProviderReadStreamList, DeProviderReadStreamNode,
    DeProviderWriteStreamList, DeProviderWriteStreamNode, DeWrapper, new_configuration_node,
};
use martensite_tkdestl::de_stl::DeStlConfigurationNode;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::osd::{FileSystem as _, InMemoryFileSystem, IosOpenMode};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::poly::mesh_purpose;
use martensite_tkmesh::brep_mesh::BRepMeshIncrementalMesh;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;

fn wrapper() -> DeWrapper {
    let wrapper = DeWrapper::new();
    let node = new_configuration_node(DeStlConfigurationNode::new());
    assert!(wrapper.bind(&node.cast::<dyn DeConfigurationNode>()));
    wrapper
}

fn box_1_2_3() -> Shape {
    let mut maker = BRepPrimAPIMakeBox::from_sizes(1.0, 2.0, 3.0).unwrap();
    let shape = maker.solid().unwrap().into_shape();
    BRepMeshIncrementalMesh::with_shape(&shape, 0.1, false, 0.5, false).unwrap();
    shape
}

fn written_box() -> InMemoryFileSystem {
    let files = InMemoryFileSystem::new();
    let stream = files.open_ostream(&"box.stl".into(), IosOpenMode::OUT);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut streams = DeProviderWriteStreamList::default();
    streams.append(DeProviderWriteStreamNode::new(
        &"box.stl".into(),
        &mut *stream,
    ));
    let progress = ProgressRange::default();
    let is_written = wrapper().write_shape_streams(&mut streams, &box_1_2_3(), &progress);
    assert!(is_written.unwrap());
    files
}

fn read_box(files: &InMemoryFileSystem) -> Shape {
    let stream = files.open_istream(&"box.stl".into(), IosOpenMode::IN, 0, None);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut streams = DeProviderReadStreamList::default();
    streams.append(DeProviderReadStreamNode::new(
        &"box.stl".into(),
        &mut *stream,
    ));
    let mut shape = Shape::default();
    let is_read = wrapper().read_shape_streams(&mut streams, &mut shape, &ProgressRange::default());
    assert!(is_read.unwrap());
    shape
}

fn triangle_count(shape: &Shape) -> i32 {
    let mut faces = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut count = 0;
    while faces.more() {
        let face = topods::face(faces.current()).unwrap();
        let (mesh, _) = BRepTool::triangulation(&face, mesh_purpose::NONE).unwrap();
        count += mesh.get().map_or(0, |mesh| mesh.nb_triangles());
        faces.next().unwrap();
    }
    count
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_box_goes_through_streams_in_memory() {
    assert_eq!(triangle_count(&read_box(&written_box())), 12);
}
