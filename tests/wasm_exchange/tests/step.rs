//! STEP from and to memory in wasm32, where no file system and no C library clock exist (#686).
#![cfg(target_arch = "wasm32")]
use martensite_tkbrep::{topexp::Explorer, topods::Shape};
use martensite_tkdestep::de_step::StepControlStepModelType;
use martensite_tkdestep::step_control::{StepControlReader, StepControlWriter};
use martensite_tkernel::{
    message::ProgressRange,
    osd::{OsdErrorAccess as _, Process},
};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_gprop::BRepGProp;
use martensite_tkxsbase::if_select::IFSelectReturnStatus;
use martensite_tkxsbase::xs_control::XSControlReaderOps as _;
use wasm_bindgen_test::wasm_bindgen_test;

fn box_of_volume_six() -> Shape {
    let mut maker = BRepPrimAPIMakeBox::from_sizes(1.0, 2.0, 3.0).unwrap();
    maker.solid().unwrap().into_shape()
}

fn step_text(shape: &Shape) -> Vec<u8> {
    let writer = StepControlWriter::new().unwrap();
    let mode = StepControlStepModelType::AS_IS;
    let transferred = writer.transfer(shape, mode, true, &ProgressRange::default());
    assert_eq!(transferred.unwrap(), IFSelectReturnStatus::RetDone);
    let mut text = Vec::new();
    let written = writer.write_stream(&mut text).unwrap();
    assert_eq!(written, IFSelectReturnStatus::RetDone);
    text
}

fn shape_of(mut text: &[u8]) -> Shape {
    let mut reader = StepControlReader::new().unwrap();
    let read = reader.read_stream("box.stp", &mut text).unwrap();
    assert_eq!(read, IFSelectReturnStatus::RetDone);
    let roots = reader.transfer_roots(&ProgressRange::default()).unwrap();
    assert_eq!(roots, 1);
    reader.xs_reader().one_shape()
}

fn face_count(shape: &Shape) -> usize {
    let mut faces = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut count = 0;
    while faces.more() {
        count += 1;
        faces.next().unwrap();
    }
    count
}

#[wasm_bindgen_test]
fn a_box_goes_through_step_in_memory() {
    let shape = shape_of(&step_text(&box_of_volume_six()));
    assert_eq!(face_count(&shape), 6);
    let mut properties = Default::default();
    BRepGProp::volume_properties(&shape, &mut properties, false, false, false).unwrap();
    assert!(
        (properties.mass() - 6.0).abs() < 1.0e-9,
        "{}",
        properties.mass()
    );
}

/// Local fields of the browser clock; the kernel reads its own clock between two of them.
fn browser_date() -> [i32; 6] {
    let now = js_sys::Date::new_0();
    [
        now.get_full_year() as i32,
        now.get_month() as i32 + 1,
        now.get_date() as i32,
        now.get_hours() as i32,
        now.get_minutes() as i32,
        now.get_seconds() as i32,
    ]
}

#[wasm_bindgen_test]
fn the_system_date_is_the_local_time_of_the_browser() {
    let before = browser_date();
    let mut process = Process::new();
    let date = process.system_date().unwrap();
    let after = browser_date();
    let read = [
        date.year(),
        date.month(),
        date.day(),
        date.hour(),
        date.minute(),
        date.second(),
    ];
    assert!(
        before <= read && read <= after,
        "{before:?} {read:?} {after:?}"
    );
    assert!(
        !process.failed(),
        "no error is recorded for a clock that was read"
    );
}
