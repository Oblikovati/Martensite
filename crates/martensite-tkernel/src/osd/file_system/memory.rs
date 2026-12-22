//! A file system in memory, for hosts without files: a browser has none (#687, #688).
use super::file_buffer::{FopenAccess, access_of, fopen_mode};
use super::{
    FileSystem, IosOpenMode, SeekDir, SharedIStream, SharedOStream, SharedStreamBuf, StreamAccess,
    StreamBuf, assert_failure, lock_shared,
};
use crate::{standard::Failure, tcollection::AsciiString};
use std::{
    any::Any,
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type FileBytes = Arc<Mutex<Vec<u8>>>;

/// Files held by name. A clone shares the files, so a caller keeps one and gives the other to a
/// reader or a writer. A name can have folders; `./a`, `b/../a` and `.\a` are the file `a`.
///
/// ```
/// use martensite_tkernel::osd::{InMemoryFileSystem, read_file_bytes};
/// let files = InMemoryFileSystem::new();
/// files.insert(&"cube.mtl".into(), b"newmtl red\n".to_vec());
/// assert_eq!(read_file_bytes(&files, &"./cube.mtl".into()), Some(b"newmtl red\n".to_vec()));
/// ```
#[derive(Clone, Debug, Default)]
pub struct InMemoryFileSystem {
    files: Arc<Mutex<BTreeMap<Vec<u8>, FileBytes>>>,
}

impl InMemoryFileSystem {
    /// A file system without files; `InMemoryFileSystem::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds a file or replaces it; `files.insert(&"part.stp".into(), bytes)`.
    pub fn insert(&self, name: &AsciiString, bytes: Vec<u8>) {
        let file = Arc::new(Mutex::new(bytes));
        lock_shared(&self.files).insert(normalized_name(name), file);
    }
    /// A copy of the bytes of a file; `files.contents(&"part.stp".into())`.
    pub fn contents(&self, name: &AsciiString) -> Option<Vec<u8>> {
        let file = self.file(&normalized_name(name))?;
        let bytes = lock_shared(&file).clone();
        Some(bytes)
    }
    /// Takes a file out; `files.remove(&"part.stp".into())`.
    pub fn remove(&self, name: &AsciiString) -> Option<Vec<u8>> {
        let file = lock_shared(&self.files).remove(&normalized_name(name))?;
        // An open stream still shares the bytes; only then are they copied.
        Some(match Arc::try_unwrap(file) {
            Ok(bytes) => bytes.into_inner().unwrap_or_else(|e| e.into_inner()),
            Err(shared) => lock_shared(&shared).clone(),
        })
    }
    /// The names of the files, sorted by their bytes; `files.names()`.
    pub fn names(&self) -> Vec<AsciiString> {
        lock_shared(&self.files)
            .keys()
            .map(|name| AsciiString::from_raw(name))
            .collect()
    }
    fn file(&self, name: &[u8]) -> Option<FileBytes> {
        lock_shared(&self.files).get(name).cloned()
    }
    /// The bytes an open works on; a truncating open starts new ones, so a stream that already
    /// reads the file keeps what it opened.
    fn opened_bytes(&self, name: Vec<u8>, access: FopenAccess) -> Option<FileBytes> {
        let mut files = lock_shared(&self.files);
        if !access.create {
            return files.get(&name).cloned();
        }
        if access.truncate {
            files.remove(&name);
        }
        Some(files.entry(name).or_default().clone())
    }
}

/// The name without `.`, inner `..`, repeated separators and backslashes.
fn normalized_name(name: &AsciiString) -> Vec<u8> {
    let bytes = name.as_bytes();
    let is_rooted = matches!(bytes.first(), Some(b'/' | b'\\'));
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in bytes.split(|byte| matches!(byte, b'/' | b'\\')) {
        match part {
            b"" | b"." => {}
            b".." if parts.last().is_some_and(|last| *last != b"..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let joined = parts.join(&b'/');
    if is_rooted {
        [b"/", joined.as_slice()].concat()
    } else {
        joined
    }
}

/// An open file of a [`InMemoryFileSystem`].
struct MemoryFileBuffer {
    bytes: FileBytes,
    access: FopenAccess,
    position: usize,
}

impl StreamBuf for MemoryFileBuffer {
    fn sgetn(&mut self, out: &mut [u8]) -> usize {
        if !self.access.read {
            return 0;
        }
        let bytes = lock_shared(&self.bytes);
        let rest = bytes.get(self.position..).unwrap_or(&[]);
        let count = out.len().min(rest.len());
        out[..count].copy_from_slice(&rest[..count]);
        self.position += count;
        count
    }
    fn sputn(&mut self, written: &[u8]) -> usize {
        if !self.access.write {
            return 0;
        }
        let mut bytes = lock_shared(&self.bytes);
        if self.access.append {
            self.position = bytes.len();
        }
        let end = self.position + written.len();
        if bytes.len() < end {
            // A seek past the end leaves zeros, as it does in a file.
            bytes.resize(end, 0);
        }
        bytes[self.position..end].copy_from_slice(written);
        self.position = end;
        written.len()
    }
    fn pubseekoff(&mut self, offset: i64, direction: SeekDir, _which: IosOpenMode) -> i64 {
        let base = match direction {
            SeekDir::Beg => 0,
            SeekDir::Cur => self.position as i64,
            SeekDir::End => lock_shared(&self.bytes).len() as i64,
        };
        match base.checked_add(offset).map(usize::try_from) {
            Some(Ok(target)) => {
                self.position = target;
                target as i64
            }
            _ => -1,
        }
    }
    fn pubsync(&mut self) -> i32 {
        0
    }
}

fn is_memory_file(stream: &dyn StreamAccess) -> bool {
    let buffer = stream.rdbuf();
    let buffer = lock_shared(&buffer);
    let any: &dyn Any = &*buffer;
    any.is::<MemoryFileBuffer>()
}

impl FileSystem for InMemoryFileSystem {
    /// Every name: a file that is not here fails to open.
    fn is_supported_path(&self, _url: &AsciiString) -> bool {
        true
    }
    fn is_open_istream(&self, stream: &SharedIStream) -> bool {
        is_memory_file(&*lock_shared(stream))
    }
    fn is_open_ostream(&self, stream: &SharedOStream) -> bool {
        is_memory_file(&*lock_shared(stream))
    }
    fn open_stream_buffer(
        &self,
        url: &AsciiString,
        mode: IosOpenMode,
        offset: i64,
        size: Option<&mut i64>,
    ) -> Result<Option<SharedStreamBuf>, Failure> {
        let Ok(start) = usize::try_from(offset) else {
            return Err(assert_failure(
                "InMemoryFileSystem",
                &format!("stream position {offset}; expected 0 or more"),
            ));
        };
        let Some(access) = fopen_mode(mode).map(access_of) else {
            return Ok(None);
        };
        let Some(bytes) = self.opened_bytes(normalized_name(url), access) else {
            return Ok(None);
        };
        let length = lock_shared(&bytes).len();
        if let Some(size) = size.filter(|_| access.read) {
            *size = length as i64;
        }
        let is_at_end = mode.contains(IosOpenMode::ATE) || (access.append && !access.read);
        let position = if is_at_end { length } else { start };
        Ok(Some(Arc::new(Mutex::new(MemoryFileBuffer {
            bytes,
            access,
            position,
        }))))
    }
}
