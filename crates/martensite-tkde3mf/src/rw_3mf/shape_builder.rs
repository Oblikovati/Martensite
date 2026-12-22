//! Shapes from the objects of a 3MF model: a face for each material of a mesh, shared by its
//! placements.
use super::parsed_model::{
    ObjectContent, ObjectReference, ParsedMesh, ParsedModel, ParsedObject, Placement,
};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Compound, Face, Shape};
use martensite_tkbrep::toptools::ShapeMapHasher;
use martensite_tkernel::ncollection::DataMap;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkernel::tcollection::{AsciiString, HAsciiString};
use martensite_tkmath::gp::{Point3, Transform3, Xyz};
use martensite_tkmath::poly::{Triangle, Triangulation};
use martensite_tkmath::toploc::Location;
use martensite_tkrwmesh::rw_mesh::{RwMeshCoordinateSystemConverter, RwMeshNodeAttributes};
use martensite_tkxcaf::xcaf_doc::{XCAFDocVisMaterial, XCAFDocVisMaterialCommon};
use std::collections::HashMap;

/// The names and styles of the shapes, as a mesh reader keeps them.
type ShapeAttributes = DataMap<Shape, RwMeshNodeAttributes, ShapeMapHasher>;

/// The triangles of one material, with their own nodes.
#[derive(Default)]
struct FacePart {
    nodes: Vec<Point3>,
    ranks: HashMap<u32, i32>,
    triangles: Vec<Triangle>,
}

/// Builds shapes; `ShapeBuilder::new(&model, &converter, &mut attributes)`.
pub(super) struct ShapeBuilder<'m> {
    model: &'m ParsedModel,
    converter: &'m RwMeshCoordinateSystemConverter,
    attributes: &'m mut ShapeAttributes,
    shapes: HashMap<u32, Shape>,
    materials: HashMap<u32, Handle<XCAFDocVisMaterial>>,
}

/// A rigid motion as a location in the target system, so that placements share their shape. The
/// kernel test refuses a scale or a shear and does not change the numbers.
fn rigid_location(
    placement: &Placement,
    converter: &RwMeshCoordinateSystemConverter,
) -> Option<Location> {
    if *placement == Placement::IDENTITY {
        return Some(Location::default());
    }
    if placement.determinant() < 0.0 {
        return None;
    }
    let mut trsf = Transform3::from_stored_rigid_coefficients(placement.rows).ok()?;
    converter.transform_transformation(&mut trsf);
    Some(Location::new(trsf))
}

impl FacePart {
    fn node(&mut self, vertex: u32, position: impl FnOnce() -> Point3) -> i32 {
        let nodes = &mut self.nodes;
        *self.ranks.entry(vertex).or_insert_with(|| {
            nodes.push(position());
            nodes.len() as i32
        })
    }
    fn face(&self) -> Result<Shape, Failure> {
        let (nodes, triangles) = (self.nodes.len() as i32, self.triangles.len() as i32);
        let mesh = Triangulation::with_sizes(nodes, triangles, false, false)?;
        for (index, node) in (1..).zip(&self.nodes) {
            mesh.set_node(index, *node)?;
        }
        for (index, triangle) in (1..).zip(&self.triangles) {
            mesh.set_triangle(index, *triangle)?;
        }
        let mut face = Face::default();
        BRepBuilder::default().make_face_with_triangulation(&mut face, &Handle::new(mesh))?;
        Ok(face.into_shape())
    }
}

/// A compound of the shapes, null without any.
fn compound_of(shapes: &[Shape]) -> Result<Shape, Failure> {
    if shapes.is_empty() {
        return Ok(Shape::default());
    }
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    for shape in shapes {
        builder.add(&mut compound, shape)?;
    }
    Ok(compound.into_shape())
}

/// The only shape as it is, or a compound of several.
fn joined(mut shapes: Vec<Shape>) -> Result<Shape, Failure> {
    if shapes.len() == 1 {
        return Ok(shapes.pop().unwrap_or_default());
    }
    compound_of(&shapes)
}

/// The name of an object. One without a name gets its identifier, because a document joins faces
/// without names into one part.
fn object_name(id: u32, object: &ParsedObject) -> AsciiString {
    if object.name.is_empty() {
        return AsciiString::new(&format!("Object {id}"));
    }
    AsciiString::new(&object.name)
}

impl<'m> ShapeBuilder<'m> {
    /// A builder that binds names and materials to its shapes.
    pub(super) fn new(
        model: &'m ParsedModel,
        converter: &'m RwMeshCoordinateSystemConverter,
        attributes: &'m mut ShapeAttributes,
    ) -> Self {
        Self {
            model,
            converter,
            attributes,
            shapes: HashMap::new(),
            materials: HashMap::new(),
        }
    }
    /// The shape of the build, null without triangles; `builder.build_shape()?`.
    ///
    /// Several items make one assembly: as separate roots of a document, the second placement of
    /// an object would hide the first.
    pub(super) fn build_shape(&mut self) -> Result<Shape, Failure> {
        joined(self.placed_parts(&self.model.items, &Placement::IDENTITY)?)
    }
    /// The shape of an item or a component, null without triangles.
    fn placed(&mut self, reference: &ObjectReference) -> Result<Shape, Failure> {
        let Some(location) = rigid_location(&reference.placement, self.converter) else {
            return self.made(reference.object, &reference.placement);
        };
        let shape = match self.shapes.get(&reference.object) {
            Some(shape) => shape.clone(),
            None => {
                let shape = self.made(reference.object, &Placement::IDENTITY)?;
                self.shapes.insert(reference.object, shape.clone());
                shape
            }
        };
        if shape.is_null() {
            return Ok(shape);
        }
        shape.located(&location, false)
    }
    /// The shape of an object with a placement in its coordinates.
    fn made(&mut self, id: u32, placement: &Placement) -> Result<Shape, Failure> {
        let model = self.model;
        let Some(object) = model.objects.get(&id) else {
            return Ok(Shape::default());
        };
        let shape = match &object.content {
            ObjectContent::Mesh(mesh) => self.mesh_shape(mesh, placement)?,
            // Also one component makes a compound: it must keep a name of its own.
            ObjectContent::Components(parts) => compound_of(&self.placed_parts(parts, placement)?)?,
        };
        if !shape.is_null() {
            let mut attributes = self.attributes.seek(&shape).cloned().unwrap_or_default();
            attributes.name = object_name(id, object);
            self.attributes.bind(shape.clone(), attributes);
        }
        Ok(shape)
    }
    fn placed_parts(
        &mut self,
        parts: &[ObjectReference],
        placement: &Placement,
    ) -> Result<Vec<Shape>, Failure> {
        let mut shapes = Vec::new();
        for part in parts {
            let shape = self.placed(&ObjectReference {
                object: part.object,
                placement: placement.after(&part.placement),
            })?;
            if !shape.is_null() {
                shapes.push(shape);
            }
        }
        Ok(shapes)
    }
    fn mesh_shape(&mut self, mesh: &ParsedMesh, placement: &Placement) -> Result<Shape, Failure> {
        let mut faces = Vec::new();
        for (material, part) in self.parts_of(mesh, placement) {
            let face = part.face()?;
            if let Some(material) = material {
                let mut attributes = RwMeshNodeAttributes::default();
                attributes.style.set_material(&self.material(material)?);
                self.attributes.bind(face.clone(), attributes);
            }
            faces.push(face);
        }
        joined(faces)
    }
    /// The triangles by material, in the order in which the materials first appear.
    fn parts_of(&self, mesh: &ParsedMesh, placement: &Placement) -> Vec<(Option<u32>, FacePart)> {
        // A mirror turns the triangles inside out; the format keeps the sign of the volume.
        let is_mirrored = placement.determinant() < 0.0;
        let mut parts: Vec<(Option<u32>, FacePart)> = Vec::new();
        let mut places: HashMap<Option<u32>, usize> = HashMap::new();
        for ([a, b, c], material) in mesh.triangles.iter().zip(&mesh.materials) {
            let place = *places.entry(*material).or_insert_with(|| {
                parts.push((*material, FacePart::default()));
                parts.len() - 1
            });
            let part = &mut parts[place].1;
            let corners = if is_mirrored { [a, c, b] } else { [a, b, c] };
            let point = |vertex: u32| self.position(placement, mesh.vertices[vertex as usize]);
            let [a, b, c] = corners.map(|vertex| part.node(*vertex, || point(*vertex)));
            part.triangles.push(Triangle::new(a, b, c));
        }
        parts
    }
    /// A vertex of the file, placed, in the target system.
    fn position(&self, placement: &Placement, vertex: [f64; 3]) -> Point3 {
        let [x, y, z] = placement.apply(vertex);
        let mut position = Xyz::new(x, y, z);
        self.converter.transform_position(&mut position);
        Point3::from(position)
    }
    /// The document material of a base material, made once.
    fn material(&mut self, rank: u32) -> Result<Handle<XCAFDocVisMaterial>, Failure> {
        if let Some(known) = self.materials.get(&rank) {
            return Ok(known.clone());
        }
        let base = &self.model.materials[rank as usize];
        let material = XCAFDocVisMaterial::new();
        material.set_common_material(&XCAFDocVisMaterialCommon {
            diffuse_color: *base.color.rgb(),
            transparency: 1.0 - base.color.alpha(),
            ..XCAFDocVisMaterialCommon::default()
        })?;
        material.set_raw_name(&Handle::new(HAsciiString::from(AsciiString::new(
            &base.name,
        ))));
        let handle = Handle::new(material);
        self.materials.insert(rank, handle.clone());
        Ok(handle)
    }
}
