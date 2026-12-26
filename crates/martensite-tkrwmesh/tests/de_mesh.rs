//! The shared provider of mesh formats, with a fake format that writes and reads a fixed text.
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationContext, DeConfigurationNode, DeProvider, DeProviderReadStreamList,
    DeProviderReadStreamNode, DeProviderWriteStreamList, DeProviderWriteStreamNode,
    new_configuration_node,
};
use martensite_tkernel::impl_transient;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::osd::{FileSystem as _, InMemoryFileSystem, IosOpenMode};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkernel::tcollection::{AsciiString, ExtendedString};
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkrwmesh::rw_mesh::de_mesh::{RwMeshCafWriter, RwMeshDeFormat, RwMeshDeSection};
use martensite_tkrwmesh::rw_mesh::{
    RwMeshCafReader, RwMeshCafReaderBase, RwMeshCoordinateSystem, RwMeshCoordinateSystemConverter,
    RwMeshInputStream,
};
use std::io::Write;

/// The whole content of a file of the fake format.
const CONTENT: &[u8] = b"fake mesh";

/// A reader that accepts only the fixed text.
#[derive(Default)]
struct FakeMeshReader {
    base: RwMeshCafReaderBase,
}
impl_transient!(FakeMeshReader, "FakeMeshReader", dyn RwMeshCafReader, interfaces: [dyn RwMeshCafReader]);

impl RwMeshCafReader for FakeMeshReader {
    fn caf_base(&self) -> &RwMeshCafReaderBase {
        &self.base
    }
    fn caf_base_mut(&mut self) -> &mut RwMeshCafReaderBase {
        &mut self.base
    }
    fn perform_mesh(
        &mut self,
        stream: &mut dyn RwMeshInputStream,
        _file: &AsciiString,
        _progress: &ProgressRange<'_>,
        _to_probe: bool,
    ) -> Result<bool, Failure> {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).ok();
        Ok(bytes == CONTENT)
    }
}

/// A writer that writes the fixed text and the path it was made for.
struct FakeMeshWriter;

impl RwMeshCafWriter for FakeMeshWriter {
    fn write_stream(
        &self,
        stream: &mut dyn Write,
        _document: &Handle<TDocStdDocument>,
        _file_info: &IndexedDataMap<AsciiString, AsciiString>,
        _progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        Ok(stream.write_all(CONTENT).is_ok())
    }
    fn write_file(
        &self,
        _file: &AsciiString,
        _document: &Handle<TDocStdDocument>,
        _file_info: &IndexedDataMap<AsciiString, AsciiString>,
        _progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure> {
        Ok(false)
    }
}

struct FakeFormat;

impl RwMeshDeFormat for FakeFormat {
    const FORMAT: &'static str = "FAKE";
    const NAME: &'static str = "Fake";
    const PROVIDER: &'static str = "FakeProvider";
    const EXTENSIONS: &'static [&'static str] = &["fake", "fk"];
    const SYSTEM_NOTE: &'static str = "a fake file is always Zup";
    type Reader = FakeMeshReader;
    type Writer = FakeMeshWriter;
    fn new_reader() -> FakeMeshReader {
        FakeMeshReader::default()
    }
    fn new_writer(
        _converter: &RwMeshCoordinateSystemConverter,
        _path: &AsciiString,
    ) -> FakeMeshWriter {
        FakeMeshWriter
    }
    fn check_content(bytes: &[u8]) -> bool {
        bytes.starts_with(b"fake")
    }
}

martensite_tkrwmesh::rw_mesh_de_provider!(
    FakeFormat,
    FakeNode = "FakeNode",
    FakeProvider = "FakeProvider"
);

fn a_box() -> Shape {
    let mut maker =
        martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox::from_sizes(1.0, 2.0, 3.0).unwrap();
    maker.solid().unwrap().into_shape()
}

fn progress() -> ProgressRange<'static> {
    ProgressRange::default()
}

fn provider() -> FakeProvider {
    let node = new_configuration_node(FakeNode::new());
    FakeProvider::with_node(&node.cast::<dyn DeConfigurationNode>())
}

fn document() -> Handle<TDocStdDocument> {
    TDocStdDocument::new(&ExtendedString::new("BinXCAF")).unwrap()
}

fn read_stream(provider: &FakeProvider, bytes: &[u8]) -> bool {
    let files = InMemoryFileSystem::new();
    files.insert(&"a.fake".into(), bytes.to_vec());
    let stream = files.open_istream(&"a.fake".into(), IosOpenMode::IN, 0, None);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut list = DeProviderReadStreamList::default();
    list.append(DeProviderReadStreamNode::new(
        &"a.fake".into(),
        &mut *stream,
    ));
    provider
        .read_document_streams(&mut list, &document(), &progress())
        .unwrap()
}

#[test]
fn the_node_describes_the_format() {
    let node = FakeNode::new();
    assert_eq!(node.get_format().as_bytes(), b"FAKE");
    assert_eq!(node.get_vendor().as_bytes(), b"Martensite");
    let extensions = node.get_extensions();
    let extensions: Vec<_> = extensions.iter().map(|e| e.as_bytes()).collect();
    assert_eq!(extensions, [&b"fake"[..], &b"fk"[..]]);
    assert!(node.check_content(Some(b"fake mesh")) && !node.check_content(Some(b"PK")));
    assert!(!node.check_content(None));
    assert_eq!(provider().get_format().as_bytes(), b"FAKE");
}

#[test]
fn saved_settings_name_the_format_and_load_again() {
    let node = FakeNode::new();
    let changed = RwMeshDeSection {
        system_cs: RwMeshCoordinateSystem::Y_UP,
        read_root_prefix: "root".into(),
        read_memory_limit_mib: 64,
        write_comment: "a comment".into(),
        write_author: "an author".into(),
    };
    *node.internal_parameters.write() = changed.clone();
    let text = String::from_utf8_lossy(node.save().as_bytes()).into_owned();
    assert!(text.contains("Format: Fake\n") && text.contains("a fake file is always Zup"));
    assert!(text.contains("provider.FAKE.Martensite.write.author :\t an author"));
    let other = FakeNode::copied_from(&FakeNode::new());
    let context = DeConfigurationContext::new();
    assert!(context.load_str(&text.as_str().into()).unwrap());
    assert!(other.load(&context));
    assert_eq!(other.internal_parameters.snapshot(), changed);
}

#[test]
fn streams_go_through_the_reader_and_the_writer_of_the_format() {
    let provider = provider();
    let files = InMemoryFileSystem::new();
    let stream = files.open_ostream(&"a.fake".into(), IosOpenMode::OUT);
    let stream = stream.unwrap().unwrap();
    let mut stream = stream.lock().unwrap();
    let mut list = DeProviderWriteStreamList::default();
    list.append(DeProviderWriteStreamNode::new(
        &"a.fake".into(),
        &mut *stream,
    ));
    assert!(
        provider
            .write_shape_streams(&mut list, &a_box(), &progress())
            .unwrap()
    );
    drop(list);
    drop(stream);
    assert_eq!(files.contents(&"a.fake".into()).as_deref(), Some(CONTENT));
    assert!(read_stream(&provider, CONTENT));
    assert!(!read_stream(&provider, b"other"));
}

#[test]
fn a_provider_without_a_node_or_with_a_null_document_does_nothing() {
    let mut shape = Shape::default();
    assert!(
        !FakeProvider::new()
            .read_shape(&"a.fake".into(), &mut shape, &progress())
            .unwrap()
    );
    let empty = Handle::<TDocStdDocument>::default();
    assert!(
        !provider()
            .write_document(&"a.fake".into(), &empty, &progress())
            .unwrap()
    );
    assert!(
        !provider()
            .write_document(&"a.fake".into(), &document(), &progress())
            .unwrap()
    );
}
