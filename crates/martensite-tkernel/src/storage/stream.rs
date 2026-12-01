//! Input, output and file streams: a model of libstdc++'s
//! `std::basic_iostream<char>` over a file buffer.
//!
//! The storage drivers observe stream state bits, `gcount()` and positions, and several
//! of their quirks follow from exactly when libstdc++ sets `eofbit` or `failbit`. This
//! type reproduces those rules (sentries, unformatted and formatted I/O) over an injected
//! byte device, so drivers never touch the process file system directly.
use std::io::{Read, Seek, SeekFrom, Write};
pub(crate) mod borrowed_failure;
pub(crate) mod borrowed_input;
mod borrowed_session;
mod formatted;
pub(crate) mod input_engine;
mod number_text;
mod pending_read;
mod pending_sync;
mod shared_device;
pub use number_text::{format_general, write_general};

/// Byte device behind a stream: a file, an in-memory buffer or a named test fake.
pub trait StreamDevice: Read + Write + Seek {}
impl<T: Read + Write + Seek> StreamDevice for T {}

/// `std::ios_base::iostate` bits, as libstdc++ numbers them.
pub mod state {
    /// `badbit`: an irrecoverable write or read failure.
    pub const BAD: u8 = 1;
    /// `eofbit`: an input operation reached the end of the device.
    pub const EOF: u8 = 2;
    /// `failbit`: an input operation extracted nothing or the value was invalid.
    pub const FAIL: u8 = 4;
}

const READ_CHUNK: usize = 4096;

/// A `std::iostream` over an optional device with libstdc++ state semantics.
///
/// A default stream is a closed `std::fstream`: reads report end of file and writes
/// set `badbit`, as with a `basic_filebuf` that is not open.
///
/// ```
/// use martensite_tkernel::storage::IoStream;
/// let mut stream = IoStream::from_bytes(b" 42 x".to_vec());
/// let mut value = 0;
/// assert!(stream.extract_int(&mut value));
/// assert_eq!(value, 42);
/// ```
pub struct IoStream {
    device: Option<Box<dyn StreamDevice>>,
    readable: bool,
    writable: bool,
    state: u8,
    gcount: i64,
    precision: usize,
    width: i64,
    pending: Vec<u8>,
    cursor: usize,
    borrowed_session: Option<std::sync::Arc<borrowed_session::BorrowedSession>>,
}

impl Default for IoStream {
    fn default() -> Self {
        Self {
            device: None,
            readable: false,
            writable: false,
            state: 0,
            gcount: 0,
            precision: 6,
            width: 0,
            pending: Vec::new(),
            cursor: 0,
            borrowed_session: None,
        }
    }
}

impl IoStream {
    /// Wraps an open device with the given directions; `IoStream::with_device(Box::new(file), true, false)`.
    pub fn with_device(device: Box<dyn StreamDevice>, readable: bool, writable: bool) -> Self {
        let mut stream = Self::default();
        stream.open(device, readable, writable);
        stream
    }

    /// A `std::stringstream` over `bytes`, readable and writable; `IoStream::from_bytes(vec![1, 2])`.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self::with_device(Box::new(std::io::Cursor::new(bytes)), true, true)
    }

    /// `basic_fstream::open` success: attaches the device and clears the state bits.
    /// Example: `stream.open(Box::new(std::io::Cursor::new(Vec::new())), true, true)`.
    pub fn open(&mut self, device: Box<dyn StreamDevice>, readable: bool, writable: bool) {
        self.device = Some(device);
        self.borrowed_session = None;
        self.readable = readable;
        self.writable = writable;
        self.pending.clear();
        self.cursor = 0;
        self.state = 0;
    }

    /// `basic_fstream::open` failure: the file buffer stays closed and `failbit` is set.
    /// Example: `stream.fail_open(); assert!(stream.fail())`.
    pub fn fail_open(&mut self) {
        self.set_state(state::FAIL);
    }

    /// `basic_fstream::close`: releases the device; closing a closed stream sets `failbit`.
    /// Example: `stream.close()`.
    pub fn close(&mut self) {
        self.borrowed_session = None;
        match self.device.take() {
            Some(mut device) => {
                Self::sync_device(&mut self.pending, &mut self.cursor, &mut *device);
                if device.flush().is_err() {
                    self.set_state(state::FAIL);
                }
            }
            None => self.set_state(state::FAIL),
        }
        self.pending.clear();
        self.cursor = 0;
    }

    /// Reports whether a device is attached (`is_open()`); `stream.is_open()`.
    pub fn is_open(&self) -> bool {
        self.device.is_some()
    }

    /// `rdstate()`; combine with the [`state`] bits; `stream.rdstate() & state::EOF`.
    pub fn rdstate(&self) -> u8 {
        self.state
    }

    /// `good()`: no state bit is set; `stream.good()`.
    pub fn good(&self) -> bool {
        self.state == 0
    }

    /// `eof()`; `stream.eof()`.
    pub fn eof(&self) -> bool {
        self.state & state::EOF != 0
    }

    /// `fail()`: `failbit` or `badbit`; `stream.fail()`.
    pub fn fail(&self) -> bool {
        self.state & (state::FAIL | state::BAD) != 0
    }

    /// `bad()`; `stream.bad()`.
    pub fn bad(&self) -> bool {
        self.state & state::BAD != 0
    }

    /// `clear(state)`: replaces every bit; `stream.clear(0)`.
    pub fn clear(&mut self, bits: u8) {
        self.state = bits;
    }

    /// `setstate(bits)`: adds bits; `stream.set_state(state::FAIL)`.
    pub fn set_state(&mut self, bits: u8) {
        self.state |= bits;
    }

    /// `gcount()`: characters taken by the last unformatted input; `stream.gcount()`.
    pub fn gcount(&self) -> i64 {
        self.gcount
    }

    /// `precision()`; `stream.precision() == 6` for a new stream.
    pub fn precision(&self) -> usize {
        self.precision
    }

    /// `precision(n)`; the file drivers use 17; `stream.set_precision(17)`.
    pub fn set_precision(&mut self, precision: usize) {
        self.precision = precision;
    }

    /// `width()`; `stream.width()`.
    pub fn width(&self) -> i64 {
        self.width
    }

    /// `width(n)`, returning the previous width; `let old = stream.set_width(8190)`.
    pub fn set_width(&mut self, width: i64) -> i64 {
        std::mem::replace(&mut self.width, width)
    }

    /// Takes the device back, flushing pending reads; `let device = stream.into_device()`.
    pub fn into_device(mut self) -> Option<Box<dyn StreamDevice>> {
        let mut device = self.device.take()?;
        Self::sync_device(&mut self.pending, &mut self.cursor, &mut *device);
        Some(device)
    }
}

impl IoStream {
    /// `sgetc()`: the next byte without consuming it, `None` at end of input.
    pub(crate) fn peek_byte(&mut self) -> Option<u8> {
        if self.cursor == self.pending.len() && !self.refill() {
            return None;
        }
        Some(self.pending[self.cursor])
    }

    /// `sbumpc()`: consumes and returns the next byte.
    pub(crate) fn bump_byte(&mut self) -> Option<u8> {
        let byte = self.peek_byte()?;
        self.cursor += 1;
        Some(byte)
    }

    fn refill(&mut self) -> bool {
        if !self.readable {
            return false;
        }
        let Some(device) = self.device.as_mut() else {
            return false;
        };
        let mut pending = pending_read::PendingRead::new(
            &mut self.pending,
            &mut self.cursor,
            &mut self.state,
            self.borrowed_session.as_deref(),
        );
        let count = device.read(pending.receive(READ_CHUNK)).unwrap_or(0);
        pending.complete(count)
    }

    /// Returns unread look-ahead to the device so writes and positions see the logical offset.
    /// Borrowing fields separately retains the device slot during unwinds (#318).
    fn sync_device(
        pending_input_bytes: &mut Vec<u8>,
        pending_input_cursor: &mut usize,
        device: &mut dyn StreamDevice,
    ) {
        pending_sync::synchronize_legacy(pending_input_bytes, pending_input_cursor, device);
    }

    /// `sputn`: writes all bytes or reports how many were accepted.
    pub(crate) fn put_bytes(&mut self, bytes: &[u8]) -> usize {
        if !self.writable {
            return 0;
        }
        let Some(device) = self.device.as_mut() else {
            return 0;
        };
        if !pending_sync::synchronize_operation(
            &mut self.pending,
            &mut self.cursor,
            &mut **device,
            self.borrowed_session.as_deref(),
            &mut self.state,
        ) {
            return 0;
        }
        device.write_all(bytes).map_or(0, |()| bytes.len())
    }

    /// `pubseekoff(0, cur)`: the logical position, `-1` for a closed buffer.
    fn logical_position(&mut self) -> i64 {
        let Some(device) = self.device.as_mut() else {
            return -1;
        };
        if !pending_sync::synchronize_operation(
            &mut self.pending,
            &mut self.cursor,
            &mut **device,
            self.borrowed_session.as_deref(),
            &mut self.state,
        ) {
            return -1;
        }
        device.stream_position().map_or(-1, |p| p as i64)
    }
}

impl IoStream {
    /// The `istream::sentry`: skips C-locale spaces unless `noskipws`, and fails a stream
    /// that is not good or that reaches end of file while skipping.
    pub(crate) fn input_sentry(&mut self, noskipws: bool) -> bool {
        let mut error = 0;
        if self.good() && !noskipws {
            while self.peek_byte().is_some_and(is_c_space) {
                self.cursor += 1;
            }
            if self.peek_byte().is_none() {
                error |= state::EOF;
            }
        }
        if self.good() && error == 0 {
            return true;
        }
        self.set_state(error | state::FAIL);
        false
    }

    /// The `ostream::sentry`: succeeds on a good stream; a bad stream also gains `failbit`.
    pub(crate) fn output_sentry(&mut self) -> bool {
        if self.good() {
            return true;
        }
        if self.bad() {
            self.set_state(state::FAIL);
        }
        false
    }

    /// `get(char&)`: one byte, or `eofbit|failbit` leaving `value` unchanged; `stream.get(&mut c)`.
    pub fn get(&mut self, value: &mut u8) -> &mut Self {
        self.gcount = 0;
        let mut count = 0;
        if self.input_sentry(true) {
            let _ = input_engine::scan_byte(self, value, &mut count);
        }
        self.gcount = count as i64;
        if count == 0 {
            let bits = if self.good() {
                state::EOF | state::FAIL
            } else {
                state::FAIL
            };
            self.set_state(bits);
        }
        self
    }

    /// `getline(buffer, size, delimiter)`: stores at most `size - 1` bytes, consumes the
    /// delimiter, and fails on a full buffer or an empty extraction. The stream's buffer
    /// always receives its terminator, so `buffer` is cleared first.
    /// Example: `stream.getline(&mut line, 8192, b'\n')`.
    pub fn getline(&mut self, buffer: &mut Vec<u8>, size: i64, delimiter: u8) -> &mut Self {
        self.gcount = 0;
        buffer.clear();
        let mut error = 0;
        if self.input_sentry(true) {
            error = self.getline_body(buffer, size, delimiter);
        }
        if self.gcount == 0 {
            error |= state::FAIL;
        }
        self.set_state(error);
        self
    }

    fn getline_body(&mut self, buffer: &mut Vec<u8>, size: i64, delimiter: u8) -> u8 {
        let mut count = 0;
        let mut output = input_engine::VectorLine {
            bytes: buffer,
            limit: size,
        };
        let end = input_engine::scan_line(self, &mut output, delimiter, &mut count)
            .unwrap_or(input_engine::LineEnd::Eof);
        self.gcount = count as i64;
        match end {
            input_engine::LineEnd::Delimiter => 0,
            input_engine::LineEnd::Eof => state::EOF,
            input_engine::LineEnd::Capacity => state::FAIL,
        }
    }

    /// `read(buffer, n)`: fills the prefix it can; a short read sets `eofbit|failbit`.
    /// Example: `stream.read(&mut bytes[..4])`.
    pub fn read(&mut self, buffer: &mut [u8]) -> &mut Self {
        self.gcount = 0;
        if !self.input_sentry(true) {
            return self;
        }
        let mut count = 0;
        let _ = input_engine::scan_block(self, buffer, &mut count);
        self.gcount = count as i64;
        if count != buffer.len() {
            self.set_state(state::EOF | state::FAIL);
        }
        self
    }

    /// `write(bytes, n)`: a short write sets `badbit`; `stream.write(b"BINFILE")`.
    pub fn write(&mut self, bytes: &[u8]) -> &mut Self {
        if self.output_sentry() && self.put_bytes(bytes) != bytes.len() {
            self.set_state(state::BAD);
        }
        self
    }

    /// `tellg()`: the input position, or -1 when the sentry or the stream fails.
    /// Unlike `tellp`, a stream at end of file gains `failbit` here; `stream.tellg()`.
    pub fn tellg(&mut self) -> i64 {
        if !self.input_sentry(true) || self.fail() {
            return -1;
        }
        self.logical_position()
    }

    /// `seekg(pos)`: clears `eofbit` first (N3168), then moves the input position unless
    /// the sentry or the stream fails; a refused position (negative, as `basic_filebuf`
    /// and `basic_stringbuf` refuse it, or a closed buffer) sets `failbit`. `gcount()`
    /// is kept (DR 60); `stream.seekg(0)`.
    pub fn seekg(&mut self, position: i64) -> &mut Self {
        self.state &= !state::EOF;
        if !self.input_sentry(true) || self.fail() {
            return self;
        }
        if !self.seek_device(position) {
            self.set_state(state::FAIL);
        }
        self
    }

    /// `pubseekpos(pos, in/out)`: true when the device accepted the absolute position.
    fn seek_device(&mut self, position: i64) -> bool {
        let Some(device) = self.device.as_mut() else {
            return false;
        };
        if !pending_sync::synchronize_operation(
            &mut self.pending,
            &mut self.cursor,
            &mut **device,
            self.borrowed_session.as_deref(),
            &mut self.state,
        ) {
            return false;
        }
        u64::try_from(position).is_ok_and(|offset| device.seek(SeekFrom::Start(offset)).is_ok())
    }

    /// Seeks the underlying device from `seek` after synchronizing pending buffers (#145).
    pub(crate) fn seek_origin_device(&mut self, seek: SeekFrom) -> Option<u64> {
        let device = self.device.as_mut()?;
        if !pending_sync::synchronize_operation(
            &mut self.pending,
            &mut self.cursor,
            &mut **device,
            self.borrowed_session.as_deref(),
            &mut self.state,
        ) {
            return None;
        }
        device.seek(seek).ok()
    }

    /// Move the output position without clearing EOF or input-count state (#136).
    ///
    /// ```
    /// use martensite_tkernel::storage::IoStream;
    /// let mut stream = IoStream::from_bytes(b"00payload".to_vec());
    /// stream.seekp(0).write(b"08");
    /// assert_eq!(stream.tellp(), 2);
    /// ```
    pub fn seekp(&mut self, position: i64) -> &mut Self {
        // EOF alone does not forbid positioning, even though the output sentry is false.
        self.output_sentry();
        if self.fail() {
            return self;
        }
        if !self.writable || !self.seek_device(position) {
            self.set_state(state::FAIL);
        }
        self
    }

    /// `tellp()`: the output position, or -1 when `fail()`; end of file does not matter.
    /// Example: `stream.tellp()`.
    pub fn tellp(&mut self) -> i64 {
        self.output_sentry();
        if self.fail() {
            return -1;
        }
        self.logical_position()
    }
}

/// `isspace` in the "C" locale.
pub(crate) fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}
