//! The parts of a ZIP archive in memory: stored and deflated entries, with ZIP64 records.
use super::invalid_file;
use flate2::Crc;
use flate2::read::DeflateDecoder;
use martensite_tkernel::standard::Failure;
use std::io::Read as _;

const END_RECORD: &[u8] = b"PK\x05\x06";
const END_RECORD_SIZE: usize = 22;
const MAX_COMMENT: usize = 65535;
const ENCRYPTED: u16 = 1;
const ZIP64_EXTRA: u16 = 1;

/// One entry of the central directory.
struct ZipEntry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    packed_size: u64,
    size: u64,
    offset: u64,
}

/// An opened archive; `ZipArchive::open(&bytes)?.part("a.xml", limit)?`.
pub(super) struct ZipArchive<'a> {
    bytes: &'a [u8],
    entries: Vec<ZipEntry>,
}

fn truncated(what: &str, offset: usize) -> Failure {
    invalid_file(&format!(
        "the ZIP archive ends inside {what} at byte {offset}; expected a complete record"
    ))
}

fn field<'a>(bytes: &'a [u8], offset: usize, size: usize, what: &str) -> Result<&'a [u8], Failure> {
    offset
        .checked_add(size)
        .and_then(|end| bytes.get(offset..end))
        .ok_or_else(|| truncated(what, offset))
}

fn number(bytes: &[u8], offset: usize, size: usize, what: &str) -> Result<u64, Failure> {
    let digits = field(bytes, offset, size, what)?;
    Ok(digits
        .iter()
        .rev()
        .fold(0, |value, byte| (value << 8) | u64::from(*byte)))
}

fn position(value: u64, what: &str) -> Result<usize, Failure> {
    usize::try_from(value).map_err(|_| truncated(what, usize::MAX))
}

/// The end record is the last one of the file, before a comment of at most 65535 bytes.
fn end_record(bytes: &[u8]) -> Result<usize, Failure> {
    let lowest = bytes.len().saturating_sub(END_RECORD_SIZE + MAX_COMMENT);
    let highest = (bytes.len() + 1).saturating_sub(END_RECORD_SIZE);
    (lowest..highest)
        .rev()
        .find(|start| bytes[*start..].starts_with(END_RECORD))
        .ok_or_else(|| {
            invalid_file(&format!(
                "{} bytes without a ZIP end record; expected a 3MF package",
                bytes.len()
            ))
        })
}

/// The number of entries and the offset of the central directory.
fn directory_place(bytes: &[u8]) -> Result<(u64, u64), Failure> {
    let end = end_record(bytes)?;
    let locator = end.checked_sub(20);
    if let Some(at) = locator.filter(|at| bytes[*at..].starts_with(b"PK\x06\x07")) {
        let record = position(number(bytes, at + 8, 8, "ZIP64 locator")?, "ZIP64 locator")?;
        if field(bytes, record, 4, "ZIP64 end record")? != b"PK\x06\x06" {
            return Err(truncated("ZIP64 end record", record));
        }
        let what = "ZIP64 end record";
        return Ok((
            number(bytes, record + 32, 8, what)?,
            number(bytes, record + 48, 8, what)?,
        ));
    }
    Ok((
        number(bytes, end + 10, 2, "end record")?,
        number(bytes, end + 16, 4, "end record")?,
    ))
}

impl ZipEntry {
    /// The entry whose central header is at `at`, and the place of the next header.
    fn parse(bytes: &[u8], at: usize) -> Result<(Self, usize), Failure> {
        let what = "a central header";
        if field(bytes, at, 4, what)? != b"PK\x01\x02" {
            return Err(truncated(what, at));
        }
        let get = |offset: usize, size: usize| number(bytes, at + offset, size, what);
        let name_end = at + 46 + get(28, 2)? as usize;
        let extra_end = name_end + get(30, 2)? as usize;
        let name = field(bytes, at + 46, name_end - at - 46, what)?;
        let mut entry = Self {
            name: String::from_utf8_lossy(name).into_owned(),
            flags: get(8, 2)? as u16,
            method: get(10, 2)? as u16,
            crc: get(16, 4)? as u32,
            packed_size: get(20, 4)?,
            size: get(24, 4)?,
            offset: get(42, 4)?,
        };
        entry.widen(field(bytes, name_end, extra_end - name_end, what)?)?;
        Ok((entry, extra_end + get(32, 2)? as usize))
    }
    /// Compares a content with the size and the CRC of the directory.
    fn check(&self, content: &[u8]) -> Result<(), Failure> {
        let mut crc = Crc::new();
        crc.update(content);
        if content.len() as u64 == self.size && crc.sum() == self.crc {
            return Ok(());
        }
        Err(invalid_file(&format!(
            "part {} has {} bytes with CRC {:08x}; expected {} bytes with CRC {:08x}",
            self.name,
            content.len(),
            crc.sum(),
            self.size,
            self.crc
        )))
    }
    /// Replaces the saturated 32-bit fields with those of the ZIP64 extra field, in their order.
    fn widen(&mut self, extra: &[u8]) -> Result<(), Failure> {
        let what = "a ZIP64 extra field";
        let mut at = 0;
        while at + 4 <= extra.len() {
            let size = number(extra, at + 2, 2, what)? as usize;
            if number(extra, at, 2, what)? != u64::from(ZIP64_EXTRA) {
                at += 4 + size;
                continue;
            }
            let mut value_at = at + 4;
            for value in [&mut self.size, &mut self.packed_size, &mut self.offset] {
                if *value == u64::from(u32::MAX) {
                    *value = number(extra, value_at, 8, what)?;
                    value_at += 8;
                }
            }
            return Ok(());
        }
        Ok(())
    }
}

impl<'a> ZipArchive<'a> {
    /// Reads the directory; `ZipArchive::open(&bytes)?`.
    pub(super) fn open(bytes: &'a [u8]) -> Result<Self, Failure> {
        let (count, start) = directory_place(bytes)?;
        let mut at = position(start, "central directory")?;
        let mut entries = Vec::new();
        for _ in 0..count {
            let (entry, next) = ZipEntry::parse(bytes, at)?;
            entries.push(entry);
            at = next;
        }
        Ok(Self { bytes, entries })
    }
    /// Part names are equal without case, and a package has at most one part of a name.
    fn entry(&self, name: &str) -> Result<&ZipEntry, Failure> {
        let mut found = self
            .entries
            .iter()
            .filter(|entry| entry.name.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some(entry), None) => Ok(entry),
            (None, _) => Err(invalid_file(&format!(
                "the package has no part {name}; expected one"
            ))),
            _ => Err(invalid_file(&format!(
                "the package has several parts {name}; expected one"
            ))),
        }
    }
    fn packed(&self, entry: &ZipEntry) -> Result<&'a [u8], Failure> {
        let what = "a local header";
        let at = position(entry.offset, what)?;
        if field(self.bytes, at, 4, what)? != b"PK\x03\x04" {
            return Err(truncated(what, at));
        }
        let name_size = number(self.bytes, at + 26, 2, what)? as usize;
        let extra_size = number(self.bytes, at + 28, 2, what)? as usize;
        let size = position(entry.packed_size, "a part")?;
        field(self.bytes, at + 30 + name_size + extra_size, size, "a part")
    }
    /// The content of a part of at most `limit` bytes, after the check of its size and CRC;
    /// `archive.part("3D/3dmodel.model", usize::MAX)?`.
    pub(super) fn part(&self, name: &str, limit: usize) -> Result<Vec<u8>, Failure> {
        let entry = self.entry(name)?;
        if entry.flags & ENCRYPTED != 0 {
            return Err(invalid_file(&format!(
                "part {name} is encrypted; expected plain"
            )));
        }
        if entry.size > limit as u64 {
            return Err(invalid_file(&format!(
                "part {name} has {} bytes; expected at most the memory limit of {limit}",
                entry.size
            )));
        }
        let content = self.unpacked(entry)?;
        entry.check(&content)?;
        Ok(content)
    }
    /// Stops one byte past the declared size, so a false size cannot fill the memory.
    fn unpacked(&self, entry: &ZipEntry) -> Result<Vec<u8>, Failure> {
        let packed = self.packed(entry)?;
        match entry.method {
            0 => Ok(packed.to_vec()),
            8 => {
                let mut content = Vec::new();
                DeflateDecoder::new(packed)
                    .take(entry.size.saturating_add(1))
                    .read_to_end(&mut content)
                    .map_err(|error| {
                        invalid_file(&format!("part {} is damaged: {error}", entry.name))
                    })?;
                Ok(content)
            }
            method => Err(invalid_file(&format!(
                "part {} has compression method {method}; expected 0 (stored) or 8 (deflated)",
                entry.name
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ZipArchive;
    use crate::rw_3mf::zip_writer::ZipWriter;
    use std::io::Write as _;

    fn archive() -> Vec<u8> {
        let mut archive = ZipWriter::default();
        archive
            .add_entry("part", |sink| sink.write_all(&[3; 400]))
            .unwrap();
        archive.finish().unwrap()
    }

    fn message_of(bytes: &[u8]) -> String {
        let result = ZipArchive::open(bytes).and_then(|archive| archive.part("part", 1000));
        result.unwrap_err().message().to_string()
    }

    /// Every cut and every changed byte gives a failure or the true content, never a panic.
    #[test]
    fn damage_is_never_a_panic_or_a_false_content() {
        let whole = archive();
        for size in 0..whole.len() {
            message_of(&whole[..size]);
        }
        for at in 0..whole.len() {
            let mut damaged = whole.clone();
            damaged[at] ^= 0xff;
            let read = ZipArchive::open(&damaged).and_then(|archive| archive.part("part", 1000));
            if let Ok(content) = read {
                assert_eq!(content, [3; 400], "byte {at}");
            }
        }
    }

    #[test]
    fn a_part_over_the_limit_is_refused() {
        let bytes = archive();
        let archive = ZipArchive::open(&bytes).unwrap();
        let failure = archive.part("part", 399).unwrap_err();
        assert!(failure.message().contains("400 bytes"), "{failure:?}");
        assert_eq!(archive.part("part", 400).unwrap(), [3; 400]);
    }

    #[test]
    fn encryption_and_unknown_methods_are_named() {
        let whole = archive();
        let central = whole.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        let mut encrypted = whole.clone();
        encrypted[central + 8] = 1;
        assert!(message_of(&encrypted).contains("encrypted"));
        let mut method = whole;
        method[central + 10] = 12;
        assert!(message_of(&method).contains("method 12"));
    }

    /// The record that lib3mf writes: 32-bit fields saturated and the values in the extra field.
    #[test]
    fn zip64_records_are_read() {
        let whole = archive();
        let central = whole.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        let end = whole.windows(4).position(|w| w == b"PK\x05\x06").unwrap();
        let mut header = whole[central..end].to_vec();
        let packed = u64::from(u32::from_le_bytes(header[20..24].try_into().unwrap()));
        header[20..28].fill(0xff);
        header[42..46].fill(0xff);
        header[30..32].copy_from_slice(&28_u16.to_le_bytes());
        header.extend_from_slice(&[1, 0, 24, 0]);
        for value in [400, packed, 0] {
            header.extend_from_slice(&value.to_le_bytes());
        }
        let mut bytes = whole[..central].to_vec();
        bytes.extend_from_slice(&header);
        let record = bytes.len() as u64;
        bytes.extend_from_slice(b"PK\x06\x06");
        bytes.extend_from_slice(&[0; 28]);
        for value in [1, header.len() as u64, central as u64] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(b"PK\x06\x07\0\0\0\0");
        bytes.extend_from_slice(&record.to_le_bytes());
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(b"PK\x05\x06");
        bytes.extend_from_slice(&[0xff; 16]);
        bytes.extend_from_slice(&[0; 2]);
        let read = ZipArchive::open(&bytes).unwrap();
        assert_eq!(read.part("part", 1000).unwrap(), [3; 400]);
    }
}
