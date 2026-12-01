//! The printing of the sections an IGES writer holds.
use super::writer::{MAXCARS_G, MAXCARS_P};
use super::{IgesDataIgesWriter, IgesDataTextLines};
use martensite_tkernel::{
    standard::{Failure, Handle},
    tcollection::HAsciiString,
};
use martensite_tkxsbase::interface::interface_error;
use std::io::{self, Write};

const SPACES: [u8; 80] = [b' '; 80];

/// Writes a line as it is, or enciphered: each character is exclusive-ored with 150 to 153 in turn.
fn write_piece(s: &mut dyn Write, fnes: bool, ligne: &[u8]) -> io::Result<()> {
    if !fnes {
        return s.write_all(ligne);
    }
    let mut coded = [0u8; 80];
    let n = ligne.len().min(80);
    for (i, (&byte, out)) in ligne[..n].iter().zip(coded[..n].iter_mut()).enumerate() {
        *out = byte ^ (150 + (i & 3) as u8);
    }
    s.write_all(&coded[..n])
}

fn write_spaces(s: &mut dyn Write, fnes: bool, mut missing: usize) -> io::Result<()> {
    while missing > 0 {
        let n = missing.min(SPACES.len());
        write_piece(s, fnes, &SPACES[..n])?;
        missing -= n;
    }
    Ok(())
}

/// Writes a section line: its text, blanks up to `width`, then the end of line.
fn write_section_line(
    s: &mut dyn Write,
    fnes: bool,
    line: Option<&Handle<HAsciiString>>,
    width: i32,
    finlin: &[u8],
) -> io::Result<()> {
    let content_len = if let Some(text) = line.and_then(Handle::get) {
        let guard = text.string();
        let bytes = guard.as_bytes();
        write_piece(s, fnes, bytes)?;
        bytes.len()
    } else {
        0
    };
    let missing = usize::try_from(width - content_len as i32).unwrap_or(0);
    // The blanks are enciphered on their own, from the start of the pattern.
    write_spaces(s, fnes, missing)?;
    write_piece(s, fnes, finlin)?;
    s.write_all(b"\n")
}

fn write_text_field(buf: &mut Vec<u8>, text: &[u8; 9]) -> io::Result<()> {
    let end = text.iter().position(|byte| *byte == 0).unwrap_or(8);
    let slice = &text[..end];
    if slice.is_ascii() {
        if end < 8 {
            buf.extend_from_slice(&SPACES[..8 - end]);
        }
        buf.extend_from_slice(slice);
        Ok(())
    } else {
        write!(buf, "{:>8}", String::from_utf8_lossy(slice))
    }
}

/// `%2.2d`: two digits at least, the sign apart.
fn write_two_digits(buf: &mut Vec<u8>, value: i32) -> io::Result<()> {
    if value < 0 {
        write!(buf, "-{:02}", -i64::from(value))
    } else {
        write!(buf, "{value:02}")
    }
}

impl IgesDataIgesWriter {
    /// Prints the file; false when the stream fails.
    ///
    /// # Errors
    /// An interface failure when the sections are not all there.
    pub fn print(&self, s: &mut dyn Write) -> Result<bool, Failure> {
        if self.thesect != 4 {
            return Err(interface_error(&format!(
                "IGES writer not ready to print: at section {}; expected 4",
                self.thesect
            )));
        }
        Ok(self.print_sections(s).is_ok())
    }
    fn print_sections(&self, s: &mut dyn Write) -> io::Result<()> {
        let fnes = self.themodew >= 10;
        let mut buf = Vec::with_capacity(96);
        let nbs = self.print_start(s, fnes, &mut buf)?;
        let nbg = self.print_lines(s, fnes, &self.thehead, 'G', &mut buf)?;
        let nbd = self.thedirs.len() as i32 - 1;
        self.print_directory(s, fnes, nbd, &mut buf)?;
        self.print_parameters(s, fnes, nbd, &mut buf)?;
        let last = self.thepnum.last().copied().unwrap_or(1) - 1;
        buf.clear();
        write!(
            &mut buf,
            "S{nbs:7}G{nbg:7}D{:7}P{last:7}                                        T0000001",
            nbd * 2
        )?;
        write_piece(s, fnes, &buf)?;
        s.write_all(b"\n")?;
        s.flush()
    }
    fn print_start(&self, s: &mut dyn Write, fnes: bool, buf: &mut Vec<u8>) -> io::Result<i32> {
        if self.thestar.is_some() {
            return self.print_lines(s, fnes, &self.thestar, 'S', buf);
        }
        if fnes {
            s.write_all(
                b"                              ***  EUCLID/STRIM  DESKTOP CLIPBOARD  ***\n",
            )?;
        }
        buf.clear();
        buf.extend_from_slice(&SPACES[..72]);
        buf.extend_from_slice(b"S0000001");
        write_piece(s, fnes, buf)?;
        s.write_all(b"\n")?;
        Ok(1)
    }
    fn print_lines(
        &self,
        s: &mut dyn Write,
        fnes: bool,
        lines: &Handle<IgesDataTextLines>,
        section: char,
        buf: &mut Vec<u8>,
    ) -> io::Result<i32> {
        let Some(live) = lines.get() else {
            return Ok(0);
        };
        live.sequence(|items| {
            let nb = items.length();
            for i in 1..=nb {
                buf.clear();
                write!(buf, "{section}{i:07}")?;
                let line = usize::try_from(i)
                    .ok()
                    .and_then(|idx| items.value(idx).ok());
                write_section_line(s, fnes, line, MAXCARS_G, buf)?;
            }
            Ok(nb)
        })
    }
    fn print_directory(
        &self,
        s: &mut dyn Write,
        fnes: bool,
        nbd: i32,
        buf: &mut Vec<u8>,
    ) -> io::Result<()> {
        for i in 1..=nbd {
            let fields = self.thedirs[i as usize].values();
            let v = fields.values;
            let start = self.thepnum.get(i as usize - 1).copied().unwrap_or(0);
            let next = self.thepnum.get(i as usize).copied().unwrap_or(0);
            buf.clear();
            write!(
                buf,
                "{:8}{start:8}{:8}{:8}{:8}{:8}{:8}{:8}",
                v[0], v[2], v[3], v[4], v[5], v[6], v[7],
            )?;
            write_two_digits(buf, v[8])?;
            write_two_digits(buf, v[9])?;
            write_two_digits(buf, v[10])?;
            write_two_digits(buf, v[11])?;
            write!(buf, "D{:07}", 2 * i - 1)?;
            write_piece(s, fnes, buf)?;
            s.write_all(b"\n")?;
            buf.clear();
            write!(
                buf,
                "{:8}{:8}{:8}{:8}{:8}",
                v[0],
                v[13],
                v[14],
                next - start,
                v[16],
            )?;
            write_text_field(buf, &fields.res1)?;
            write_text_field(buf, &fields.res2)?;
            write_text_field(buf, &fields.label)?;
            write_text_field(buf, &fields.subscript)?;
            write!(buf, "D{:07}", 2 * i)?;
            write_piece(s, fnes, buf)?;
            s.write_all(b"\n")?;
        }
        Ok(())
    }
    fn print_parameters(
        &self,
        s: &mut dyn Write,
        fnes: bool,
        nbd: i32,
        buf: &mut Vec<u8>,
    ) -> io::Result<()> {
        let Some(live) = self.thepars.get() else {
            for i in 1..=nbd {
                let start = self.thepnum.get(i as usize - 1).copied().unwrap_or(0);
                let next = self.thepnum.get(i as usize).copied().unwrap_or(0);
                for j in start..next {
                    buf.clear();
                    write!(buf, " {:07}P{j:07}", 2 * i - 1)?;
                    write_section_line(s, fnes, None, MAXCARS_P, buf)?;
                }
            }
            return Ok(());
        };
        live.sequence(|items| {
            for i in 1..=nbd {
                let start = self.thepnum.get(i as usize - 1).copied().unwrap_or(0);
                let next = self.thepnum.get(i as usize).copied().unwrap_or(0);
                for j in start..next {
                    buf.clear();
                    write!(buf, " {:07}P{j:07}", 2 * i - 1)?;
                    let line = usize::try_from(j)
                        .ok()
                        .and_then(|idx| items.value(idx).ok());
                    write_section_line(s, fnes, line, MAXCARS_P, buf)?;
                }
            }
            Ok(())
        })
    }
}
