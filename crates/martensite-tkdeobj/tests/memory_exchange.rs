//! OBJ with its material file and textures from and to memory (#687).
//! The same tests run natively and in wasm32, where `tests/wasm_exchange` includes this file (#689).
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationNode, DeProviderReadStreamList, DeProviderReadStreamNode,
    DeProviderWriteStreamList, DeProviderWriteStreamNode, DeWrapper, new_configuration_node,
};
use martensite_tkdeobj::de_obj::DeObjConfigurationNode;
use martensite_tkdeobj::rw_obj::{RwObjCafReader, RwObjCafWriter};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::osd::{
    FileSystem as _, FileSystemHandle, InMemoryFileSystem, IosOpenMode, SharedIStream,
    SharedOStream,
};
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::{AsciiString, ExtendedString};
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
use martensite_tkxcaf::xcaf_doc::XCAFDocDocumentTool;
use std::sync::Arc;

const OBJ: &[u8] =
    b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl red\nf 1/1 2/2 3/3\n";
const MTL: &[u8] = b"newmtl red\nKd 1 0 0\nmap_Kd maps/wood.png\n";
const PNG: &[u8] = b"\x89PNG\r\n\x1A\n the bytes of an image";

type Document = Handle<TDocStdDocument>;

fn files_of(named: &[(&str, &[u8])]) -> InMemoryFileSystem {
    let files = InMemoryFileSystem::new();
    for (name, bytes) in named {
        files.insert(&AsciiString::new(name), bytes.to_vec());
    }
    files
}

fn textured_model() -> InMemoryFileSystem {
    files_of(&[("m/a.obj", OBJ), ("m/a.mtl", MTL), ("m/maps/wood.png", PNG)])
}

fn handle(files: &InMemoryFileSystem) -> FileSystemHandle {
    Arc::new(files.clone())
}

fn names(files: &InMemoryFileSystem) -> Vec<String> {
    let text = |name: &AsciiString| String::from_utf8_lossy(name.as_bytes()).into_owned();
    files.names().iter().map(text).collect()
}

fn contents(files: &InMemoryFileSystem, name: &str) -> String {
    let bytes = files.contents(&AsciiString::new(name)).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn new_document() -> Document {
    let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF")).unwrap();
    XCAFDocDocumentTool::set_length_unit(&document, 0.001).unwrap();
    document
}

fn reader_of(files: &InMemoryFileSystem, document: &Document) -> RwObjCafReader {
    let mut reader = RwObjCafReader::new();
    reader.set_file_system(&handle(files));
    reader.set_document(document).unwrap();
    reader
}

fn read_model(files: &InMemoryFileSystem, name: &str) -> Document {
    let document = new_document();
    let mut reader = reader_of(files, &document);
    let is_read = reader.perform(&AsciiString::new(name), &ProgressRange::default());
    assert!(is_read.unwrap());
    assert!(reader.missing_external_files().is_empty());
    document
}

fn assert_exported(files: &InMemoryFileSystem, model: &str, materials: &str, texture: &str) {
    assert!(contents(files, model).contains("mtllib b.mtl\n"));
    let statements = contents(files, materials);
    assert!(
        statements.contains("Kd 1.000000 0.000000 0.000000\n"),
        "{statements}"
    );
    assert!(
        statements.contains("map_Kd b_textures/1.png\n"),
        "{statements}"
    );
    assert_eq!(files.contents(&AsciiString::new(texture)).unwrap(), PNG);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_model_with_a_texture_goes_through_a_file_system_in_memory() {
    let document = read_model(&textured_model(), "m/a.obj");
    // The document does not need the files it was read from.
    let written = InMemoryFileSystem::new();
    let mut writer = RwObjCafWriter::new(&AsciiString::new("out/b.obj"));
    writer.set_file_system(&handle(&written));
    let information = IndexedDataMap::default();
    let is_written = writer.perform(&document, &information, &ProgressRange::default());
    assert!(is_written.unwrap());
    let expected = ["out/b.mtl", "out/b.obj", "out/b_textures/1.png"];
    assert_eq!(names(&written), expected);
    assert_exported(&written, "out/b.obj", "out/b.mtl", "out/b_textures/1.png");
    read_model(&written, "out/b.obj");
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_missing_companion_is_named_so_that_the_caller_can_supply_it() {
    let files = files_of(&[("a.obj", OBJ)]);
    let document = new_document();
    let missing_after_probe = || {
        let mut reader = reader_of(&files, &document);
        let is_read = reader.probe_header(&"a.obj".into(), &ProgressRange::default());
        assert!(is_read.unwrap());
        reader.missing_external_files()
    };
    assert_eq!(missing_after_probe(), [AsciiString::new("a.mtl")]);
    files.insert(&"a.mtl".into(), MTL.to_vec());
    assert_eq!(missing_after_probe(), [AsciiString::new("maps/wood.png")]);
    files.insert(&"maps/wood.png".into(), PNG.to_vec());
    assert!(missing_after_probe().is_empty());
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_model_without_its_companions_is_still_read() {
    let document = new_document();
    let mut reader = reader_of(&files_of(&[("a.obj", OBJ)]), &document);
    let is_read = reader.perform(&"a.obj".into(), &ProgressRange::default());
    assert!(is_read.unwrap() && !reader.single_shape().unwrap().is_null());
    assert_eq!(reader.missing_external_files(), [AsciiString::new("a.mtl")]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_disk_and_a_file_system_in_memory_get_the_same_bytes() {
    let document = read_model(&textured_model(), "m/a.obj");
    let folder = std::env::temp_dir().join(format!("tkdeobj-{}-same-bytes", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let files = InMemoryFileSystem::new();
    let information = IndexedDataMap::default();
    let path = AsciiString::new(folder.join("b.obj").to_str().unwrap());
    for on_disk in [true, false] {
        let mut writer = RwObjCafWriter::new(&path);
        if !on_disk {
            writer.set_file_system(&handle(&files));
        }
        let is_written = writer.perform(&document, &information, &ProgressRange::default());
        assert!(is_written.unwrap());
    }
    assert_eq!(files.names().len(), 3);
    for name in names(&files) {
        let expected = std::fs::read(&name).unwrap();
        assert_eq!(
            files.contents(&AsciiString::new(&name)).unwrap(),
            expected,
            "{name}"
        );
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

fn wrapper() -> DeWrapper {
    let wrapper = DeWrapper::new();
    let node = new_configuration_node(DeObjConfigurationNode::new());
    assert!(wrapper.bind(&node.cast::<dyn DeConfigurationNode>()));
    wrapper
}

fn input(files: &InMemoryFileSystem, name: &str) -> SharedIStream {
    let opened = files.open_istream(&AsciiString::new(name), IosOpenMode::IN, 0, None);
    opened.unwrap().unwrap()
}

fn output(files: &InMemoryFileSystem, name: &str) -> SharedOStream {
    let opened = files.open_ostream(&AsciiString::new(name), IosOpenMode::OUT);
    opened.unwrap().unwrap()
}

/// Reads the streams of the textured model through the wrapper; the companions have paths relative
/// to the main one.
fn read_through_streams<T>(read: impl FnOnce(&mut DeProviderReadStreamList<'_>) -> T) -> T {
    let files = textured_model();
    let opened = ["m/a.obj", "m/a.mtl", "m/maps/wood.png"].map(|name| input(&files, name));
    let [mut model, mut materials, mut texture] =
        opened.each_ref().map(|stream| stream.lock().unwrap());
    let mut streams = DeProviderReadStreamList::default();
    streams.append(DeProviderReadStreamNode::new(
        &"m/a.obj".into(),
        &mut *model,
    ));
    streams.append(DeProviderReadStreamNode::new(
        &"a.mtl".into(),
        &mut *materials,
    ));
    streams.append(DeProviderReadStreamNode::new(
        &"maps/wood.png".into(),
        &mut *texture,
    ));
    read(&mut streams)
}

fn document_from_streams() -> Document {
    let document = new_document();
    let is_read = read_through_streams(|streams| {
        wrapper().read_document_streams(streams, &document, &ProgressRange::default())
    });
    assert!(is_read.unwrap());
    document
}

/// Writes a document to the streams of these names; true when the wrapper reports success.
fn write_to_streams(document: &Document, paths: &[&str]) -> (bool, InMemoryFileSystem) {
    let files = InMemoryFileSystem::new();
    let opened: Vec<SharedOStream> = paths.iter().map(|name| output(&files, name)).collect();
    let mut guards: Vec<_> = opened.iter().map(|stream| stream.lock().unwrap()).collect();
    let mut streams = DeProviderWriteStreamList::default();
    for (name, stream) in paths.iter().zip(&mut guards) {
        streams.append(DeProviderWriteStreamNode::new(
            &AsciiString::new(name),
            &mut **stream,
        ));
    }
    let is_written =
        wrapper().write_document_streams(&mut streams, document, &ProgressRange::default());
    (is_written.unwrap(), files)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn the_wrapper_streams_a_model_with_its_companions() {
    let document = document_from_streams();
    let paths = ["b.obj", "b.mtl", "b_textures/1.png"];
    let (is_written, files) = write_to_streams(&document, &paths);
    assert!(is_written);
    assert_exported(&files, "b.obj", "b.mtl", "b_textures/1.png");
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn an_export_without_a_stream_for_a_companion_is_not_a_success() {
    let (is_written, files) = write_to_streams(&document_from_streams(), &["b.obj"]);
    assert!(!is_written);
    assert!(contents(&files, "b.obj").contains("mtllib b.mtl\n"));
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn the_wrapper_streams_a_shape() {
    let mut shape = Shape::default();
    let is_read = read_through_streams(|streams| {
        wrapper().read_shape_streams(streams, &mut shape, &ProgressRange::default())
    });
    assert!(is_read.unwrap() && !shape.is_null());
    let files = InMemoryFileSystem::new();
    let stream = output(&files, "s.obj");
    let mut stream = stream.lock().unwrap();
    let mut streams = DeProviderWriteStreamList::default();
    streams.append(DeProviderWriteStreamNode::new(
        &"s.obj".into(),
        &mut *stream,
    ));
    let is_written = wrapper().write_shape_streams(&mut streams, &shape, &ProgressRange::default());
    assert!(is_written.unwrap());
    assert!(contents(&files, "s.obj").contains("\nf "));
}
