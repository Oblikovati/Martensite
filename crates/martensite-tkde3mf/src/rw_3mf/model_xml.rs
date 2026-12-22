//! The XML of a 3MF model.
use super::CORE_NAMESPACE;
use super::export_model::{ExportItem, ExportModel, ExportObject};
use std::io::{self, Write};

/// Text for an attribute or an element; XML has no form for most control characters.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push_str(&format!("&#{};", character as u32)),
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => out.push('\u{fffd}'),
            _ => out.push(character),
        }
    }
    out
}

/// The shortest decimal text that reads back as the same number, without an exponent.
fn write_number(sink: &mut impl Write, value: f64) -> io::Result<()> {
    // The sum removes the sign of a zero.
    write!(sink, "{}", value + 0.0)
}

/// Writes a complete model; `write_model(&mut sink, &model)?`.
pub(super) fn write_model(sink: &mut impl Write, model: &ExportModel) -> io::Result<()> {
    let (unit, first_id) = (model.unit.name(), first_object_id(model));
    writeln!(sink, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
    writeln!(sink, "<model unit=\"{unit}\" xmlns=\"{CORE_NAMESPACE}\">")?;
    for (name, text) in &model.metadata {
        let text = escaped(text);
        writeln!(sink, "<metadata name=\"{name}\">{text}</metadata>")?;
    }
    writeln!(sink, "<resources>")?;
    write_materials(sink, model)?;
    for (index, object) in model.objects.iter().enumerate() {
        write_object(sink, object, first_id + index)?;
    }
    writeln!(sink, "</resources>\n<build>")?;
    for item in &model.items {
        write_item(sink, item, first_id)?;
    }
    writeln!(sink, "</build>\n</model>")
}

/// The materials, when there are any, have the identifier 1.
fn first_object_id(model: &ExportModel) -> usize {
    1 + usize::from(!model.materials.is_empty())
}

fn write_materials(sink: &mut impl Write, model: &ExportModel) -> io::Result<()> {
    if model.materials.is_empty() {
        return Ok(());
    }
    writeln!(sink, "<basematerials id=\"1\">")?;
    for material in &model.materials {
        let (name, color) = (escaped(&material.name), &material.color);
        writeln!(sink, "<base name=\"{name}\" displaycolor=\"{color}\"/>")?;
    }
    writeln!(sink, "</basematerials>")
}

fn write_object(sink: &mut impl Write, object: &ExportObject, id: usize) -> io::Result<()> {
    let kind = if object.is_closed { "model" } else { "surface" };
    write!(sink, "<object id=\"{id}\" type=\"{kind}\"")?;
    if !object.name.is_empty() {
        write!(sink, " name=\"{}\"", escaped(&object.name))?;
    }
    if let Some(material) = object.materials.first() {
        write!(sink, " pid=\"1\" pindex=\"{material}\"")?;
    }
    writeln!(sink, ">\n<mesh>\n<vertices>")?;
    for vertex in &object.vertices {
        write_vertex(sink, vertex)?;
    }
    writeln!(sink, "</vertices>\n<triangles>")?;
    write_triangles(sink, object)?;
    writeln!(sink, "</triangles>\n</mesh>\n</object>")
}

/// The first material is that of the object, and only other ones are on the triangles.
fn write_triangles(sink: &mut impl Write, object: &ExportObject) -> io::Result<()> {
    let default = object.materials.first();
    for (index, [a, b, c]) in object.triangles.iter().enumerate() {
        write!(sink, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"")?;
        let own = object.materials.get(index);
        if let Some(material) = own.filter(|_| own != default) {
            write!(sink, " pid=\"1\" p1=\"{material}\"")?;
        }
        writeln!(sink, "/>")?;
    }
    Ok(())
}

fn write_vertex(sink: &mut impl Write, vertex: &[f64; 3]) -> io::Result<()> {
    write!(sink, "<vertex")?;
    for (axis, value) in ["x", "y", "z"].iter().zip(vertex) {
        write!(sink, " {axis}=\"")?;
        write_number(sink, *value)?;
        write!(sink, "\"")?;
    }
    writeln!(sink, "/>")
}

fn write_item(sink: &mut impl Write, item: &ExportItem, first_id: usize) -> io::Result<()> {
    write!(sink, "<item objectid=\"{}\"", first_id + item.object)?;
    if let Some(matrix) = &item.transform {
        write!(sink, " transform=\"")?;
        for (index, value) in matrix.iter().enumerate() {
            if index > 0 {
                write!(sink, " ")?;
            }
            write_number(sink, *value)?;
        }
        write!(sink, "\"")?;
    }
    writeln!(sink, "/>")
}

#[cfg(test)]
mod tests {
    use super::{escaped, write_number};

    #[test]
    fn text_is_escaped() {
        assert_eq!(
            escaped("<a & \"b\">\n\u{1}é"),
            "&lt;a &amp; &quot;b&quot;&gt;&#10;\u{fffd}é"
        );
    }

    #[test]
    fn numbers_read_back_as_they_were() {
        for value in [0.1, -1.0 / 3.0, 1e-9, 123_456_789.125, f64::MIN_POSITIVE] {
            let mut text = Vec::new();
            write_number(&mut text, value).unwrap();
            let text = String::from_utf8(text).unwrap();
            assert!(!text.contains('e'), "{text}");
            assert_eq!(text.parse::<f64>().unwrap(), value);
        }
        let mut zero = Vec::new();
        write_number(&mut zero, -0.0).unwrap();
        assert_eq!(zero, b"0");
    }
}
