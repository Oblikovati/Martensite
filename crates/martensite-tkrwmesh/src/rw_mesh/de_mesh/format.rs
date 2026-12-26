//! What a mesh format gives its provider: names, suffixes, recognition, reader and writer.
use crate::rw_mesh::{RwMeshCafReader, RwMeshCoordinateSystemConverter};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkernel::tcollection::AsciiString;
use martensite_tklcaf::tdoc_std::TDocStdDocument;
use std::io::Write;

/// A writer of exchange documents into the files of a mesh format.
pub trait RwMeshCafWriter {
    /// Writes the free shapes into a stream; false without a mesh or after a user break;
    /// `writer.write_stream(&mut bytes, &document, &information, &progress)?`.
    fn write_stream(
        &self,
        stream: &mut dyn Write,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure>;
    /// Writes the free shapes into a file;
    /// `writer.write_file(&file, &document, &information, &progress)?`.
    fn write_file(
        &self,
        file: &AsciiString,
        document: &Handle<TDocStdDocument>,
        file_info: &IndexedDataMap<AsciiString, AsciiString>,
        progress: &ProgressRange<'_>,
    ) -> Result<bool, Failure>;
}

/// A mesh format as its provider sees it; the format crate implements it on a marker type.
///
/// ```
/// use martensite_tkrwmesh::rw_mesh::de_mesh::RwMeshDeFormat;
/// fn suffixes<F: RwMeshDeFormat>() -> &'static [&'static str] {
///     F::EXTENSIONS
/// }
/// ```
pub trait RwMeshDeFormat: 'static {
    /// The format of the framework and of the settings keys, such as `3MF`.
    const FORMAT: &'static str;
    /// The name of the format in the header of the settings text, such as `glTF`.
    const NAME: &'static str;
    /// The provider type, which messages name.
    const PROVIDER: &'static str;
    /// The suffixes of the files, without the dot.
    const EXTENSIONS: &'static [&'static str];
    /// What the format fixes of its system, for the settings text.
    const SYSTEM_NOTE: &'static str;
    /// The reader of the format.
    type Reader: RwMeshCafReader;
    /// The writer of the format.
    type Writer: RwMeshCafWriter;
    /// A reader with the defaults of the format; `F::new_reader()`.
    fn new_reader() -> Self::Reader;
    /// A writer for a path, in the system of the converter; `F::new_writer(&converter, &path)`.
    fn new_writer(converter: &RwMeshCoordinateSystemConverter, path: &AsciiString) -> Self::Writer;
    /// True when the first bytes of a file are of this format; `F::check_content(b"PK")`.
    fn check_content(bytes: &[u8]) -> bool;
}
