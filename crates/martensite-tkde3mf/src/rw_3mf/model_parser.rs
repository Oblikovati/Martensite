//! Reading the XML of a 3MF model: the core specification, in one forward pass.
use super::model_unit::ModelUnit;
use super::parsed_model::{
    ObjectContent, ObjectReference, ParsedMaterial, ParsedMesh, ParsedModel, ParsedObject,
    Placement, parse_placement,
};
use super::xml_cursor::{XmlCursor, XmlElement};
use super::{CORE_NAMESPACE, invalid_file};
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkernel::standard::Failure;
use std::collections::HashMap;

/// Objects of objects multiply: a small file could otherwise ask for more shapes than fit in
/// memory, or for a recursion deeper than the stack.
const MAX_DEPTH: usize = 64;
const MAX_MESHES: usize = 1 << 20;

const ID: &str = "a resource identifier";
const INDEX: &str = "an index";
const NUMBER: &str = "a finite number";

struct ModelParser<'i> {
    cursor: XmlCursor<'i>,
    model: ParsedModel,
    /// The material ranks of each `basematerials` group.
    groups: HashMap<u32, Vec<u32>>,
}

/// The default property of an object, and the group of its triangles without one.
struct ObjectProperty {
    group: Option<u32>,
    material: Option<u32>,
}

/// Reads a model; `let model = parse_model(&xml)?;`.
pub(super) fn parse_model(xml: &[u8]) -> Result<ParsedModel, Failure> {
    let mut parser = ModelParser {
        cursor: XmlCursor::new(xml, CORE_NAMESPACE)?,
        model: ParsedModel::default(),
        groups: HashMap::new(),
    };
    let root = parser.cursor.next_child()?;
    let Some(root) = root.filter(|root| root.name() == "model") else {
        return Err(invalid_file(&format!(
            "the XML has no root <model> of namespace {CORE_NAMESPACE}; expected one"
        )));
    };
    parser.read_model(&root)?;
    Ok(parser.model)
}

fn coordinate(element: &XmlElement<'_>, name: &str) -> Result<f64, Failure> {
    let value = element.parsed::<f64>(name, NUMBER)?;
    value.filter(|value| value.is_finite()).ok_or_else(|| {
        invalid_file(&format!(
            "attribute {name} of <{}> is {value:?}; expected {NUMBER}",
            element.name()
        ))
    })
}

fn required_number(element: &XmlElement<'_>, name: &str, expected: &str) -> Result<u32, Failure> {
    element.required(name)?;
    Ok(element.parsed(name, expected)?.unwrap_or_default())
}

/// `#RRGGBB` or `#RRGGBBAA`; the kernel would also take shorter forms.
fn display_color(element: &XmlElement<'_>) -> Result<ColorRgba, Failure> {
    let text = element.required("displaycolor")?;
    let is_long = matches!(text.trim().len(), 7 | 9) && text.trim().starts_with('#');
    ColorRgba::from_hex(text.trim(), false)
        .filter(|_| is_long)
        .ok_or_else(|| {
            invalid_file(&format!(
                "displaycolor=\"{text}\"; expected #RRGGBB or #RRGGBBAA"
            ))
        })
}

fn check_corners(corners: &[u32; 3], count: usize) -> Result<(), Failure> {
    let [a, b, c] = corners;
    let is_in_range = corners.iter().all(|corner| (*corner as usize) < count);
    if is_in_range && a != b && b != c && c != a {
        return Ok(());
    }
    Err(invalid_file(&format!(
        "a triangle has vertices {corners:?}; expected three different indices below {count}"
    )))
}

impl<'i> ModelParser<'i> {
    fn read_model(&mut self, root: &XmlElement<'i>) -> Result<(), Failure> {
        self.check_extensions(root)?;
        if let Some(name) = root.attribute("unit")? {
            self.model.unit = ModelUnit::from_name(name.trim()).ok_or_else(|| {
                invalid_file(&format!(
                    "unit=\"{name}\"; expected micron, millimeter, centimeter, inch, foot or meter"
                ))
            })?;
        }
        while let Some(child) = self.cursor.next_child()? {
            match child.name() {
                "metadata" => self.read_metadata(&child)?,
                "resources" => self.read_resources()?,
                "build" => self.model.items = self.read_references("item")?,
                _ => self.cursor.skip()?,
            }
        }
        let items = &self.model.items;
        self.check_size(items).map(drop)
    }
    /// A reader must refuse a file that needs an extension that it does not have.
    fn check_extensions(&self, root: &XmlElement<'i>) -> Result<(), Failure> {
        let required = root.attribute("requiredextensions")?.unwrap_or_default();
        for prefix in required.split_whitespace() {
            let namespace = self.cursor.namespace_of(prefix);
            if namespace.as_deref() != Some(CORE_NAMESPACE) {
                return Err(invalid_file(&format!(
                    "the model requires extension {prefix} ({}); expected only the core specification",
                    namespace.as_deref().unwrap_or("not declared")
                )));
            }
        }
        Ok(())
    }
    fn read_metadata(&mut self, element: &XmlElement<'i>) -> Result<(), Failure> {
        let name = element.required("name")?.into_owned();
        let text = self.cursor.text()?;
        self.model.metadata.push((name, text));
        Ok(())
    }
    fn read_resources(&mut self) -> Result<(), Failure> {
        while let Some(child) = self.cursor.next_child()? {
            match child.name() {
                "basematerials" => self.read_materials(&child)?,
                "object" => self.read_object(&child)?,
                _ => self.cursor.skip()?,
            }
        }
        Ok(())
    }
    fn read_materials(&mut self, element: &XmlElement<'i>) -> Result<(), Failure> {
        let id = required_number(element, "id", ID)?;
        let mut ranks = Vec::new();
        while let Some(child) = self.cursor.next_child()? {
            if child.name() == "base" {
                ranks.push(self.model.materials.len() as u32);
                self.model.materials.push(ParsedMaterial {
                    name: child.required("name")?.into_owned(),
                    color: display_color(&child)?,
                });
            }
            self.cursor.skip()?;
        }
        self.groups.insert(id, ranks);
        Ok(())
    }
    /// The material at an index of a group; none, with a note, for a group of an extension.
    fn material(&mut self, group: Option<u32>, index: u32) -> Result<Option<u32>, Failure> {
        let Some(ranks) = group.and_then(|group| self.groups.get(&group)) else {
            self.model.has_unknown_properties = true;
            return Ok(None);
        };
        ranks.get(index as usize).copied().map(Some).ok_or_else(|| {
            invalid_file(&format!(
                "a property has index {index}; expected less than the {} materials of its group",
                ranks.len()
            ))
        })
    }
    fn read_object(&mut self, element: &XmlElement<'i>) -> Result<(), Failure> {
        let id = required_number(element, "id", ID)?;
        let name = element.attribute("name")?.unwrap_or_default().into_owned();
        let property = self.object_property(element)?;
        let content = self.read_content(id, &property)?;
        let (depth, meshes) = match &content {
            ObjectContent::Mesh(_) => (1, 1),
            ObjectContent::Components(parts) => self.check_size(parts)?,
        };
        let object = ParsedObject {
            name,
            content,
            depth,
            meshes,
        };
        if self.model.objects.insert(id, object).is_some() {
            return Err(invalid_file(&format!(
                "two objects have identifier {id}; expected unique identifiers"
            )));
        }
        Ok(())
    }
    fn object_property(&mut self, element: &XmlElement<'i>) -> Result<ObjectProperty, Failure> {
        let group = element.parsed("pid", ID)?;
        let index = element.parsed("pindex", INDEX)?;
        let material = match group {
            Some(_) => self.material(group, index.unwrap_or(0))?,
            None => None,
        };
        Ok(ObjectProperty { group, material })
    }
    fn read_content(
        &mut self,
        id: u32,
        property: &ObjectProperty,
    ) -> Result<ObjectContent, Failure> {
        let mut content = None;
        while let Some(child) = self.cursor.next_child()? {
            match child.name() {
                "mesh" => content = Some(ObjectContent::Mesh(self.read_mesh(property)?)),
                "components" => {
                    let parts = self.read_references("component")?;
                    content = Some(ObjectContent::Components(parts));
                }
                _ => self.cursor.skip()?,
            }
        }
        let wanted = "expected a <mesh> or <components>";
        content.ok_or_else(|| invalid_file(&format!("object {id} has no content; {wanted}")))
    }
    fn read_mesh(&mut self, property: &ObjectProperty) -> Result<ParsedMesh, Failure> {
        let mut mesh = ParsedMesh::default();
        while let Some(child) = self.cursor.next_child()? {
            match child.name() {
                "vertices" => self.read_vertices(&mut mesh)?,
                "triangles" => self.read_triangles(&mut mesh, property)?,
                _ => self.cursor.skip()?,
            }
        }
        let count = mesh.vertices.len();
        mesh.triangles
            .iter()
            .try_for_each(|corners| check_corners(corners, count))?;
        Ok(mesh)
    }
    fn read_vertices(&mut self, mesh: &mut ParsedMesh) -> Result<(), Failure> {
        while let Some(child) = self.cursor.next_child()? {
            if child.name() == "vertex" {
                mesh.vertices.push([
                    coordinate(&child, "x")?,
                    coordinate(&child, "y")?,
                    coordinate(&child, "z")?,
                ]);
            }
            self.cursor.skip()?;
        }
        Ok(())
    }
    fn read_triangles(
        &mut self,
        mesh: &mut ParsedMesh,
        property: &ObjectProperty,
    ) -> Result<(), Failure> {
        while let Some(child) = self.cursor.next_child()? {
            if child.name() == "triangle" {
                mesh.triangles.push([
                    required_number(&child, "v1", INDEX)?,
                    required_number(&child, "v2", INDEX)?,
                    required_number(&child, "v3", INDEX)?,
                ]);
                mesh.materials
                    .push(self.triangle_material(&child, property)?);
            }
            self.cursor.skip()?;
        }
        Ok(())
    }
    /// A triangle has one material: the format asks for the same `p1`, `p2` and `p3`.
    fn triangle_material(
        &mut self,
        triangle: &XmlElement<'i>,
        property: &ObjectProperty,
    ) -> Result<Option<u32>, Failure> {
        let group = triangle.parsed("pid", ID)?.or(property.group);
        match triangle.parsed("p1", INDEX)? {
            Some(index) => self.material(group, index),
            None => Ok(property.material),
        }
    }
    /// The children of the open element that refer to objects defined before them.
    fn read_references(&mut self, name: &str) -> Result<Vec<ObjectReference>, Failure> {
        let mut references = Vec::new();
        while let Some(child) = self.cursor.next_child()? {
            if child.name() == name {
                let object = required_number(&child, "objectid", ID)?;
                if !self.model.objects.contains_key(&object) {
                    return Err(invalid_file(&format!(
                        "<{name}> refers to object {object}; expected one defined before it"
                    )));
                }
                let transform = child.attribute("transform")?;
                let placement =
                    transform.map_or(Ok(Placement::IDENTITY), |text| parse_placement(&text))?;
                references.push(ObjectReference { object, placement });
            }
            self.cursor.skip()?;
        }
        Ok(references)
    }
    /// The depth and the meshes of an object with these parts, within the limits.
    fn check_size(&self, parts: &[ObjectReference]) -> Result<(usize, usize), Failure> {
        let objects = || {
            parts
                .iter()
                .filter_map(|p| self.model.objects.get(&p.object))
        };
        let depth = 1 + objects().map(|object| object.depth).max().unwrap_or(0);
        let meshes = objects().fold(0_usize, |sum, object| sum.saturating_add(object.meshes));
        if depth > MAX_DEPTH || meshes > MAX_MESHES {
            return Err(invalid_file(&format!(
                "components make {meshes} meshes on {depth} levels; expected at most {MAX_MESHES} on {MAX_DEPTH}"
            )));
        }
        Ok((depth, meshes))
    }
}

#[cfg(test)]
#[path = "model_parser_tests.rs"]
mod tests;
