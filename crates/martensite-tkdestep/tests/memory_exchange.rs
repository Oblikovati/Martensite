//! STEP from and to memory, in one file and in several files (#686, #688).
//! The same tests run natively and in wasm32, where `tests/wasm_exchange` includes this file (#689).
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Compound, Shape};
use martensite_tkde::de::{
    DeConfigurationNode, DeProviderReadStreamList, DeProviderReadStreamNode, DeWrapper,
    new_configuration_node,
};
use martensite_tkdestep::de_step::{DeStepConfigurationNode, StepControlStepModelType};
use martensite_tkdestep::step_control::{StepControlReader, StepControlWriter};
use martensite_tkdestep::stepcaf_control::{STEPCAFControlReader, STEPCAFControlWriter};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::osd::{FileSystem as _, FileSystemHandle, InMemoryFileSystem, IosOpenMode};
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::{AsciiString, ExtendedString};
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use martensite_tkxcaf::xcaf_doc::{XCAFDocDocumentTool, XCAFDocShapeTool};
use martensite_tkxsbase::if_select::IFSelectReturnStatus;
use martensite_tkxsbase::xs_control::XSControlReaderOps as _;
use std::sync::Arc;

type Document = Handle<TDocStdDocument>;

fn box_1_2_3() -> Shape {
    let mut maker = BRepPrimAPIMakeBox::from_sizes(1.0, 2.0, 3.0).unwrap();
    maker.solid().unwrap().into_shape()
}

fn volume(shape: &Shape) -> f64 {
    let mut properties = Default::default();
    BRepGProp::volume_properties(shape, &mut properties, false, false, false).unwrap();
    properties.mass()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_box_goes_through_step_in_memory() {
    let progress = ProgressRange::default();
    let writer = StepControlWriter::new().unwrap();
    let mode = StepControlStepModelType::AS_IS;
    let status = writer
        .transfer(&box_1_2_3(), mode, true, &progress)
        .unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    let mut text = Vec::new();
    let status = writer.write_stream(&mut text).unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    let mut reader = StepControlReader::new().unwrap();
    let status = reader.read_stream("box.stp", &mut text.as_slice()).unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    assert_eq!(reader.transfer_roots(&progress).unwrap(), 1);
    let found = volume(&reader.xs_reader().one_shape());
    assert!((found - 6.0).abs() < 1.0e-9, "{found}");
}

fn new_document() -> Document {
    let document = TDocStdDocument::new(&ExtendedString::new("BinXCAF")).unwrap();
    XCAFDocDocumentTool::set_length_unit(&document, 0.001).unwrap();
    document
}

/// An assembly of one box, which a multi-file export puts in a file of its own.
pub(crate) fn assembly_document() -> Document {
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    builder.add(&mut compound, &box_1_2_3()).unwrap();
    let document = new_document();
    let main = document.get().unwrap().main().unwrap();
    let tool = XCAFDocDocumentTool::shape_tool(&main).unwrap();
    let tool = tool.get().unwrap();
    tool.add_shape(&compound.into(), true, true).unwrap();
    document
}

fn document_volume(document: &Document) -> f64 {
    let main = document.get().unwrap().main().unwrap();
    let tool = XCAFDocDocumentTool::shape_tool(&main).unwrap();
    let roots = tool.get().unwrap().get_free_shapes().unwrap();
    let shapes = roots.iter().map(|label| {
        let mut shape = Shape::default();
        XCAFDocShapeTool::get_shape(label, &mut shape).unwrap();
        volume(&shape)
    });
    shapes.sum()
}

/// The main file `asm/main.stp` and the file of the box, as names.
fn exported_assembly() -> (InMemoryFileSystem, Vec<AsciiString>) {
    let files = InMemoryFileSystem::new();
    let mut writer = STEPCAFControlWriter::new().unwrap();
    writer.set_file_system(&handle(&files));
    let mode = StepControlStepModelType::AS_IS;
    let progress = ProgressRange::default();
    let is_done = writer.transfer_document(&assembly_document(), mode, Some("part_"), &progress);
    assert!(is_done.unwrap());
    let status = writer.write("asm/main.stp").unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    let mut parts = files.names();
    parts.retain(|name| name.as_bytes() != b"asm/main.stp");
    assert_eq!(parts.len(), 1, "the box has a file of its own: {parts:?}");
    assert!(parts[0].as_bytes().starts_with(b"asm/part_"), "{parts:?}");
    (files, parts)
}

fn handle(files: &InMemoryFileSystem) -> FileSystemHandle {
    Arc::new(files.clone())
}

fn reader_on(files: &InMemoryFileSystem) -> STEPCAFControlReader {
    let mut reader = STEPCAFControlReader::new().unwrap();
    reader.set_file_system(&handle(files));
    reader
}

pub(crate) fn assert_whole(reader: &mut STEPCAFControlReader) {
    let document = new_document();
    let is_done = reader.transfer(&document, &ProgressRange::default());
    assert!(is_done.unwrap());
    assert!(reader.unread_extern_files().unwrap().is_empty());
    let found = document_volume(&document);
    assert!((found - 6.0).abs() < 1.0e-9, "{found}");
    let session = reader.reader().xs_reader().ws();
    let transfer = session.get().unwrap().transfer_reader();
    let process = transfer.get().unwrap().transient_process();
    let fails = process.get().unwrap().check_list(true);
    assert!(fails.is_empty(true), "a file that was read has a failure");
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn an_assembly_in_several_files_goes_through_a_file_system_in_memory() {
    let (files, _) = exported_assembly();
    let mut reader = reader_on(&files);
    let status = reader.read_file("asm/main.stp").unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    assert_whole(&mut reader);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_main_stream_finds_its_external_files_in_the_file_system() {
    let (files, _) = exported_assembly();
    let main = files.remove(&"asm/main.stp".into()).unwrap();
    let mut reader = reader_on(&files);
    let status = reader
        .read_stream("asm/main.stp", &mut main.as_slice())
        .unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    assert_whole(&mut reader);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_missing_external_file_is_named_after_the_transfer() {
    let (files, parts) = exported_assembly();
    files.remove(&parts[0]).unwrap();
    let mut reader = reader_on(&files);
    let status = reader.read_file("asm/main.stp").unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
    reader
        .transfer(&new_document(), &ProgressRange::default())
        .unwrap();
    let relative = AsciiString::from_raw(&parts[0].as_bytes()["asm/".len()..]);
    assert_eq!(reader.unread_extern_files().unwrap(), [relative]);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_missing_main_file_is_an_error() {
    let mut reader = reader_on(&InMemoryFileSystem::new());
    let status = reader.read_file("main.stp").unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetError);
    let status = reader
        .read_file_with("main.stp", &Default::default())
        .unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetError);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn the_wrapper_streams_an_assembly_with_its_external_files() {
    let (files, parts) = exported_assembly();
    let open = |name: &AsciiString| {
        let opened = files.open_istream(name, IosOpenMode::IN, 0, None);
        opened.unwrap().unwrap()
    };
    let (main, part) = (open(&"asm/main.stp".into()), open(&parts[0]));
    let (mut main, mut part) = (main.lock().unwrap(), part.lock().unwrap());
    let mut streams = DeProviderReadStreamList::default();
    streams.append(DeProviderReadStreamNode::new(
        &"asm/main.stp".into(),
        &mut *main,
    ));
    streams.append(DeProviderReadStreamNode::new(&parts[0], &mut *part));
    let wrapper = DeWrapper::new();
    let node = new_configuration_node(DeStepConfigurationNode::default());
    assert!(wrapper.bind(&node.cast::<dyn DeConfigurationNode>()));
    let document = new_document();
    let progress = ProgressRange::default();
    let is_read = wrapper.read_document_streams(&mut streams, &document, &progress);
    assert!(is_read.unwrap());
    let found = document_volume(&document);
    assert!((found - 6.0).abs() < 1.0e-9, "{found}");
}
