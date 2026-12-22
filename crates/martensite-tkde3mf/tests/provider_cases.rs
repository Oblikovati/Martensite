//! The provider: files and streams, shapes and documents, alone and through the wrapper.
use crate::support::memory_stream::{memory_istream, memory_ostream};
use crate::support::*;
use martensite_tkbrep::topods::Shape;
use martensite_tkde::de::{
    DeConfigurationNode, DeProvider, DeProviderReadStreamList, DeProviderReadStreamNode,
    DeProviderWriteStreamList, DeProviderWriteStreamNode, DeWorkSession, DeWrapper,
    new_configuration_node,
};
use martensite_tkde3mf::de_3mf::{De3mfConfigurationNode, De3mfProvider};
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkxcaf::xcaf_doc::XCAFDocShapeTool;

type NodeHandle = Handle<De3mfConfigurationNode>;

fn new_node() -> NodeHandle {
    new_configuration_node(De3mfConfigurationNode::new())
}

fn provider_of(node: &NodeHandle) -> De3mfProvider {
    De3mfProvider::with_node(&node.cast())
}

fn write_shape(provider: &dyn DeProvider, shape: &Shape) -> Vec<u8> {
    let (mut stream, bytes) = memory_ostream();
    let mut list = DeProviderWriteStreamList::default();
    list.append(DeProviderWriteStreamNode::new(&"a.3mf".into(), &mut stream));
    let is_written = provider.write_shape_streams(&mut list, shape, &progress());
    drop(list);
    assert!(is_written.unwrap());
    bytes.contents()
}

fn read_document(provider: &dyn DeProvider, bytes: &[u8], document: &Document) -> bool {
    let mut stream = memory_istream(bytes);
    let mut list = DeProviderReadStreamList::default();
    list.append(DeProviderReadStreamNode::new(&"a.3mf".into(), &mut stream));
    provider
        .read_document_streams(&mut list, document, &progress())
        .unwrap()
}

#[test]
fn the_provider_and_its_node_are_send_and_sync() {
    fn assert_shared<T: Send + Sync>() {}
    assert_shared::<De3mfProvider>();
    assert_shared::<De3mfConfigurationNode>();
}

#[test]
fn streams_have_the_settings_of_the_node() {
    let node = new_node();
    {
        let mut parameters = node.get().unwrap().internal_parameters.write();
        parameters.write_author = "Somebody".into();
        parameters.write_comment = "A box".into();
    }
    let provider = provider_of(&node);
    let bytes = write_shape(&provider, &meshed_box(1.0, 2.0, 3.0));
    let xml = model_xml(&bytes);
    assert!(xml.contains("<metadata name=\"Designer\">Somebody</metadata>"));
    assert!(xml.contains("<metadata name=\"Description\">A box</metadata>"));
    assert!(xml.contains("unit=\"millimeter\""));
    let document = document_in(None);
    assert!(read_document(&provider, &bytes, &document));
    let labels = shape_tool(&document).get().unwrap().get_free_shapes();
    assert_eq!(labels.unwrap().len(), 1);
}

#[test]
fn the_global_length_unit_is_that_of_the_file_and_of_the_shape() {
    let node = new_node();
    let mut global = node
        .get()
        .unwrap()
        .configuration_node_base()
        .global_parameters();
    global.length_unit = 25.4;
    global.system_unit = 25.4;
    node.get()
        .unwrap()
        .configuration_node_base()
        .set_global_parameters(global);
    let provider = provider_of(&node);
    let bytes = write_shape(&provider, &meshed_box(1.0, 2.0, 3.0));
    let xml = model_xml(&bytes);
    assert!(
        xml.contains("unit=\"inch\"") && xml.contains("z=\"3\""),
        "{xml}"
    );
    let mut stream = memory_istream(&bytes);
    let mut list = DeProviderReadStreamList::default();
    list.append(DeProviderReadStreamNode::new(&"a.3mf".into(), &mut stream));
    let mut shape = Shape::default();
    let is_read = provider.read_shape_streams(&mut list, &mut shape, &progress());
    assert!(is_read.unwrap());
    assert_near(volume_of(&shape), 6.0);
}

#[test]
fn the_wrapper_finds_the_format_by_extension_and_by_content() {
    let wrapper = DeWrapper::new();
    assert!(wrapper.bind(&new_node().cast::<dyn DeConfigurationNode>()));
    let path = std::env::temp_dir().join(format!("tkde3mf-{}-wrapper.3MF", std::process::id()));
    let file = AsciiString::new(path.to_str().unwrap());
    let is_written = wrapper.write_shape(&file, &meshed_box(2.0, 2.0, 2.0), &progress());
    let mut shape = Shape::default();
    let is_read = wrapper.read_shape(&file, &mut shape, &progress());
    std::fs::remove_file(&path).unwrap();
    assert!(is_written.unwrap() && is_read.unwrap());
    assert_near(volume_of(&shape), 8.0);
}

#[test]
fn a_provider_without_a_node_or_a_document_does_nothing() {
    let mut shape = Shape::default();
    let bare = De3mfProvider::new();
    assert!(
        !bare
            .read_shape(&"a.3mf".into(), &mut shape, &progress())
            .unwrap()
    );
    let provider = provider_of(&new_node());
    assert!(!read_document(&provider, b"PK", &Document::default()));
    let mut empty = DeProviderReadStreamList::default();
    assert!(
        !provider
            .read_shape_streams(&mut empty, &mut shape, &progress())
            .unwrap()
    );
}

/// The volume of the free shapes of a document.
fn document_volume(document: &Document) -> f64 {
    let handle = shape_tool(document);
    let labels = handle.get().unwrap().get_free_shapes().unwrap();
    labels
        .iter()
        .map(|label| {
            let mut shape = Shape::default();
            XCAFDocShapeTool::get_shape(label, &mut shape).unwrap();
            volume_of(&shape)
        })
        .sum()
}

/// Each file transfer, with and without a work session, carries the same box.
#[test]
fn files_carry_shapes_and_documents_with_and_without_a_session() {
    let provider = provider_of(&new_node());
    let mut session = DeWorkSession::default();
    let path = std::env::temp_dir().join(format!("tkde3mf-{}-all.3mf", std::process::id()));
    let file = AsciiString::new(path.to_str().unwrap());
    let solid = meshed_box(1.0, 2.0, 3.0);
    let source = part_document(&solid);
    let (first, second) = (document_in(None), document_in(None));
    let (mut third, mut fourth) = (Shape::default(), Shape::default());
    let done = [
        provider.write_document(&file, &source, &progress()),
        provider.read_document(&file, &first, &progress()),
        provider.write_document_with_session(&file, &source, &mut session, &progress()),
        provider.read_document_with_session(&file, &second, &mut session, &progress()),
        provider.write_shape(&file, &solid, &progress()),
        provider.read_shape(&file, &mut third, &progress()),
        provider.write_shape_with_session(&file, &solid, &mut session, &progress()),
        provider.read_shape_with_session(&file, &mut fourth, &mut session, &progress()),
    ];
    std::fs::remove_file(&path).unwrap();
    assert!(done.into_iter().all(Result::unwrap));
    for volume in [
        document_volume(&first),
        document_volume(&second),
        volume_of(&third),
        volume_of(&fourth),
    ] {
        assert_near(volume, 6.0);
    }
}

/// The stream transfers with a work session, and that of a document without one.
#[test]
fn streams_carry_shapes_and_documents_with_a_session() {
    let provider = provider_of(&new_node());
    let mut session = DeWorkSession::default();
    let solid = meshed_box(1.0, 2.0, 3.0);
    let source = part_document(&solid);
    let written = |write: &mut dyn FnMut(&mut DeProviderWriteStreamList<'_>) -> bool| {
        let (mut stream, bytes) = memory_ostream();
        let mut list = DeProviderWriteStreamList::default();
        list.append(DeProviderWriteStreamNode::new(&"a.3mf".into(), &mut stream));
        assert!(write(&mut list));
        drop(list);
        bytes.contents()
    };
    let plain = written(&mut |list| {
        let done = provider.write_document_streams(list, &source, &progress());
        done.unwrap()
    });
    let with_session = written(&mut |list| {
        let done =
            provider.write_document_streams_with_session(list, &source, &mut session, &progress());
        done.unwrap()
    });
    assert_eq!(plain, with_session);
    let bytes = written(&mut |list| {
        let done =
            provider.write_shape_streams_with_session(list, &solid, &mut session, &progress());
        done.unwrap()
    });
    let target = document_in(None);
    let mut shape = Shape::default();
    for reads_shape in [false, true] {
        let mut stream = memory_istream(&bytes);
        let mut list = DeProviderReadStreamList::default();
        list.append(DeProviderReadStreamNode::new(&"a.3mf".into(), &mut stream));
        let done = if reads_shape {
            provider.read_shape_streams_with_session(
                &mut list,
                &mut shape,
                &mut session,
                &progress(),
            )
        } else {
            provider.read_document_streams_with_session(
                &mut list,
                &target,
                &mut session,
                &progress(),
            )
        };
        assert!(done.unwrap());
    }
    assert_near(volume_of(&shape), 6.0);
    assert_near(document_volume(&target), 6.0);
}
