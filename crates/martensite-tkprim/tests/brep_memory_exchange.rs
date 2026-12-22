//! The BRep text and binary formats from and to memory.
//! The same tests run natively and in wasm32, where `tests/wasm_exchange` includes this file (#689).
use martensite_tkbrep::topods::Shape;
use martensite_tkbrep::{bintools, brep::BRepBuilder, brep_tools};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::storage::IoStream;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_gprop::BRepGProp;

fn box_1_2_3() -> Shape {
    let mut maker = BRepPrimAPIMakeBox::from_sizes(1.0, 2.0, 3.0).unwrap();
    maker.solid().unwrap().into_shape()
}

fn assert_volume_six(shape: &Shape) {
    let mut properties = Default::default();
    BRepGProp::volume_properties(shape, &mut properties, false, false, false).unwrap();
    let volume = properties.mass();
    assert!((volume - 6.0).abs() < 1.0e-9, "{volume}");
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_box_goes_through_the_text_format_in_memory() {
    let progress = ProgressRange::default();
    let mut stream = IoStream::from_bytes(Vec::new());
    brep_tools::write(&box_1_2_3(), &mut stream, &progress).unwrap();
    stream.seekg(0);
    let mut shape = Shape::default();
    brep_tools::read(&mut shape, &mut stream, &BRepBuilder::default(), &progress).unwrap();
    assert_volume_six(&shape);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_box_goes_through_the_binary_format_in_memory() {
    let progress = ProgressRange::default();
    let mut stream = IoStream::from_bytes(Vec::new());
    bintools::write(&box_1_2_3(), &mut stream, Default::default(), &progress).unwrap();
    stream.seekg(0);
    let mut shape = Shape::default();
    bintools::read(&mut shape, &mut stream, &progress).unwrap();
    assert_volume_six(&shape);
}
