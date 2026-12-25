//! The binary container of glTF (`.glb`): a header, a JSON chunk and an optional binary chunk.
use super::{invalid_file, write_error};
use martensite_tkernel::standard::Failure;

const MAGIC: &[u8; 4] = b"glTF";
const VERSION: u32 = 2;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;
const HEADER_SIZE: usize = 12;
const CHUNK_HEADER_SIZE: usize = 8;

/// The chunks of a container; the JSON text and the buffer of the file.
#[derive(Debug, PartialEq)]
pub(super) struct GlbChunks<'b> {
    pub(super) json: &'b [u8],
    pub(super) binary: Option<&'b [u8]>,
}

/// Chunks start on a 4-byte boundary; the JSON chunk is padded with spaces, the binary with zeros.
fn padded(bytes: &[u8], fill: u8) -> Vec<u8> {
    let mut padded = bytes.to_vec();
    padded.resize(bytes.len().next_multiple_of(4), fill);
    padded
}

fn push_chunk(file: &mut Vec<u8>, kind: u32, content: &[u8]) {
    file.extend_from_slice(&(content.len() as u32).to_le_bytes());
    file.extend_from_slice(&kind.to_le_bytes());
    file.extend_from_slice(content);
}

/// The container of a JSON text and a buffer, without a binary chunk for an empty buffer;
/// `glb_of(b"{}", &buffer)?`.
pub(super) fn glb_of(json: &[u8], binary: &[u8]) -> Result<Vec<u8>, Failure> {
    let (json, binary) = (padded(json, b' '), padded(binary, 0));
    let binary_size = if binary.is_empty() {
        0
    } else {
        CHUNK_HEADER_SIZE + binary.len()
    };
    let size = HEADER_SIZE + CHUNK_HEADER_SIZE + json.len() + binary_size;
    let length = u32::try_from(size).map_err(|_| {
        write_error(&format!(
            "the file needs {size} bytes; expected at most {}",
            u32::MAX
        ))
    })?;
    let mut file = Vec::with_capacity(size);
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&VERSION.to_le_bytes());
    file.extend_from_slice(&length.to_le_bytes());
    push_chunk(&mut file, JSON_CHUNK, &json);
    if !binary.is_empty() {
        push_chunk(&mut file, BIN_CHUNK, &binary);
    }
    Ok(file)
}

/// True when the bytes start as a container; `is_glb(&bytes)`.
pub(super) fn is_glb(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let word = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([word[0], word[1], word[2], word[3]]))
}

/// A chunk at an offset: its type, its content and the offset of the next one.
fn chunk_at(file: &[u8], at: usize) -> Result<(u32, &[u8], usize), Failure> {
    let refused = || {
        invalid_file(&format!(
            "the chunk at byte {at} passes the end of the file"
        ))
    };
    let length = word(file, at).ok_or_else(refused)? as usize;
    let kind = word(file, at + 4).ok_or_else(refused)?;
    let start = at + CHUNK_HEADER_SIZE;
    let end = start
        .checked_add(length)
        .filter(|end| *end <= file.len())
        .ok_or_else(refused)?;
    Ok((kind, &file[start..end], end.next_multiple_of(4)))
}

fn check_header(bytes: &[u8]) -> Result<usize, Failure> {
    let version = word(bytes, 4).unwrap_or(0);
    if !is_glb(bytes) || version != VERSION {
        return Err(invalid_file(&format!(
            "the container has version {version}; expected the magic glTF and version 2"
        )));
    }
    let length = word(bytes, 8).unwrap_or(0) as usize;
    if length > bytes.len() || length < HEADER_SIZE + CHUNK_HEADER_SIZE {
        return Err(invalid_file(&format!(
            "the header states {length} bytes for a file of {}; expected at most the file size",
            bytes.len()
        )));
    }
    Ok(length)
}

/// The chunks of a container; chunks of unknown types are skipped, as the format asks;
/// `glb_chunks(&bytes)?`.
pub(super) fn glb_chunks(bytes: &[u8]) -> Result<GlbChunks<'_>, Failure> {
    let file = &bytes[..check_header(bytes)?];
    let (kind, json, mut at) = chunk_at(file, HEADER_SIZE)?;
    if kind != JSON_CHUNK {
        return Err(invalid_file(&format!(
            "the first chunk has type {kind:#010x}; expected the JSON chunk {JSON_CHUNK:#010x}"
        )));
    }
    let mut binary = None;
    while at < file.len() {
        let (kind, content, next) = chunk_at(file, at)?;
        if kind == BIN_CHUNK && binary.is_none() {
            binary = Some(content);
        }
        at = next;
    }
    Ok(GlbChunks { json, binary })
}

#[cfg(test)]
mod tests {
    use super::{GlbChunks, glb_chunks, glb_of};

    #[test]
    fn chunks_are_aligned_and_read_back() {
        let file = glb_of(b"{}", &[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(file.len(), 12 + 8 + 4 + 8 + 8);
        assert_eq!(&file[8..12], &(file.len() as u32).to_le_bytes());
        assert_eq!(&file[20..24], b"{}  ");
        let chunks = glb_chunks(&file).unwrap();
        assert_eq!(chunks.json, b"{}  ");
        assert_eq!(chunks.binary, Some(&[1, 2, 3, 4, 5, 0, 0, 0][..]));
    }

    #[test]
    fn an_empty_buffer_has_no_binary_chunk() {
        let file = glb_of(b"{}", &[]).unwrap();
        assert_eq!(file.len(), 24);
        let wanted = GlbChunks {
            json: b"{}  ",
            binary: None,
        };
        assert_eq!(glb_chunks(&file).unwrap(), wanted);
    }

    #[test]
    fn broken_containers_are_refused() {
        let file = glb_of(b"{}", &[7; 4]).unwrap();
        let mut version = file.clone();
        version[4] = 1;
        let mut length = file.clone();
        length[8] = 255;
        let mut chunk = file.clone();
        chunk[24] = 255;
        let mut kind = file.clone();
        kind[16] = 0;
        for broken in [
            version,
            length,
            chunk,
            kind,
            file[..30].to_vec(),
            b"glTF".to_vec(),
        ] {
            assert!(glb_chunks(&broken).is_err(), "{broken:?}");
        }
    }
}
