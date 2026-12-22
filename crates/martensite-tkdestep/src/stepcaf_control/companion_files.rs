//! The external files of a STEP document in a file system of the caller, such as one in memory
//! where the host has no files (#688).
use super::STEPCAFControlExternFile;
use crate::step_control::StepControlReader;
use crate::step_entity::step_live;
use martensite_tkernel::message::Message;
use martensite_tkernel::osd::{FileSystem, FileSystemHandle, create_file_writer, open_file_reader};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkxsbase::if_select::IFSelectReturnStatus;
use martensite_tkxsbase::xs_control::XSControlReaderOps as _;
use std::io::Write;

const WHERE: &str = "STEPCAFControl external files";

/// Reads a file of the file system, or of the host without one; a missing file gives the status
/// of a file that does not open, `RetError`.
pub(super) fn read_file_from(
    files: Option<&FileSystemHandle>,
    reader: &mut StepControlReader,
    path: &str,
) -> Result<IFSelectReturnStatus, Failure> {
    let Some(files) = files else {
        return reader.read_file(path);
    };
    match open_file_reader(&**files, &AsciiString::new(path)) {
        Some(mut stream) => reader.read_stream(path, &mut stream),
        None => Ok(IFSelectReturnStatus::RetError),
    }
}

/// Creates a file and lets `write` fill it; `RetError` when the file system does not store it.
pub(super) fn write_file_to(
    files: &dyn FileSystem,
    path: &AsciiString,
    write: impl FnOnce(&mut dyn Write) -> Result<IFSelectReturnStatus, Failure>,
) -> Result<IFSelectReturnStatus, Failure> {
    let Some(mut output) = create_file_writer(files, path) else {
        return Ok(IFSelectReturnStatus::RetError);
    };
    let status = write(&mut output)?;
    if output.flush().is_err() {
        return Ok(IFSelectReturnStatus::RetError);
    }
    Ok(status)
}

/// Reports an external reference that was not read. A warning, because the import goes on, and
/// because a reference of AP203 can name a document that is not a file.
pub(super) fn report_unread(file: &str) {
    Message::send_warning_text(&AsciiString::new(&format!(
        "Warning: the external STEP reference '{file}' was not read; parts that only it has are \
         missing in the document"
    )));
}

/// The names of the external files that were not read, sorted.
pub(super) fn unread_names<'f>(
    files: impl Iterator<Item = (&'f AsciiString, &'f Handle<STEPCAFControlExternFile>)>,
) -> Result<Vec<AsciiString>, Failure> {
    let mut unread = Vec::new();
    for (name, file) in files {
        if step_live(file, WHERE)?.get_load_status() != IFSelectReturnStatus::RetDone {
            unread.push(name.clone());
        }
    }
    unread.sort_by(|first, second| first.as_bytes().cmp(second.as_bytes()));
    Ok(unread)
}
