//! A forward cursor over the elements of one XML namespace; the only use of the XML library.
use super::invalid_file;
use martensite_tkernel::standard::Failure;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;
use std::borrow::Cow;
use std::str::FromStr;

/// An open element; its attributes stay readable while the cursor moves on.
pub(super) struct XmlElement<'i> {
    start: BytesStart<'i>,
}

impl XmlElement<'_> {
    /// The name without a prefix; `element.name() == "object"`.
    pub(super) fn name(&self) -> &str {
        self.start.name().local_name().into_inner()
    }
    /// The value of an attribute without a prefix; `element.attribute("id")?`.
    pub(super) fn attribute(&self, name: &str) -> Result<Option<Cow<'_, str>>, Failure> {
        for attribute in self.start.attributes() {
            let attribute = attribute.map_err(|error| {
                invalid_file(&format!(
                    "element <{}> has a bad attribute: {error}",
                    self.name()
                ))
            })?;
            if attribute.key.into_inner() == name {
                let value = attribute.normalized_value(XmlVersion::Implicit1_0);
                return value.map(Some).map_err(|error| {
                    invalid_file(&format!("attribute {name} cannot be read: {error}"))
                });
            }
        }
        Ok(None)
    }
    /// The value of an attribute that must be there; `element.required("objectid")?`.
    pub(super) fn required(&self, name: &str) -> Result<Cow<'_, str>, Failure> {
        self.attribute(name)?.ok_or_else(|| {
            invalid_file(&format!(
                "element <{}> has no attribute {name}; expected one",
                self.name()
            ))
        })
    }
    /// An attribute as a number, without the white space around it;
    /// `element.parsed::<u32>("pid", "a resource identifier")?`.
    pub(super) fn parsed<T: FromStr>(
        &self,
        name: &str,
        expected: &str,
    ) -> Result<Option<T>, Failure> {
        let Some(text) = self.attribute(name)? else {
            return Ok(None);
        };
        text.trim().parse().map(Some).map_err(|_| {
            invalid_file(&format!(
                "attribute {name}=\"{text}\" of <{}>; expected {expected}",
                self.name()
            ))
        })
    }
}

/// The cursor; each loop over [`Self::next_child`] ends with the element it started in.
pub(super) struct XmlCursor<'i> {
    reader: NsReader<&'i [u8]>,
    namespace: &'static str,
    depth: usize,
}

fn text_of(bytes: &[u8]) -> Result<&str, Failure> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| invalid_file(&format!("the XML is not UTF-8: {error}")))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text))
}

fn reference_text(reference: &BytesRef<'_>) -> Result<String, Failure> {
    let unknown = || {
        invalid_file(&format!(
            "the XML has the entity &{};; expected a predefined one or a character",
            reference.xml10_content()
        ))
    };
    if let Some(character) = reference.resolve_char_ref().map_err(|_| unknown())? {
        return Ok(character.to_string());
    }
    let resolved = resolve_predefined_entity(&reference.xml10_content());
    resolved.map(str::to_string).ok_or_else(unknown)
}

impl<'i> XmlCursor<'i> {
    /// A cursor at the start of a document; `XmlCursor::new(&bytes, CORE_NAMESPACE)?`.
    pub(super) fn new(bytes: &'i [u8], namespace: &'static str) -> Result<Self, Failure> {
        let mut reader = NsReader::from_str(text_of(bytes)?);
        reader.config_mut().expand_empty_elements = true;
        Ok(Self {
            reader,
            namespace,
            depth: 0,
        })
    }
    /// The next event, and whether it is an element of the namespace.
    fn event(&mut self) -> Result<(bool, Event<'i>), Failure> {
        let namespace = self.namespace;
        let at = self.reader.buffer_position();
        let (resolved, event) = self
            .reader
            .read_resolved_event()
            .map_err(|error| invalid_file(&format!("bad XML after byte {at}: {error}")))?;
        let is_known = resolved == ResolveResult::Bound(Namespace(namespace));
        self.follow(&event)?;
        Ok((is_known, event))
    }
    /// Counts the open elements, and refuses what no model may have.
    fn follow(&mut self, event: &Event<'i>) -> Result<(), Failure> {
        match event {
            Event::Start(_) => self.depth += 1,
            Event::End(_) => self.depth = self.depth.saturating_sub(1),
            // A cut file must not read as a smaller model.
            Event::Eof if self.depth > 0 => {
                return Err(invalid_file(&format!(
                    "the XML ends inside an element, {} levels deep; expected its end tag",
                    self.depth
                )));
            }
            // An entity of a DTD can expand without a bound; the format does not allow one.
            Event::DocType(_) => return Err(invalid_file("the XML has a DTD; expected none")),
            _ => {}
        }
        Ok(())
    }
    /// The next child of the namespace, or none at the end of the element;
    /// `while let Some(child) = cursor.next_child()? { .. }`.
    pub(super) fn next_child(&mut self) -> Result<Option<XmlElement<'i>>, Failure> {
        loop {
            match self.event()? {
                (true, Event::Start(start)) => return Ok(Some(XmlElement { start })),
                (false, Event::Start(_)) => self.skip()?,
                (_, Event::End(_) | Event::Eof) => return Ok(None),
                _ => {}
            }
        }
    }
    /// Passes the rest of the open element; `cursor.skip()?`.
    pub(super) fn skip(&mut self) -> Result<(), Failure> {
        self.text().map(drop)
    }
    /// The text of the open element, with that of its descendants; `cursor.text()?`.
    pub(super) fn text(&mut self) -> Result<String, Failure> {
        let (mut depth, mut text) = (1, String::new());
        while depth > 0 {
            match self.event()?.1 {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                Event::Text(part) => text.push_str(&part.xml10_content()),
                Event::CData(part) => text.push_str(&part.xml10_content()),
                Event::GeneralRef(reference) => text.push_str(&reference_text(&reference)?),
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(text)
    }
    /// The namespace of a prefix at this place; `cursor.namespace_of("m")`.
    pub(super) fn namespace_of(&self, prefix: &str) -> Option<String> {
        self.reader
            .resolver()
            .bindings()
            .find(|(declared, _)| {
                matches!(declared, quick_xml::name::PrefixDeclaration::Named(name) if *name == prefix)
            })
            .map(|(_, namespace)| namespace.0.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::XmlCursor;

    fn message_of(text: &str) -> String {
        let mut cursor = XmlCursor::new(text.as_bytes(), "n").unwrap();
        let mut result = cursor.next_child();
        while let Ok(Some(_)) = result {
            result = cursor.next_child();
        }
        result.err().unwrap().message().to_string()
    }

    #[test]
    fn children_of_other_namespaces_are_passed_with_their_content() {
        let text = "\u{feff}<a xmlns='n' xmlns:o='other'><o:x><b id='1'/></o:x><p:b xmlns:p='n' id=' 2 '/>\
                    <t>x &amp; &#65;<![CDATA[<]]></t></a>";
        let mut cursor = XmlCursor::new(text.as_bytes(), "n").unwrap();
        assert_eq!(cursor.next_child().unwrap().unwrap().name(), "a");
        assert_eq!(cursor.namespace_of("o").as_deref(), Some("other"));
        assert_eq!(cursor.namespace_of("z"), None);
        let child = cursor.next_child().unwrap().unwrap();
        assert_eq!(child.parsed::<u32>("id", "a number").unwrap(), Some(2));
        assert!(cursor.next_child().unwrap().is_none());
        assert_eq!(cursor.next_child().unwrap().unwrap().name(), "t");
        assert_eq!(cursor.text().unwrap(), "x & A<");
        assert!(cursor.next_child().unwrap().is_none());
    }

    #[test]
    fn bad_documents_are_refused() {
        assert!(message_of("<!DOCTYPE a [<!ENTITY e 'x'>]><a xmlns='n'>&e;</a>").contains("DTD"));
        let mut cursor = XmlCursor::new(b"<a xmlns='n'>&e;</a>", "n").unwrap();
        cursor.next_child().unwrap();
        assert!(cursor.text().unwrap_err().message().contains("&e;"));
        assert!(message_of("<a xmlns='n'><b></a>").contains("bad XML"));
        assert!(message_of("<a xmlns='n'><b>").contains("ends inside"));
        assert!(XmlCursor::new(&[0xff, 0xfe], "n").is_err());
    }

    #[test]
    fn a_missing_or_bad_attribute_is_named() {
        let mut cursor = XmlCursor::new(b"<a xmlns='n' id='x'/>", "n").unwrap();
        let element = cursor.next_child().unwrap().unwrap();
        let missing = element.required("z").unwrap_err();
        assert!(missing.message().contains("no attribute z"));
        let bad = element.parsed::<u32>("id", "a number").unwrap_err();
        assert!(bad.message().contains("id=\"x\""), "{bad:?}");
    }
}
