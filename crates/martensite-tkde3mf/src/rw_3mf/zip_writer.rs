//! A ZIP archive whose bytes depend only on its content: a fixed date and the order of the calls.
use super::write_error;
use flate2::write::DeflateEncoder;
use flate2::{Compression, CrcWriter};
use martensite_tkernel::standard::Failure;
use std::io::{self, BufWriter};

/// 1980-01-01, the first date of the format; a real date would change the bytes of each export.
const FIXED_DATE: u16 = (1 << 5) | 1;
const FIXED_TIME: u16 = 0;
const VERSION: u16 = 20;
const DEFLATED: u16 = 8;

type EntrySink = BufWriter<CrcWriter<DeflateEncoder<Vec<u8>>>>;

/// A compressed content with its original size and checksum.
struct PackedPart {
    packed: Vec<u8>,
    crc: u32,
    size: u64,
}

/// The fields that the local and the central header share.
struct EntryRecord {
    name: &'static str,
    crc: u32,
    packed_size: u32,
    size: u32,
    offset: u32,
}

/// An archive in memory; `ZipWriter::default()`, then `add_entry` for each part and `finish`.
#[derive(Default)]
pub(super) struct ZipWriter {
    bytes: Vec<u8>,
    entries: Vec<EntryRecord>,
}

/// The archive has no ZIP64 records, so each size and offset must fit in 32 bits.
fn size_field(value: u64, name: &str) -> Result<u32, Failure> {
    u32::try_from(value).map_err(|_| {
        write_error(&format!(
            "part {name} has size or offset {value}; expected less than 4 GiB"
        ))
    })
}

impl PackedPart {
    fn of(fill: impl FnOnce(&mut EntrySink) -> io::Result<()>) -> io::Result<Self> {
        let encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        let mut sink = BufWriter::new(CrcWriter::new(encoder));
        fill(&mut sink)?;
        let summed = sink.into_inner()?;
        let crc = summed.crc().sum();
        let encoder = summed.into_inner();
        let size = encoder.total_in();
        let packed = encoder.finish()?;
        Ok(Self { packed, crc, size })
    }
}

impl EntryRecord {
    fn put_common(&self, out: &mut Vec<u8>) {
        for field in [VERSION, 0, DEFLATED, FIXED_TIME, FIXED_DATE] {
            out.extend_from_slice(&field.to_le_bytes());
        }
        for field in [self.crc, self.packed_size, self.size] {
            out.extend_from_slice(&field.to_le_bytes());
        }
        out.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
    }
    fn put_central(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&VERSION.to_le_bytes());
        self.put_common(out);
        // Comment length, disk number, internal and external attributes.
        out.extend_from_slice(&[0; 10]);
        out.extend_from_slice(&self.offset.to_le_bytes());
        out.extend_from_slice(self.name.as_bytes());
    }
}

impl ZipWriter {
    /// Adds a compressed part; `archive.add_entry("a.xml", |sink| sink.write_all(b"<a/>"))?`.
    pub(super) fn add_entry(
        &mut self,
        name: &'static str,
        fill: impl FnOnce(&mut EntrySink) -> io::Result<()>,
    ) -> Result<(), Failure> {
        let part = PackedPart::of(fill)
            .map_err(|error| write_error(&format!("part {name} cannot be compressed: {error}")))?;
        let record = EntryRecord {
            name,
            crc: part.crc,
            packed_size: size_field(part.packed.len() as u64, name)?,
            size: size_field(part.size, name)?,
            offset: size_field(self.bytes.len() as u64, name)?,
        };
        self.bytes.extend_from_slice(b"PK\x03\x04");
        record.put_common(&mut self.bytes);
        self.bytes.extend_from_slice(name.as_bytes());
        self.bytes.extend_from_slice(&part.packed);
        self.entries.push(record);
        Ok(())
    }
    /// The complete archive; `let bytes = archive.finish()?;`.
    pub(super) fn finish(mut self) -> Result<Vec<u8>, Failure> {
        let start = self.bytes.len();
        for entry in &self.entries {
            entry.put_central(&mut self.bytes);
        }
        let length = size_field((self.bytes.len() - start) as u64, "central directory")?;
        let offset = size_field(start as u64, "central directory")?;
        let count = (self.entries.len() as u16).to_le_bytes();
        self.bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        self.bytes.extend_from_slice(&count);
        self.bytes.extend_from_slice(&count);
        self.bytes.extend_from_slice(&length.to_le_bytes());
        self.bytes.extend_from_slice(&offset.to_le_bytes());
        self.bytes.extend_from_slice(&0_u16.to_le_bytes());
        Ok(self.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::{ZipWriter, size_field};
    use crate::rw_3mf::zip_archive::ZipArchive;
    use std::io::Write as _;

    fn archive() -> Vec<u8> {
        let mut archive = ZipWriter::default();
        archive
            .add_entry("a.txt", |sink| sink.write_all(b"first part"))
            .unwrap();
        archive
            .add_entry("dir/b.txt", |sink| sink.write_all(&[7; 5000]))
            .unwrap();
        archive.finish().unwrap()
    }

    #[test]
    fn parts_are_read_back_and_the_bytes_are_fixed() {
        let bytes = archive();
        assert_eq!(bytes, archive());
        assert_eq!(&bytes[10..14], &[0, 0, 0x21, 0], "1980-01-01 00:00");
        let read = ZipArchive::open(&bytes).unwrap();
        assert_eq!(read.part("a.txt", usize::MAX).unwrap(), b"first part");
        assert_eq!(read.part("DIR/b.txt", usize::MAX).unwrap(), [7; 5000]);
    }

    #[test]
    fn a_size_over_32_bits_is_refused_with_its_value() {
        let failure = size_field(1 << 32, "big").unwrap_err();
        assert!(failure.message().contains("4294967296"), "{failure:?}");
    }
}
