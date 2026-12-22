//! The file system in memory and the `std::io` streams of a file system (#687, #688).
use martensite_tkernel::osd::{
    CachedFileSystem, FileSystem, FileSystemSelector, FileSystemStream, InMemoryFileSystem,
    IosOpenMode, LocalFileSystem, create_file_writer, has_file, open_file_reader, read_file_bytes,
};
use martensite_tkernel::tcollection::AsciiString;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::sync::Arc;

fn name(text: &str) -> AsciiString {
    AsciiString::new(text)
}

fn with_file(path: &str, bytes: &[u8]) -> InMemoryFileSystem {
    let files = InMemoryFileSystem::new();
    files.insert(&name(path), bytes.to_vec());
    files
}

#[test]
fn the_file_system_and_its_streams_are_send_and_sync() {
    fn assert_shared<T: Send + Sync>() {}
    assert_shared::<InMemoryFileSystem>();
    assert_shared::<FileSystemStream>();
}

fn write_in_mode(files: &InMemoryFileSystem, path: &str, mode: IosOpenMode, bytes: &[u8]) {
    let stream = files.open_ostream(&name(path), mode).unwrap().unwrap();
    assert!(files.is_open_ostream(&stream));
    stream.lock().unwrap().write(bytes);
}

#[test]
fn a_written_file_is_read_back_and_taken_out() {
    let files = InMemoryFileSystem::new();
    let mut writer = create_file_writer(&files, &name("out/a.obj")).unwrap();
    writer.write_all(b"v 0 0 0\n").unwrap();
    writer.flush().unwrap();
    assert_eq!(files.names(), [name("out/a.obj")]);
    assert_eq!(
        files.clone().contents(&name("out/a.obj")).unwrap(),
        b"v 0 0 0\n"
    );
    assert_eq!(
        files.remove(&name("out/a.obj")).unwrap(),
        b"v 0 0 0\n",
        "an open writer does not lock the bytes"
    );
    assert!(files.names().is_empty() && files.remove(&name("out/a.obj")).is_none());
}

#[test]
fn equal_names_are_one_file() {
    let files = with_file("textures/wood.png", b"png");
    for spelling in [
        "./textures/wood.png",
        "textures\\wood.png",
        "textures//wood.png",
        "models/../textures/wood.png",
    ] {
        assert!(has_file(&files, &name(spelling)), "{spelling}");
    }
    for other in ["wood.png", "../textures/wood.png", "/textures/wood.png", ""] {
        assert!(!has_file(&files, &name(other)), "{other}");
    }
}

#[test]
fn a_missing_file_does_not_open_and_is_not_created() {
    let files = InMemoryFileSystem::new();
    assert!(read_file_bytes(&files, &name("a.mtl")).is_none());
    let update = IosOpenMode::IN | IosOpenMode::OUT;
    assert!(
        files
            .open_ostream(&name("a.mtl"), update)
            .unwrap()
            .is_none()
    );
    assert!(files.names().is_empty());
}

#[test]
fn the_open_modes_truncate_append_and_update() {
    let files = with_file("a", b"12345");
    write_in_mode(&files, "a", IosOpenMode::APP, b"6");
    assert_eq!(files.contents(&name("a")).unwrap(), b"123456");
    write_in_mode(&files, "a", IosOpenMode::IN, b"ab");
    assert_eq!(files.contents(&name("a")).unwrap(), b"ab3456");
    write_in_mode(&files, "a", IosOpenMode::NONE, b"new");
    assert_eq!(files.contents(&name("a")).unwrap(), b"new");
}

#[test]
fn an_open_reader_keeps_the_file_that_a_writer_replaces() {
    let files = with_file("a", b"old");
    let mut reader = open_file_reader(&files, &name("a")).unwrap();
    write_in_mode(&files, "a", IosOpenMode::NONE, b"new");
    let mut text = String::new();
    reader.read_to_string(&mut text).unwrap();
    assert_eq!(text, "old");
}

#[test]
fn a_reader_seeks_and_refuses_a_negative_position() {
    let files = with_file("a", b"0123456789");
    let mut reader = open_file_reader(&files, &name("a")).unwrap();
    assert_eq!(reader.seek(SeekFrom::End(-3)).unwrap(), 7);
    let mut rest = Vec::new();
    reader.read_to_end(&mut rest).unwrap();
    assert_eq!(rest, b"789");
    assert!(reader.seek(SeekFrom::Current(-11)).is_err());
}

#[test]
fn a_buffer_reports_its_size_and_refuses_a_negative_offset() {
    let files = with_file("a", b"0123");
    let mut size = 0;
    let opened = files.open_stream_buffer(&name("a"), IosOpenMode::IN, 1, Some(&mut size));
    let mut byte = [0];
    assert_eq!(opened.unwrap().unwrap().lock().unwrap().sgetn(&mut byte), 1);
    assert_eq!((size, byte), (4, *b"1"));
    let refused = files.open_stream_buffer(&name("a"), IosOpenMode::IN, -1, None);
    assert!(refused.is_err());
}

#[test]
fn a_write_past_the_end_leaves_zeros() {
    let files = InMemoryFileSystem::new();
    let mut writer = create_file_writer(&files, &name("a")).unwrap();
    writer.seek(SeekFrom::Start(2)).unwrap();
    writer.write_all(b"x").unwrap();
    writer.flush().unwrap();
    assert_eq!(files.contents(&name("a")).unwrap(), [0, 0, b'x']);
}

#[test]
fn folders_exist_in_memory_and_are_created_on_disk() {
    let folder = std::env::temp_dir().join(format!("martensite-folder-{}", std::process::id()));
    let path = name(folder.to_str().unwrap());
    let local: Arc<dyn FileSystem> = Arc::new(LocalFileSystem::new());
    let selector = FileSystemSelector::new();
    assert!(!selector.has_folder(&path) && !selector.create_folder(&path));
    selector.add_protocol(local.clone(), false);
    let cached = CachedFileSystem::new(Some(local));
    assert!(!selector.has_folder(&path) && !cached.has_folder(&path));
    assert!(selector.create_folder(&path) && cached.has_folder(&path));
    assert!(!cached.create_folder(&path), "it exists already");
    std::fs::remove_dir(&folder).unwrap();
    let memory = InMemoryFileSystem::new();
    assert!(memory.has_folder(&path) && memory.create_folder(&path));
}

#[test]
fn a_disk_file_goes_through_the_same_functions() {
    let file = std::env::temp_dir().join(format!("martensite-access-{}", std::process::id()));
    let path = name(file.to_str().unwrap());
    let local = LocalFileSystem::new();
    let bytes = vec![7_u8; 20_000];
    let mut writer = create_file_writer(&local, &path).unwrap();
    writer.write_all(&bytes).unwrap();
    writer.flush().unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(read_file_bytes(&local, &path).unwrap(), bytes);
    std::fs::remove_file(&file).unwrap();
    assert!(!has_file(&local, &path));
}
