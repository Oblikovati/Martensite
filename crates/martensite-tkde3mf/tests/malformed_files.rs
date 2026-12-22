//! Files that are not 3MF packages, or that are damaged, give a failure with the reason.
use crate::support::*;
use martensite_tkbrep::topods::Shape;
use martensite_tkde3mf::rw_3mf::Rw3mfCafReader;
use martensite_tkernel::standard::Failure;
use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
use std::io::Cursor;

fn read(reader: &mut Rw3mfCafReader, bytes: &[u8]) -> Result<bool, Failure> {
    reader.perform_stream(&mut Cursor::new(bytes.to_vec()), &progress(), &"m".into())
}

fn message_of(bytes: &[u8]) -> String {
    let mut reader = Rw3mfCafReader::new();
    let failure = read(&mut reader, bytes).unwrap_err();
    let shape: Shape = reader.single_shape().unwrap();
    assert!(shape.is_null(), "a failed read gives no shape");
    failure.message().to_string()
}

#[test]
fn other_files_are_refused() {
    assert!(message_of(b"").contains("empty or missing"));
    assert!(message_of(b"solid ascii stl").contains("without a ZIP end record"));
    let missing = Rw3mfCafReader::new().perform(&"/nonexistent.3mf".into(), &progress());
    assert!(missing.unwrap_err().message().contains("/nonexistent.3mf"));
    let html = message_of(&package_of("<html/>"));
    assert!(html.contains("no root <model>"), "{html}");
}

/// A wrong byte in the compressed model must not pass as another shape.
#[test]
fn damaged_packages_are_refused() {
    let whole = written(&part_document(&meshed_box(1.0, 1.0, 1.0)));
    let name = b"3D/3dmodel.model";
    let start = whole.windows(name.len()).position(|w| w == name).unwrap() + name.len();
    for at in start..start + 100 {
        let mut damaged = whole.clone();
        damaged[at] ^= 0x55;
        assert!(
            read(&mut Rw3mfCafReader::new(), &damaged).is_err(),
            "byte {at}"
        );
    }
    for size in (0..whole.len()).step_by(7) {
        assert!(read(&mut Rw3mfCafReader::new(), &whole[..size]).is_err());
    }
}

/// A megabyte of spaces packs into a kilobyte; the limit is for the unpacked size.
#[test]
fn the_memory_limit_is_for_the_unpacked_model() {
    let mut bytes = written(&part_document(&meshed_box(1.0, 1.0, 1.0)));
    let mut reader = Rw3mfCafReader::new();
    reader.set_memory_limit_mib(1);
    assert!(read(&mut reader, &bytes).unwrap());
    let name = b"3D/3dmodel.model";
    let last = bytes.windows(name.len()).rposition(|w| w == name).unwrap();
    bytes[last - 46 + 24..last - 46 + 28].copy_from_slice(&(2_u32 << 20).to_le_bytes());
    let failure = read(&mut reader, &bytes).unwrap_err();
    assert!(failure.message().contains("memory limit"), "{failure:?}");
}

#[test]
fn a_probe_reads_only_the_metadata() {
    let bytes = written(&part_document(&meshed_box(1.0, 1.0, 1.0)));
    let mut reader = Rw3mfCafReader::new();
    let is_read = reader
        .probe_header_stream(&mut Cursor::new(bytes), &"m".into(), &progress())
        .unwrap();
    assert!(is_read && reader.metadata().items().count() == 1);
    assert!(reader.single_shape().unwrap().is_null());
}
