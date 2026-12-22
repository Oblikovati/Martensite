//! PLY from and to memory.
//! The same tests run natively and in wasm32, where `tests/wasm_exchange` includes this file (#689).
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationNode, DeProviderWriteStreamList, DeProviderWriteStreamNode, DeWrapper,
    new_configuration_node,
};
use martensite_tkdeply::de_ply::DePlyConfigurationNode;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::osd::{FileSystem as _, InMemoryFileSystem, IosOpenMode};
use martensite_tkmesh::brep_mesh::BRepMeshIncrementalMesh;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;

fn wrapper() -> DeWrapper {
    let wrapper = DeWrapper::new();
    let node = new_configuration_node(DePlyConfigurationNode::new());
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
    let stream = files.open_ostream(&"box.ply".into(), IosOpenMode::OUT);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut streams = DeProviderWriteStreamList::default();
    streams.append(DeProviderWriteStreamNode::new(
        &"box.ply".into(),
        &mut *stream,
    ));
    let progress = ProgressRange::default();
    let is_written = wrapper().write_shape_streams(&mut streams, &box_1_2_3(), &progress);
    assert!(is_written.unwrap());
    files
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_box_is_written_to_a_stream_in_memory() {
    let bytes = written_box().contents(&"box.ply".into()).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.starts_with("ply\nformat ascii 1.0\n"), "{text}");
    assert!(text.contains("element vertex 24\n") && text.contains("element face 12\n"));
    let records = text.split_once("end_header\n").unwrap().1.lines().count();
    assert_eq!(records, 24 + 12);
}
