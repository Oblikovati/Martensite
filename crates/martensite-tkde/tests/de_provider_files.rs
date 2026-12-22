//! Stream lists as files in memory, for the formats of more than one file (#687).
mod support;

use martensite_tkde::de::{
    DeProviderReadStreamList, DeProviderReadStreamNode, DeProviderWriteStreamList,
    DeProviderWriteStreamNode, companion_files, read_streams_as_files, write_files_to_streams,
};
use martensite_tkernel::osd::{
    FileSystem, FileSystemHandle, InMemoryFileSystem, IosOpenMode, SharedOStream,
    create_file_writer, has_file, read_file_bytes,
};
use martensite_tkernel::tcollection::AsciiString;
use std::io::Write as _;
use support::memory_stream::memory_istream;

fn path(text: &str) -> AsciiString {
    AsciiString::new(text)
}

fn put(files: &FileSystemHandle, name: &str, bytes: &[u8]) {
    let mut file = create_file_writer(&**files, &path(name)).unwrap();
    file.write_all(bytes).unwrap();
}

fn text_of(files: &dyn FileSystem, name: &str) -> String {
    String::from_utf8(read_file_bytes(files, &path(name)).unwrap()).unwrap()
}

/// A stream whose bytes are then the contents of the file `name`.
fn output(files: &InMemoryFileSystem, name: &str) -> SharedOStream {
    let opened = files.open_ostream(&path(name), IosOpenMode::OUT);
    opened.unwrap().unwrap()
}

#[test]
fn companion_paths_are_relative_to_the_folder_of_the_main_path() {
    let mut main = memory_istream(b"main");
    let mut relative = memory_istream(b"relative");
    let mut resolved = memory_istream(b"resolved");
    let mut absolute = memory_istream(b"absolute");
    let mut streams = DeProviderReadStreamList::default();
    streams.append(DeProviderReadStreamNode::new(&path("m/a.obj"), &mut main));
    streams.append(DeProviderReadStreamNode::new(&path("a.mtl"), &mut relative));
    streams.append(DeProviderReadStreamNode::new(
        &path("m/b.mtl"),
        &mut resolved,
    ));
    streams.append(DeProviderReadStreamNode::new(
        &path("/t/c.png"),
        &mut absolute,
    ));
    let is_read = read_streams_as_files(&mut streams, |main, files| {
        assert_eq!(*main, path("m/a.obj"));
        assert_eq!(text_of(&*files, "m/a.obj"), "main");
        assert_eq!(text_of(&*files, "m/a.mtl"), "relative");
        assert_eq!(text_of(&*files, "m/b.mtl"), "resolved");
        assert_eq!(text_of(&*files, "/t/c.png"), "absolute");
        assert!(!has_file(&*files, &path("a.mtl")));
        Ok(true)
    });
    assert_eq!(is_read, Ok(true));
}

#[test]
fn a_stream_longer_than_one_read_is_whole_and_the_main_stream_wins() {
    let long: Vec<u8> = (0..200_000_u32).map(|rank| (rank % 251) as u8).collect();
    let mut main = memory_istream(&long);
    let mut same_path = memory_istream(b"other");
    let mut streams = DeProviderReadStreamList::default();
    streams.append(DeProviderReadStreamNode::new(&path("a.obj"), &mut main));
    streams.append(DeProviderReadStreamNode::new(
        &path("a.obj"),
        &mut same_path,
    ));
    let is_read = read_streams_as_files(&mut streams, |main, files| {
        Ok(read_file_bytes(&*files, main) == Some(long.clone()))
    });
    assert_eq!(is_read, Ok(true));
}

#[test]
fn companion_files_leave_the_main_stream_unread() {
    let mut main = memory_istream(b"main");
    let mut part = memory_istream(b"part");
    let mut streams = DeProviderReadStreamList::default();
    assert!(companion_files(&mut streams).names().is_empty());
    streams.append(DeProviderReadStreamNode::new(&path("m/a.stp"), &mut main));
    streams.append(DeProviderReadStreamNode::new(&path("p.stp"), &mut part));
    assert_eq!(companion_files(&mut streams).names(), [path("m/p.stp")]);
    let is_read = read_streams_as_files(&mut streams, |main, files| {
        Ok(read_file_bytes(&*files, main).as_deref() == Some(b"main"))
    });
    assert_eq!(is_read, Ok(true));
}

#[test]
fn an_empty_list_reaches_neither_the_reader_nor_the_writer() {
    let mut streams = DeProviderReadStreamList::default();
    let is_read = read_streams_as_files(&mut streams, |_, _| panic!("no main stream"));
    assert_eq!(is_read, Ok(false));
    let mut streams = DeProviderWriteStreamList::default();
    let is_written = write_files_to_streams(&mut streams, |_, _| panic!("no main stream"));
    assert_eq!(is_written, Ok(false));
}

#[test]
fn written_files_go_to_the_streams_of_their_paths() {
    let sink = InMemoryFileSystem::new();
    let (main, companion) = (output(&sink, "main"), output(&sink, "companion"));
    let (mut main, mut companion) = (main.lock().unwrap(), companion.lock().unwrap());
    let mut streams = DeProviderWriteStreamList::default();
    streams.append(DeProviderWriteStreamNode::new(&path("m/a.obj"), &mut *main));
    streams.append(DeProviderWriteStreamNode::new(
        &path("a.mtl"),
        &mut *companion,
    ));
    let is_written = write_files_to_streams(&mut streams, |_, files| {
        put(&files, "m/a.obj", b"main");
        put(&files, "m/a.mtl", b"materials");
        Ok(true)
    });
    assert_eq!(is_written, Ok(true));
    assert_eq!(text_of(&sink, "main"), "main");
    assert_eq!(text_of(&sink, "companion"), "materials");
}

#[test]
fn a_file_without_a_stream_and_a_failed_writer_are_not_a_success() {
    let sink = InMemoryFileSystem::new();
    let main = output(&sink, "main");
    let mut main = main.lock().unwrap();
    let mut streams = DeProviderWriteStreamList::default();
    streams.append(DeProviderWriteStreamNode::new(&path("a.obj"), &mut *main));
    let is_written = write_files_to_streams(&mut streams, |_, files| {
        put(&files, "a.obj", b"failed");
        Ok(false)
    });
    assert_eq!(is_written, Ok(false));
    let is_written = write_files_to_streams(&mut streams, |_, files| {
        put(&files, "a.obj", b"main");
        put(&files, "a.mtl", b"materials");
        Ok(true)
    });
    assert_eq!(is_written, Ok(false));
    assert_eq!(text_of(&sink, "main"), "main");
}
