//! Shapes from the nodes of a glTF scene: a face for each primitive, a mesh shared by its nodes.
use super::invalid_file;
use super::parsed_gltf::{ParsedGltf, ParsedPrimitive};
use martensite_tkbrep::topods::Shape;
use martensite_tkbrep::toptools::ShapeMapHasher;
use martensite_tkernel::ncollection::DataMap;
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkernel::tcollection::{AsciiString, HAsciiString};
use martensite_tkmath::gp::{Point3, Xyz};
use martensite_tkmath::poly::Triangle;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshCoordinateSystemConverter, RwMeshNodeAttributes, RwMeshPlacement, rw_mesh_compound_of,
    rw_mesh_joined, rw_mesh_triangulated_face,
};
use martensite_tkxcaf::xcaf_doc::{XCAFDocVisMaterial, XCAFDocVisMaterialPbr};
use std::collections::HashMap;

/// The names and styles of the shapes, as a mesh reader keeps them.
type ShapeAttributes = DataMap<Shape, RwMeshNodeAttributes, ShapeMapHasher>;

/// Builds shapes; `SceneBuilder::new(&model, &converter, &mut attributes)`.
pub(super) struct SceneBuilder<'m> {
    model: &'m ParsedGltf,
    converter: &'m RwMeshCoordinateSystemConverter,
    attributes: &'m mut ShapeAttributes,
    meshes: HashMap<usize, Shape>,
    materials: HashMap<usize, Handle<XCAFDocVisMaterial>>,
    /// The nodes from a root to the current one, which must not come again below themselves.
    path: Vec<usize>,
}

/// The color of the factors of a file; the format keeps them within 0 and 1.
fn color_of(factors: [f64; 4]) -> Result<ColorRgba, Failure> {
    let [red, green, blue, alpha] = factors.map(|value| value as f32);
    ColorRgba::new(red, green, blue, alpha).map_err(|_| {
        invalid_file(&format!(
            "baseColorFactor is {factors:?}; expected four numbers within 0 and 1"
        ))
    })
}

fn name_of(name: &str, kind: &str, index: usize) -> AsciiString {
    if name.is_empty() {
        return AsciiString::new(&format!("{kind} {index}"));
    }
    AsciiString::new(name)
}

impl<'m> SceneBuilder<'m> {
    /// A builder that binds names and materials to its shapes.
    pub(super) fn new(
        model: &'m ParsedGltf,
        converter: &'m RwMeshCoordinateSystemConverter,
        attributes: &'m mut ShapeAttributes,
    ) -> Self {
        Self {
            model,
            converter,
            attributes,
            meshes: HashMap::new(),
            materials: HashMap::new(),
            path: Vec::new(),
        }
    }
    /// The shape of the scene, null without triangles; several roots make one assembly, as in the
    /// 3MF reader; `builder.build_shape()?`.
    pub(super) fn build_shape(&mut self) -> Result<Shape, Failure> {
        let mut shapes = Vec::new();
        for root in &self.model.roots {
            self.push_placed(&mut shapes, *root, &RwMeshPlacement::IDENTITY)?;
        }
        rw_mesh_joined(shapes)
    }
    fn push_placed(
        &mut self,
        shapes: &mut Vec<Shape>,
        node: usize,
        outer: &RwMeshPlacement,
    ) -> Result<(), Failure> {
        let shape = self.placed(node, outer)?;
        if !shape.is_null() {
            shapes.push(shape);
        }
        Ok(())
    }
    /// The shape of a node in its parent: a rigid placement is a location of a shared shape, and
    /// another one is baked into the nodes of its meshes.
    fn placed(&mut self, node: usize, outer: &RwMeshPlacement) -> Result<Shape, Failure> {
        let placement = outer.after(&self.model.nodes[node].placement);
        let Some(location) = placement.rigid_location(self.converter) else {
            return self.made(node, &placement);
        };
        let shape = self.made(node, &RwMeshPlacement::IDENTITY)?;
        if shape.is_null() || location.is_identity() {
            return Ok(shape);
        }
        let placed = shape.located(&location, false)?;
        self.name(&placed, &self.model.nodes[node].name, node);
        Ok(placed)
    }
    fn name(&mut self, shape: &Shape, name: &str, index: usize) {
        let mut attributes = self.attributes.seek(shape).cloned().unwrap_or_default();
        attributes.name = name_of(name, "Node", index);
        self.attributes.bind(shape.clone(), attributes);
    }
    /// The shape of a node with a placement in its coordinates: its mesh and its children. A node
    /// with children is a compound with the name of the node; a mesh keeps the name of its mesh.
    fn made(&mut self, index: usize, placement: &RwMeshPlacement) -> Result<Shape, Failure> {
        if self.path.contains(&index) {
            return Err(invalid_file(&format!(
                "node {index} is below itself through {:?}; expected a tree of nodes",
                self.path
            )));
        }
        self.path.push(index);
        let shape = self.content(index, placement);
        self.path.pop();
        let node = &self.model.nodes[index];
        let shape = shape?;
        if !shape.is_null() && !node.children.is_empty() {
            self.name(&shape, &node.name, index);
        }
        Ok(shape)
    }
    fn content(&mut self, index: usize, placement: &RwMeshPlacement) -> Result<Shape, Failure> {
        let node = &self.model.nodes[index];
        let mut shapes = Vec::new();
        if let Some(mesh) = node.mesh {
            let shape = self.mesh_shape(mesh, placement)?;
            shapes.extend((!shape.is_null()).then_some(shape));
        }
        for child in &node.children {
            self.push_placed(&mut shapes, *child, placement)?;
        }
        match node.children.is_empty() {
            true => rw_mesh_joined(shapes),
            false => rw_mesh_compound_of(&shapes),
        }
    }
    /// The shape of a mesh, made once for the nodes that place it rigidly.
    fn mesh_shape(&mut self, index: usize, placement: &RwMeshPlacement) -> Result<Shape, Failure> {
        let is_shared = *placement == RwMeshPlacement::IDENTITY;
        if let Some(known) = self.meshes.get(&index).filter(|_| is_shared) {
            return Ok(known.clone());
        }
        let mesh = &self.model.meshes[index];
        let mut faces = Vec::new();
        for primitive in &mesh.primitives {
            faces.push(self.primitive_face(primitive, placement)?);
        }
        let shape = rw_mesh_joined(faces)?;
        if !shape.is_null() {
            let mut attributes = self.attributes.seek(&shape).cloned().unwrap_or_default();
            attributes.name = name_of(&mesh.name, "Mesh", index);
            self.attributes.bind(shape.clone(), attributes);
        }
        if is_shared {
            self.meshes.insert(index, shape.clone());
        }
        Ok(shape)
    }
    fn primitive_face(
        &mut self,
        primitive: &ParsedPrimitive,
        placement: &RwMeshPlacement,
    ) -> Result<Shape, Failure> {
        // A mirror turns the triangles inside out; the file keeps the sign of the volume.
        let is_mirrored = placement.determinant() < 0.0;
        let nodes: Vec<Point3> = primitive
            .vertices
            .iter()
            .map(|v| self.position(placement, *v))
            .collect();
        let triangles: Vec<Triangle> = primitive
            .triangles
            .iter()
            .map(|[a, b, c]| {
                let [a, b, c] = [a, b, c].map(|vertex| *vertex as i32 + 1);
                if is_mirrored {
                    Triangle::new(a, c, b)
                } else {
                    Triangle::new(a, b, c)
                }
            })
            .collect();
        let face = rw_mesh_triangulated_face(&nodes, &triangles)?;
        if let Some(material) = primitive.material {
            let mut attributes = RwMeshNodeAttributes::default();
            attributes.style.set_material(&self.material(material)?);
            self.attributes.bind(face.clone(), attributes);
        }
        Ok(face)
    }
    /// A vertex of the file, placed, in the target system.
    fn position(&self, placement: &RwMeshPlacement, vertex: [f64; 3]) -> Point3 {
        let [x, y, z] = placement.apply(vertex);
        let mut position = Xyz::new(x, y, z);
        self.converter.transform_position(&mut position);
        Point3::from(position)
    }
    /// The document material of a material of the file, made once.
    fn material(&mut self, index: usize) -> Result<Handle<XCAFDocVisMaterial>, Failure> {
        if let Some(known) = self.materials.get(&index) {
            return Ok(known.clone());
        }
        let parsed = &self.model.materials[index];
        let material = XCAFDocVisMaterial::new();
        material.set_pbr_material(&XCAFDocVisMaterialPbr {
            base_color: color_of(parsed.base_color)?,
            metallic: parsed.metallic as f32,
            roughness: parsed.roughness as f32,
            ..XCAFDocVisMaterialPbr::default()
        })?;
        // Viewers of the common model see the same color.
        material.set_common_material(&material.convert_to_common_material()?)?;
        let name = AsciiString::new(&parsed.name);
        material.set_raw_name(&Handle::new(HAsciiString::from(name)));
        let handle = Handle::new(material);
        self.materials.insert(index, handle.clone());
        Ok(handle)
    }
}

#[cfg(test)]
mod tests {
    use super::{color_of, name_of};

    #[test]
    fn nodes_without_names_get_their_index() {
        assert_eq!(name_of("", "Node", 3).as_bytes(), b"Node 3");
        assert_eq!(name_of("arm", "Node", 3).as_bytes(), b"arm");
    }

    #[test]
    fn factors_outside_the_unit_range_are_refused() {
        assert!(color_of([0.5, 0.5, 0.5, 1.0]).is_ok());
        assert!(color_of([2.0, 0.5, 0.5, 1.0]).is_err());
    }
}
