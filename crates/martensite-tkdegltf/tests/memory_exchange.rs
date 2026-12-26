//! glTF from and to memory.
//! The same tests run natively and in wasm32, where `tests/wasm_exchange` includes this file (#689).
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationNode, DeProviderReadStreamList, DeProviderReadStreamNode,
    DeProviderWriteStreamList, DeProviderWriteStreamNode, DeWrapper, new_configuration_node,
};
use martensite_tkdegltf::de_gltf::DeGltfConfigurationNode;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::osd::{FileSystem as _, InMemoryFileSystem, IosOpenMode};
use martensite_tkmesh::brep_mesh::BRepMeshIncrementalMesh;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_gprop::BRepGProp;

fn wrapper() -> DeWrapper {
    let wrapper = DeWrapper::new();
    let node = new_configuration_node(DeGltfConfigurationNode::new());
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
    let stream = files.open_ostream(&"box.glb".into(), IosOpenMode::OUT);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut streams = DeProviderWriteStreamList::default();
    streams.append(DeProviderWriteStreamNode::new(
        &"box.glb".into(),
        &mut *stream,
    ));
    let progress = ProgressRange::default();
    let is_written = wrapper().write_shape_streams(&mut streams, &box_1_2_3(), &progress);
    assert!(is_written.unwrap());
    files
}

fn read_box(files: &InMemoryFileSystem) -> Shape {
    let stream = files.open_istream(&"box.glb".into(), IosOpenMode::IN, 0, None);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut streams = DeProviderReadStreamList::default();
    streams.append(DeProviderReadStreamNode::new(
        &"box.glb".into(),
        &mut *stream,
    ));
    let mut shape = Shape::default();
    let is_read = wrapper().read_shape_streams(&mut streams, &mut shape, &ProgressRange::default());
    assert!(is_read.unwrap());
    shape
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_box_goes_through_streams_in_memory() {
    let shape = read_box(&written_box());
    let mut properties = Default::default();
    BRepGProp::volume_properties(&shape, &mut properties, false, false, false).unwrap();
    let volume = properties.mass();
    assert!((volume - 6.0).abs() < 1.0e-6, "{volume}");
}
