//! The whole content of an input stream, within the memory limit of a reader.
//!
//! Moved here from the 3MF reader so that the readers of packed formats refuse a stream the same
//! way (#696).
use super::RwMeshInputStream;
use std::io::Read as _;

/// Why a stream gives no content.
#[derive(Debug, PartialEq, Eq)]
pub enum RwMeshStreamRefusal {
    /// The stream failed, with the error of the system.
    Unreadable(String),
    /// The stream has no bytes.
    Empty,
    /// The stream has more bytes than the limit.
    TooLarge(usize),
}

impl RwMeshStreamRefusal {
    /// The reason after the name of the file; `refusal.reason("a package")`.
    pub fn reason(&self, expected: &str) -> String {
        match self {
            Self::Unreadable(error) => format!("cannot be read: {error}"),
            Self::Empty => format!("is empty or missing; expected {expected}"),
            Self::TooLarge(limit) => format!("is larger than the memory limit of {limit} bytes"),
        }
    }
}

/// A limit in MiB as bytes; a negative one is no limit; `rw_mesh_limit_in_bytes(2) == 2 << 20`.
pub fn rw_mesh_limit_in_bytes(mib: i32) -> usize {
    usize::try_from(mib).map_or(usize::MAX, |mib| mib.saturating_mul(1024 * 1024))
}

/// All bytes of a stream, refused when empty or above the limit in bytes.
///
/// ```
/// use martensite_tkrwmesh::rw_mesh::{RwMeshStreamRefusal, rw_mesh_stream_bytes};
/// let mut stream = std::io::Cursor::new(b"abc".to_vec());
/// assert_eq!(rw_mesh_stream_bytes(&mut stream, 2), Err(RwMeshStreamRefusal::TooLarge(2)));
/// ```
pub fn rw_mesh_stream_bytes(
    stream: &mut dyn RwMeshInputStream,
    limit: usize,
) -> Result<Vec<u8>, RwMeshStreamRefusal> {
    let mut bytes = Vec::new();
    stream
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| RwMeshStreamRefusal::Unreadable(error.to_string()))?;
    match bytes.len() {
        0 => Err(RwMeshStreamRefusal::Empty),
        size if size > limit => Err(RwMeshStreamRefusal::TooLarge(limit)),
        _ => Ok(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::{RwMeshStreamRefusal, rw_mesh_limit_in_bytes, rw_mesh_stream_bytes};
    use std::io::Cursor;

    #[test]
    fn a_negative_limit_is_none() {
        assert_eq!(rw_mesh_limit_in_bytes(-1), usize::MAX);
        assert_eq!(rw_mesh_limit_in_bytes(2), 2 << 20);
    }

    #[test]
    fn a_stream_within_the_limit_is_read_whole() {
        let mut stream = Cursor::new(b"abc".to_vec());
        assert_eq!(rw_mesh_stream_bytes(&mut stream, 3).unwrap(), b"abc");
        let mut empty = Cursor::new(Vec::new());
        let refusal = rw_mesh_stream_bytes(&mut empty, 3).unwrap_err();
        assert_eq!(refusal, RwMeshStreamRefusal::Empty);
        assert_eq!(
            refusal.reason("a package"),
            "is empty or missing; expected a package"
        );
    }
}
