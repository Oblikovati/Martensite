//! Stream lists as files in memory: a format of more than one file reads and writes its companion
//! files by name, whether the files are on a disk or are the streams of a list (#687).
use super::{DeProviderReadStreamList, DeProviderWriteStreamList, DeValidationUtils};
use martensite_tkernel::{
    message::Message,
    osd::{CadPath, FileSystemHandle, IStream, InMemoryFileSystem},
    standard::Failure,
    tcollection::AsciiString,
};
use std::sync::Arc;

/// The bytes a stream gives in one read.
const READ_CHUNK: usize = 64 * 1024;

/// Reads the streams of a list as files: `read` gets the path of the main stream and a file
/// system with every stream under its path. A companion path is relative to the folder of the
/// main path. False for a list without a usable main stream;
/// `read_streams_as_files(streams, |path, files| self.read_from(path, &files, shape))?`.
pub fn read_streams_as_files(
    streams: &mut DeProviderReadStreamList<'_>,
    read: impl FnOnce(&AsciiString, FileSystemHandle) -> Result<bool, Failure>,
) -> Result<bool, Failure> {
    if !DeValidationUtils::validate_main_read_stream(streams, &"reading stream".into(), true) {
        return Ok(false);
    }
    let Some(main) = streams.first().map(|node| node.path.clone()) else {
        return Ok(false);
    };
    let files = companion_files(streams);
    if let Some(node) = streams.first_mut() {
        // After the companions: the main stream wins over a companion of the same path.
        files.insert(&main, remaining_bytes(&mut *node.stream));
    }
    read(&main, Arc::new(files))
}

/// The streams after the main one as files, each under its path next to the main path;
/// `companion_files(streams).names()`.
pub fn companion_files(streams: &mut DeProviderReadStreamList<'_>) -> InMemoryFileSystem {
    let files = InMemoryFileSystem::new();
    let main = streams.first().map(|node| node.path.clone());
    let main = main.unwrap_or_default();
    for node in streams.iter_mut().skip(1) {
        let path = companion_path(&main, &node.path);
        files.insert(&path, remaining_bytes(&mut *node.stream));
    }
    files
}

/// Writes files to the streams of a list: `write` gets the path of the main stream and an empty
/// file system, whose files then go to the streams of their paths. A companion path is relative to
/// the folder of the main path. False when a file has no stream, which a message names, or when a
/// stream fails; `write_files_to_streams(streams, |path, files| self.write_to(path, &files))?`.
pub fn write_files_to_streams(
    streams: &mut DeProviderWriteStreamList<'_>,
    write: impl FnOnce(&AsciiString, FileSystemHandle) -> Result<bool, Failure>,
) -> Result<bool, Failure> {
    if !DeValidationUtils::validate_main_write_stream(streams, &"writing stream".into(), true) {
        return Ok(false);
    }
    let Some(main) = streams.first().map(|node| node.path.clone()) else {
        return Ok(false);
    };
    let files = InMemoryFileSystem::new();
    if !write(&main, Arc::new(files.clone()))? {
        return Ok(false);
    }
    let is_stored = store_in_streams(&main, &files, streams);
    for left in files.names() {
        fail("no output stream for the file", &left);
    }
    Ok(is_stored && files.names().is_empty())
}

fn store_in_streams(
    main: &AsciiString,
    files: &InMemoryFileSystem,
    streams: &mut DeProviderWriteStreamList<'_>,
) -> bool {
    let mut is_stored = true;
    for node in streams.iter_mut() {
        let Some(bytes) = files.remove(&companion_path(main, &node.path)) else {
            continue;
        };
        node.stream.write(&bytes);
        node.stream.flush();
        if !node.stream.good() {
            fail("the output stream failed for the file", &node.path);
            is_stored = false;
        }
    }
    is_stored
}

/// The path of a companion next to the main file; a path that already has the folder of the main
/// path stays.
fn companion_path(main: &AsciiString, path: &AsciiString) -> AsciiString {
    let (folder, _) = CadPath::folder_and_file_from_path(main.as_bytes());
    let is_resolved = path.as_bytes().starts_with(folder.as_bytes());
    if is_resolved || CadPath::is_absolute_path(path.as_bytes()) {
        return path.clone();
    }
    AsciiString::from_raw(&[folder.as_bytes(), path.as_bytes()].concat())
}

/// The bytes from the position of a stream to its end.
fn remaining_bytes(stream: &mut dyn IStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let start = bytes.len();
        bytes.resize(start + READ_CHUNK, 0);
        let count = stream.read(&mut bytes[start..]);
        bytes.truncate(start + count);
        if count < READ_CHUNK {
            return bytes;
        }
    }
}

fn fail(problem: &str, path: &AsciiString) {
    let name = String::from_utf8_lossy(path.as_bytes());
    Message::send_fail_text(&AsciiString::new(&format!(
        "Error during writing stream: {problem} '{name}'"
    )));
}
