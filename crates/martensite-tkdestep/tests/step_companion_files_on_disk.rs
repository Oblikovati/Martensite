//! A STEP assembly in several files on the disk, by an absolute and by a relative path (#691).
//! `memory_exchange` has the cases of a file system in memory, which also run in wasm32.
use super::memory_exchange::{assembly_document, assert_whole};
use martensite_tkdestep::de_step::StepControlStepModelType;
use martensite_tkdestep::stepcaf_control::{STEPCAFControlReader, STEPCAFControlWriter};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::osd::CadPath;
use martensite_tkxsbase::if_select::IFSelectReturnStatus;
use martensite_tkxsbase::xs_control::XSControlReaderOps as _;
use std::path::{Path, PathBuf};

/// A folder of one test, removed at the end of the test, also when it fails.
struct ScratchFolder(PathBuf);

impl ScratchFolder {
    fn new(test: &str) -> Self {
        let name = format!("step-companions-{}-{test}", std::process::id());
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
    fn absolute(&self, file: &str) -> String {
        self.0.join(file).to_str().unwrap().to_owned()
    }
    /// The path from the current folder, which stays as it is: the tests can share a process.
    fn relative(&self, file: &str) -> String {
        let current = std::env::current_dir().unwrap();
        let path = CadPath::relative_path(current.to_str().unwrap(), self.absolute(file)).unwrap();
        let path = String::from_utf8(path.as_bytes().to_vec()).unwrap();
        assert!(Path::new(&path).is_relative(), "{path:?}");
        path
    }
    fn file_names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for ScratchFolder {
    fn drop(&mut self) {
        // A failed removal must not hide the failure of the test.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes `main.stp` and one file for the box, whose name starts with `prefix`.
fn write_assembly(main: &str, prefix: &str) {
    let mut writer = STEPCAFControlWriter::new().unwrap();
    let mode = StepControlStepModelType::AS_IS;
    let progress = ProgressRange::default();
    let is_done = writer.transfer_document(&assembly_document(), mode, Some(prefix), &progress);
    assert!(is_done.unwrap());
    let status = writer.write(main).unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone);
}

/// Every part is in the document, and the reader has no complaint about its file.
fn assert_reads_whole(main: &str) {
    let mut reader = STEPCAFControlReader::new().unwrap();
    let status = reader.read_file(main).unwrap();
    assert_eq!(status, IFSelectReturnStatus::RetDone, "{main}");
    assert_whole(&mut reader);
    let session = reader.reader().xs_reader().ws();
    let transfer = session.get().unwrap().transfer_reader();
    let process = transfer.get().unwrap().transient_process();
    let fails = process.get().unwrap().check_list(true);
    assert!(fails.is_empty(true), "{main}: a failure in the transfer");
}

#[test]
fn an_absolute_main_path_finds_the_parts_next_to_it() {
    let folder = ScratchFolder::new("read-absolute");
    write_assembly(&folder.absolute("main.stp"), "part_");
    assert_reads_whole(&folder.absolute("main.stp"));
}

#[test]
fn a_relative_main_path_finds_the_parts_next_to_it() {
    let folder = ScratchFolder::new("read-relative");
    write_assembly(&folder.absolute("main.stp"), "part_");
    assert_reads_whole(&folder.relative("main.stp"));
}

#[test]
fn a_relative_main_path_puts_the_parts_next_to_it() {
    let folder = ScratchFolder::new("write-relative");
    write_assembly(&folder.relative("main.stp"), "relative_691_");
    let names = folder.file_names();
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(names[0], "main.stp");
    assert!(names[1].starts_with("relative_691_"), "{names:?}");
    assert_reads_whole(&folder.absolute("main.stp"));
}
