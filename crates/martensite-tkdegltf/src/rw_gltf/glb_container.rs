//! The binary container of glTF (`.glb`): a header, a JSON chunk and an optional binary chunk.
use super::write_error;
use martensite_tkernel::standard::Failure;

const MAGIC: &[u8; 4] = b"glTF";
const VERSION: u32 = 2;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;
const HEADER_SIZE: usize = 12;
const CHUNK_HEADER_SIZE: usize = 8;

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

#[cfg(test)]
mod tests {
    use super::glb_of;

    #[test]
    fn chunks_are_aligned_and_padded() {
        let file = glb_of(b"{}", &[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(file.len(), 12 + 8 + 4 + 8 + 8);
        assert_eq!(&file[..4], b"glTF");
        assert_eq!(&file[8..12], &(file.len() as u32).to_le_bytes());
        assert_eq!(&file[20..24], b"{}  ");
        assert_eq!(&file[32..40], &[1, 2, 3, 4, 5, 0, 0, 0]);
        assert_eq!(glb_of(b"{}", &[]).unwrap().len(), 24, "no binary chunk");
    }
}
