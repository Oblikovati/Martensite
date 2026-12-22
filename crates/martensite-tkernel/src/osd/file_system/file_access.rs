//! Whole files and `std::io` streams of any [`FileSystem`], so a reader or a writer of a format
//! does not depend on the files of the operating system (#687, #688).
use super::{FileSystem, IosOpenMode, SeekDir, SharedStreamBuf, lock_shared};
use crate::tcollection::AsciiString;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};

/// An open file as a `std::io` stream; [`open_file_reader`] and [`create_file_writer`] make it.
pub struct FileSystemStream {
    buffer: SharedStreamBuf,
    mode: IosOpenMode,
}

impl Read for FileSystemStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        Ok(lock_shared(&self.buffer).sgetn(out))
    }
}

impl Seek for FileSystemStream {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let (offset, direction) = match target {
            SeekFrom::Start(offset) => (i64::try_from(offset).unwrap_or(-1), SeekDir::Beg),
            SeekFrom::Current(offset) => (offset, SeekDir::Cur),
            SeekFrom::End(offset) => (offset, SeekDir::End),
        };
        let position = lock_shared(&self.buffer).pubseekoff(offset, direction, self.mode);
        u64::try_from(position).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("cannot seek to {target:?}; expected a position in the file"),
            )
        })
    }
}

impl Write for FileSystemStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(lock_shared(&self.buffer).sputn(bytes))
    }
    fn flush(&mut self) -> io::Result<()> {
        if lock_shared(&self.buffer).pubsync() == -1 {
            return Err(io::Error::other("the file system did not store the bytes"));
        }
        Ok(())
    }
}

/// Opens a file to read, `None` when the file system does not open it;
/// `open_file_reader(&files, &"cube.obj".into())`.
pub fn open_file_reader(
    files: &dyn FileSystem,
    path: &AsciiString,
) -> Option<BufReader<FileSystemStream>> {
    let mode = IosOpenMode::IN | IosOpenMode::BINARY;
    let stream = files.open_istream(path, mode, 0, None).ok().flatten()?;
    let buffer = lock_shared(&stream).rdbuf();
    Some(BufReader::new(FileSystemStream { buffer, mode }))
}

/// Creates a file or empties it, `None` when the file system refuses it. Flush the writer to
/// know that everything is stored; `create_file_writer(&files, &"cube.obj".into())`.
pub fn create_file_writer(
    files: &dyn FileSystem,
    path: &AsciiString,
) -> Option<BufWriter<FileSystemStream>> {
    let mode = IosOpenMode::OUT | IosOpenMode::BINARY;
    let stream = files.open_ostream(path, mode).ok().flatten()?;
    let buffer = lock_shared(&stream).rdbuf();
    Some(BufWriter::new(FileSystemStream { buffer, mode }))
}

/// All bytes of a file, `None` when it cannot be read;
/// `read_file_bytes(&files, &"cube.mtl".into())`.
pub fn read_file_bytes(files: &dyn FileSystem, path: &AsciiString) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    open_file_reader(files, path)?
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// True when the file system opens the file to read; `has_file(&files, &"cube.mtl".into())`.
pub fn has_file(files: &dyn FileSystem, path: &AsciiString) -> bool {
    open_file_reader(files, path).is_some()
}
