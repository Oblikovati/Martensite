//! The content of a glTF scene to write, collected from all nodes of a document.
use super::material_table::{ExportMaterial, MaterialTable};
use super::{send_warning, write_error};
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;
use martensite_tklcaf::tdf::TdfTool;
use martensite_tkmath::toploc::Location;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshBodyFace, RwMeshCoordinateSystemConverter, RwMeshWeld, RwMeshWeldedMesh,
    rw_mesh_bodies_of,
};
use martensite_tkxcaf::xcaf_prs::{XCAFPrsDocumentNode, XCAFPrsStyle};
use std::collections::HashMap;

/// The matrix of the format that moves nothing, by columns.
const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// The triangles of one material in a body, as vertex ranks of the body.
#[derive(Debug, PartialEq)]
pub(super) struct ExportPrimitive {
    pub(super) indices: Vec<u32>,
    pub(super) material: Option<u32>,
}

/// One body: its shared vertices, in meters and Y up, and a primitive for each material.
pub(super) struct ExportBody {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) primitives: Vec<ExportPrimitive>,
}

/// The mesh of a product: one body for each solid, each other shell, and the remaining faces.
pub(super) struct ExportMesh {
    pub(super) name: String,
    pub(super) bodies: Vec<ExportBody>,
}

/// A node: an assembly, or an instance of a product with its mesh.
pub(super) struct ExportNode {
    pub(super) name: String,
    /// The local placement by columns, none for the identity.
    pub(super) matrix: Option<[f64; 16]>,
    pub(super) mesh: Option<usize>,
    pub(super) children: Vec<usize>,
}

/// A scene to write.
pub(super) struct ExportScene {
    pub(super) materials: Vec<ExportMaterial>,
    pub(super) meshes: Vec<ExportMesh>,
    pub(super) nodes: Vec<ExportNode>,
    pub(super) roots: Vec<usize>,
}

/// The mesh made for a product with one style, none for a product without triangles.
struct StyledMesh {
    style: XCAFPrsStyle,
    mesh: Option<usize>,
}

/// Makes each product once and a node for each node of the document.
pub(super) struct SceneCollector {
    converter: RwMeshCoordinateSystemConverter,
    table: MaterialTable,
    products: HashMap<Vec<u8>, Vec<StyledMesh>>,
    meshes: Vec<ExportMesh>,
    nodes: Vec<ExportNode>,
    roots: Vec<usize>,
    /// The node at each depth of the path to the current node.
    path: Vec<usize>,
}

/// The local placement of a node in the system of the file, by columns as the format wants.
fn node_matrix(
    location: &Location,
    converter: &RwMeshCoordinateSystemConverter,
) -> Result<Option<[f64; 16]>, Failure> {
    if location.is_identity() {
        return Ok(None);
    }
    let mut trsf = location.transformation();
    converter.transform_transformation(&mut trsf);
    let mut matrix = IDENTITY;
    for column in 0..4 {
        for row in 0..3 {
            matrix[column * 4 + row] = trsf.value(row as i32 + 1, column as i32 + 1)?;
        }
    }
    Ok(Some(matrix).filter(|matrix| *matrix != IDENTITY))
}

/// The triangles by material, in the order in which the materials first appear.
fn primitives_of(mesh: &RwMeshWeldedMesh) -> Vec<ExportPrimitive> {
    let mut primitives: Vec<ExportPrimitive> = Vec::new();
    for (triangle, material) in mesh.triangles.iter().zip(&mesh.materials) {
        let known = primitives
            .iter()
            .position(|primitive| primitive.material == *material);
        let at = known.unwrap_or_else(|| {
            let indices = Vec::new();
            primitives.push(ExportPrimitive {
                indices,
                material: *material,
            });
            primitives.len() - 1
        });
        primitives[at].indices.extend_from_slice(triangle);
    }
    primitives
}

/// The format stores positions as single floats.
fn body_of(mesh: &RwMeshWeldedMesh) -> ExportBody {
    ExportBody {
        positions: mesh
            .vertices
            .iter()
            .map(|vertex| vertex.map(|value| value as f32))
            .collect(),
        primitives: primitives_of(mesh),
    }
}

impl SceneCollector {
    /// An empty scene in the system of the converter; `SceneCollector::new(converter)`.
    pub(super) fn new(converter: RwMeshCoordinateSystemConverter) -> Self {
        Self {
            converter,
            table: MaterialTable::default(),
            products: HashMap::new(),
            meshes: Vec::new(),
            nodes: Vec::new(),
            roots: Vec::new(),
            path: Vec::new(),
        }
    }
    /// Adds a node of the document at its depth, after its parent;
    /// `collector.add_node(&node, depth, "name", "product")?`.
    pub(super) fn add_node(
        &mut self,
        node: &XCAFPrsDocumentNode,
        depth: usize,
        name: &str,
        product: &str,
    ) -> Result<(), Failure> {
        let matrix = node_matrix(&node.local_trsf, &self.converter)?;
        let mesh = if node.is_assembly {
            None
        } else {
            self.mesh_of(node, product)?
        };
        let index = self.nodes.len();
        self.path.truncate(depth);
        match self.path.last() {
            Some(parent) => self.nodes[*parent].children.push(index),
            None => self.roots.push(index),
        }
        self.path.push(index);
        let (name, children) = (name.to_string(), Vec::new());
        self.nodes.push(ExportNode {
            name,
            matrix,
            mesh,
            children,
        });
        Ok(())
    }
    fn mesh_of(
        &mut self,
        node: &XCAFPrsDocumentNode,
        product: &str,
    ) -> Result<Option<usize>, Failure> {
        let mut entry = AsciiString::default();
        TdfTool::entry(&node.ref_label, &mut entry);
        let known = self.products.get(entry.as_bytes());
        let known = known.and_then(|styled| styled.iter().find(|p| p.style.is_equal(&node.style)));
        if let Some(product) = known {
            return Ok(product.mesh);
        }
        let mesh = self.new_mesh(node, product)?;
        let styled = StyledMesh {
            style: node.style.clone(),
            mesh,
        };
        self.products
            .entry(entry.as_bytes().to_vec())
            .or_default()
            .push(styled);
        Ok(mesh)
    }
    fn new_mesh(
        &mut self,
        node: &XCAFPrsDocumentNode,
        name: &str,
    ) -> Result<Option<usize>, Failure> {
        let table = &mut self.table;
        let mut ranker = |material: &str, color| table.add(material, color);
        let faces = rw_mesh_bodies_of(&node.ref_label, &node.style, &mut ranker)?;
        let mut bodies = Vec::new();
        for body in &faces {
            let mesh = self.welded(body, name)?;
            if !mesh.triangles.is_empty() {
                bodies.push(body_of(&mesh));
            }
        }
        if bodies.is_empty() {
            return Ok(None);
        }
        self.meshes.push(ExportMesh {
            name: name.to_string(),
            bodies,
        });
        Ok(Some(self.meshes.len() - 1))
    }
    fn welded(&self, faces: &[RwMeshBodyFace], name: &str) -> Result<RwMeshWeldedMesh, Failure> {
        let mut weld = RwMeshWeld::new(&self.converter, write_error);
        faces.iter().try_for_each(|face| weld.add_face(face))?;
        let unmeshed = weld.unmeshed_faces();
        if unmeshed > 0 {
            send_warning(&format!(
                "product '{name}' has {unmeshed} of {} faces without a triangulation; they are not written",
                faces.len()
            ));
        }
        Ok(weld.finish())
    }
    /// The scene, or none without a mesh; `collector.finish()`.
    pub(super) fn finish(self) -> Option<ExportScene> {
        (!self.meshes.is_empty()).then(|| ExportScene {
            materials: self.table.into_materials(),
            meshes: self.meshes,
            nodes: self.nodes,
            roots: self.roots,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ExportPrimitive, node_matrix, primitives_of};
    use martensite_tkmath::gp::{self, Transform3, Vector3};
    use martensite_tkmath::toploc::Location;
    use martensite_tkrwmesh::rw_mesh::{RwMeshCoordinateSystemConverter, RwMeshWeldedMesh};

    /// A quarter turn about Z takes X to Y, so the first column of the file is the image of X.
    #[test]
    fn columns_of_the_file_are_the_images_of_the_axes() {
        let mut trsf = Transform3::rotation(gp::oz(), std::f64::consts::FRAC_PI_2).unwrap();
        trsf.set_translation_part(Vector3::new(1.0, 2.0, 3.0));
        let mut converter = RwMeshCoordinateSystemConverter::new();
        converter.set_input_length_unit(0.001);
        converter.set_output_length_unit(1.0);
        let matrix = node_matrix(&Location::new(trsf), &converter)
            .unwrap()
            .unwrap();
        let expected = [
            0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.001, 0.002, 0.003, 1.0,
        ];
        for (value, wanted) in matrix.iter().zip(expected) {
            assert!((value - wanted).abs() < 1e-15, "{matrix:?}");
        }
        let still = Location::new(Transform3::default());
        assert_eq!(node_matrix(&still, &converter).unwrap(), None);
    }

    #[test]
    fn triangles_are_grouped_by_material_in_order_of_use() {
        let mesh = RwMeshWeldedMesh {
            vertices: vec![[0.0; 3]; 4],
            triangles: vec![[0, 1, 2], [1, 3, 2], [0, 3, 1]],
            materials: vec![Some(4), None, Some(4)],
        };
        let wanted = [
            ExportPrimitive {
                indices: vec![0, 1, 2, 0, 3, 1],
                material: Some(4),
            },
            ExportPrimitive {
                indices: vec![1, 3, 2],
                material: None,
            },
        ];
        assert_eq!(primitives_of(&mesh), wanted);
    }
}
