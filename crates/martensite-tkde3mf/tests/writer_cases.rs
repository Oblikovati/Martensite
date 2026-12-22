//! What the writer puts in the package: units, metadata, types, and the same bytes each time.
use crate::support::*;
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::Compound;
use martensite_tkde3mf::rw_3mf::{Rw3mfCafReader, Rw3mfCafWriter};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::Point3;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshCafReader as _, RwMeshCoordinateSystem, RwMeshCoordinateSystemConverter,
};
use std::io::{self, Write};

/// A stream with no space.
struct FullStream;

impl Write for FullStream {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("no space"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn two_documents_with_the_same_content_give_the_same_bytes() {
    let bytes = || written(&part_document(&meshed_box(1.5, 2.5, 3.5)));
    assert_eq!(bytes(), bytes());
}

#[test]
fn a_file_has_the_bytes_of_the_stream() {
    let document = part_document(&meshed_box(1.0, 1.0, 1.0));
    let path = std::env::temp_dir().join(format!("tkde3mf-{}-box.3mf", std::process::id()));
    let file = AsciiString::new(path.to_str().unwrap());
    let writer = Rw3mfCafWriter::new();
    let is_written = writer.write_file(&file, &document, &Information::default(), &progress());
    let bytes = std::fs::read(&path).unwrap();
    let mut reader = Rw3mfCafReader::new();
    let is_read = reader.perform(&file, &progress());
    std::fs::remove_file(&path).unwrap();
    assert!(is_written.unwrap() && is_read.unwrap());
    assert_eq!(bytes, written(&document));
}

#[test]
fn the_unit_is_that_of_the_document_when_the_format_has_it() {
    for (unit, name, size) in [
        (1e-6, "micron", 2.0),
        (0.001, "millimeter", 2.0),
        (0.01, "centimeter", 2.0),
        (0.0254, "inch", 2.0),
        (0.3048, "foot", 2.0),
        (1.0, "meter", 2.0),
        (0.9144, "millimeter", 1828.8),
    ] {
        let document = document_in(Some(unit));
        add_part(&document, &meshed_box(2.0, 2.0, 2.0), "part");
        let bytes = written(&document);
        assert!(model_xml(&bytes).contains(&format!("<model unit=\"{name}\"")));
        let edge = 2.0 * unit / 0.001;
        assert_near(volume_of(&read_back(&bytes)), edge * edge * edge);
        assert!(model_xml(&bytes).contains(&format!("x=\"{size}")), "{name}");
    }
}

#[test]
fn a_document_without_a_unit_is_in_millimeters() {
    let document = document_in(None);
    add_part(&document, &meshed_box(2.0, 2.0, 2.0), "part");
    let xml = model_xml(&written(&document));
    assert!(xml.contains("unit=\"millimeter\"") && xml.contains("x=\"2\""));
}

/// The top of a document with Y up is the Z axis of the file.
#[test]
fn a_document_with_y_up_is_turned() {
    let mut converter = RwMeshCoordinateSystemConverter::new();
    converter.set_input_coordinate_system_kind(RwMeshCoordinateSystem::Y_UP);
    converter.set_output_coordinate_system_kind(RwMeshCoordinateSystem::Z_UP);
    converter.set_output_length_unit(0.01);
    let mut writer = Rw3mfCafWriter::new();
    writer.set_coordinate_system_converter(&converter);
    let bytes = write_with(&writer, &part_document(&meshed_box(10.0, 20.0, 30.0)));
    let xml = model_xml(&bytes);
    assert!(xml.contains("unit=\"centimeter\""));
    assert!(xml.contains("<vertex x=\"1\" y=\"-3\" z=\"2\"/>"), "{xml}");
    let mut reader = Rw3mfCafReader::new();
    reader.set_system_length_unit(0.001);
    reader.set_system_coordinate_system_kind(RwMeshCoordinateSystem::Y_UP);
    assert_near(volume_of(&read_with(&mut reader, &bytes)), 6000.0);
}

#[test]
fn metadata_have_the_names_of_the_format() {
    let mut information = Information::default();
    for (name, text) in [
        ("Author", "A & B"),
        ("Comments", "two\nlines"),
        ("Designer", "second"),
        ("Own", "x"),
        ("Title", "Part"),
    ] {
        information.add(name.into(), text.into());
    }
    let document = part_document(&meshed_box(1.0, 1.0, 1.0));
    let mut bytes = Vec::new();
    let writer = Rw3mfCafWriter::new();
    assert!(
        writer
            .write_stream(&mut bytes, &document, &information, &progress())
            .unwrap()
    );
    let mut reader = Rw3mfCafReader::new();
    read_with(&mut reader, &bytes);
    let read: Vec<_> = reader
        .metadata()
        .items()
        .map(|(name, text)| (text_of(name), text_of(text)))
        .collect();
    let expected = [
        ("Designer", "A & B"),
        ("Description", "two\nlines"),
        ("Title", "Part"),
        ("Application", "Martensite"),
    ];
    assert_eq!(read, expected.map(|(a, b)| (a.to_string(), b.to_string())));
}

#[test]
fn an_open_shell_is_a_surface_and_an_unmeshed_solid_is_not_written() {
    let solid = meshed_box(1.0, 1.0, 1.0);
    let builder = BRepBuilder::default();
    let mut faces = Compound::default();
    builder.make_compound(&mut faces);
    let mut explorer = Explorer::new(&solid, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    for _ in 0..5 {
        builder.add(&mut faces, explorer.current()).unwrap();
        explorer.next().unwrap();
    }
    let document = part_document(&faces.into_shape());
    let bare = BRepPrimAPIMakeBox::from_points(Point3::default(), Point3::new(1.0, 1.0, 1.0));
    add_part(
        &document,
        &bare.unwrap().solid().unwrap().into_shape(),
        "bare",
    );
    let xml = model_xml(&written(&document));
    assert_eq!(xml.matches("<object ").count(), 1);
    assert_eq!(xml.matches("<item ").count(), 1);
    assert!(xml.contains("type=\"surface\"") && xml.contains("name=\"part\""));
    assert_eq!(
        xml.matches("<vertex ").count(),
        8,
        "the faces share their edges"
    );
}

#[test]
fn a_document_without_a_mesh_leaves_the_stream_untouched() {
    let mut bytes = Vec::new();
    let writer = Rw3mfCafWriter::new();
    let empty = document_in(Some(0.001));
    let is_written = writer.write_stream(&mut bytes, &empty, &Information::default(), &progress());
    assert!(!is_written.unwrap() && bytes.is_empty());
    let null = Document::default();
    let failure = writer.write_stream(&mut bytes, &null, &Information::default(), &progress());
    assert!(
        failure
            .unwrap_err()
            .message()
            .contains("expected a document")
    );
}

#[test]
fn a_failure_of_the_stream_or_the_file_is_reported() {
    let document = part_document(&meshed_box(1.0, 1.0, 1.0));
    let writer = Rw3mfCafWriter::new();
    let information = Information::default();
    let failure = writer.write_stream(&mut FullStream, &document, &information, &progress());
    assert!(failure.unwrap_err().message().contains("no space"));
    let nowhere = AsciiString::new("/nonexistent-folder/a.3mf");
    let failure = writer.write_file(&nowhere, &document, &information, &progress());
    assert!(
        failure
            .unwrap_err()
            .message()
            .contains("/nonexistent-folder/a.3mf")
    );
}

#[test]
fn transfers_are_send_and_sync() {
    fn assert_shared<T: Send + Sync>() {}
    assert_shared::<Rw3mfCafWriter>();
    assert_shared::<Rw3mfCafReader>();
}
