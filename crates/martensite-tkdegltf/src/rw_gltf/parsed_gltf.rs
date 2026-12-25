//! The content of a glTF file that was read: the core specification, with its references resolved.
use super::accessor_data::AccessorSource;
use super::gltf_json::JsonValue;
use super::invalid_file;
use super::json_fields::{index_of, indices_of, list_of, number_of, numbers_of, text_of};
use martensite_tkernel::standard::Failure;
use martensite_tkrwmesh::rw_mesh::RwMeshPlacement;

const TRIANGLES: u64 = 4;
const TRIANGLE_STRIP: u64 = 5;
const TRIANGLE_FAN: u64 = 6;

/// The triangles of a primitive, with its own vertices.
#[derive(Debug, Default, PartialEq)]
pub(super) struct ParsedPrimitive {
    pub(super) vertices: Vec<[f64; 3]>,
    pub(super) triangles: Vec<[u32; 3]>,
    pub(super) material: Option<usize>,
}

/// A mesh: its primitives of triangles.
pub(super) struct ParsedMesh {
    pub(super) name: String,
    pub(super) primitives: Vec<ParsedPrimitive>,
}

/// A material: the factors of the metal-roughness model.
pub(super) struct ParsedMaterial {
    pub(super) name: String,
    pub(super) base_color: [f64; 4],
    pub(super) metallic: f64,
    pub(super) roughness: f64,
}

/// A node with its local placement.
pub(super) struct ParsedNode {
    pub(super) name: String,
    pub(super) mesh: Option<usize>,
    pub(super) children: Vec<usize>,
    pub(super) placement: RwMeshPlacement,
}

/// A file.
#[derive(Default)]
pub(super) struct ParsedGltf {
    pub(super) materials: Vec<ParsedMaterial>,
    pub(super) meshes: Vec<ParsedMesh>,
    pub(super) nodes: Vec<ParsedNode>,
    pub(super) roots: Vec<usize>,
    /// Primitives of points or lines, or without positions, which are not read.
    pub(super) skipped_primitives: usize,
}

/// The triangles of the indices of a mode, none for points and lines. Triangles that repeat a
/// vertex, which strips use to join, have no area and are left out.
pub(super) fn triangles_of(mode: u64, indices: &[u32]) -> Option<Vec<[u32; 3]>> {
    let count = indices.len();
    let triangles: Vec<[u32; 3]> = match mode {
        TRIANGLES => indices.as_chunks::<3>().0.to_vec(),
        TRIANGLE_STRIP => (2..count)
            .map(|k| match k % 2 {
                0 => [indices[k - 2], indices[k - 1], indices[k]],
                _ => [indices[k - 1], indices[k - 2], indices[k]],
            })
            .collect(),
        TRIANGLE_FAN => (2..count)
            .map(|k| [indices[0], indices[k - 1], indices[k]])
            .collect(),
        _ => return None,
    };
    Some(
        triangles
            .into_iter()
            .filter(|[a, b, c]| a != b && b != c && c != a)
            .collect(),
    )
}

/// The placement of a node: its matrix by columns, or translation, rotation and scale. The
/// rotation is normalized, because a file stores its unit quaternion with rounded floats.
pub(super) fn node_placement(node: &JsonValue) -> Result<RwMeshPlacement, Failure> {
    if node.get("matrix").is_some() {
        let matrix = numbers_of(node, "matrix", [0.0; 16])?;
        let rows = [0, 1, 2].map(|row| [0, 1, 2, 3].map(|column| matrix[column * 4 + row]));
        return Ok(RwMeshPlacement { rows });
    }
    let [tx, ty, tz] = numbers_of(node, "translation", [0.0; 3])?;
    let [x, y, z, w] = numbers_of(node, "rotation", [0.0, 0.0, 0.0, 1.0])?;
    let scale = numbers_of(node, "scale", [1.0; 3])?;
    let norm = (x * x + y * y + z * z + w * w).sqrt();
    if !(norm > 0.0 && norm.is_finite()) {
        return Err(invalid_file(&format!(
            "rotation is [{x}, {y}, {z}, {w}]; expected a unit quaternion"
        )));
    }
    let [x, y, z, w] = [x, y, z, w].map(|value| value / norm);
    let turn = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let row = |r: usize, t: f64| {
        [
            turn[r][0] * scale[0],
            turn[r][1] * scale[1],
            turn[r][2] * scale[2],
            t,
        ]
    };
    Ok(RwMeshPlacement {
        rows: [row(0, tx), row(1, ty), row(2, tz)],
    })
}

fn parse_material(material: &JsonValue) -> Result<ParsedMaterial, Failure> {
    let pbr = material
        .get("pbrMetallicRoughness")
        .cloned()
        .unwrap_or(JsonValue::Null);
    Ok(ParsedMaterial {
        name: text_of(material, "name"),
        base_color: numbers_of(&pbr, "baseColorFactor", [1.0; 4])?,
        metallic: number_of(&pbr, "metallicFactor", 1.0)?,
        roughness: number_of(&pbr, "roughnessFactor", 1.0)?,
    })
}

/// Reads the parts of a file into a model.
struct GltfParser<'g> {
    root: &'g JsonValue,
    source: AccessorSource<'g>,
    model: ParsedGltf,
}

impl GltfParser<'_> {
    fn parse_primitive(
        &mut self,
        primitive: &JsonValue,
    ) -> Result<Option<ParsedPrimitive>, Failure> {
        let accessors = self.source.count();
        let attributes = primitive
            .get("attributes")
            .cloned()
            .unwrap_or(JsonValue::Null);
        let Some(positions) = index_of(&attributes, "POSITION", accessors)? else {
            return Ok(None);
        };
        let vertices = self.source.positions(positions)?;
        let indices = match index_of(primitive, "indices", accessors)? {
            Some(indices) => self.source.indices(indices)?,
            None => (0..vertices.len() as u32).collect(),
        };
        if let Some(index) = indices
            .iter()
            .find(|index| **index as usize >= vertices.len())
        {
            return Err(invalid_file(&format!(
                "a primitive refers to vertex {index}; expected an index below {}",
                vertices.len()
            )));
        }
        let mode = super::json_fields::whole_of(primitive, "mode")?.unwrap_or(TRIANGLES);
        let Some(triangles) = triangles_of(mode, &indices) else {
            return Ok(None);
        };
        let material = index_of(primitive, "material", self.model.materials.len())?;
        Ok(Some(ParsedPrimitive {
            vertices,
            triangles,
            material,
        }))
    }
    fn parse_mesh(&mut self, mesh: &JsonValue) -> Result<ParsedMesh, Failure> {
        let mut primitives = Vec::new();
        for primitive in list_of(mesh, "primitives")? {
            match self.parse_primitive(primitive)? {
                Some(primitive) => primitives.push(primitive),
                None => self.model.skipped_primitives += 1,
            }
        }
        Ok(ParsedMesh {
            name: text_of(mesh, "name"),
            primitives,
        })
    }
    fn parse_node(&self, node: &JsonValue) -> Result<ParsedNode, Failure> {
        Ok(ParsedNode {
            name: text_of(node, "name"),
            mesh: index_of(node, "mesh", self.model.meshes.len())?,
            children: indices_of(node, "children", list_of(self.root, "nodes")?.len())?,
            placement: node_placement(node)?,
        })
    }
    /// The nodes of the default scene, or without scenes the nodes that no node has as a child.
    fn roots(&self) -> Result<Vec<usize>, Failure> {
        let scenes = list_of(self.root, "scenes")?;
        if scenes.is_empty() {
            let is_child = |index: &usize| {
                self.model
                    .nodes
                    .iter()
                    .any(|node| node.children.contains(index))
            };
            return Ok((0..self.model.nodes.len())
                .filter(|index| !is_child(index))
                .collect());
        }
        let scene = index_of(self.root, "scene", scenes.len())?.unwrap_or(0);
        indices_of(&scenes[scene], "nodes", self.model.nodes.len())
    }
    fn parse(mut self) -> Result<ParsedGltf, Failure> {
        for material in list_of(self.root, "materials")? {
            self.model.materials.push(parse_material(material)?);
        }
        for mesh in list_of(self.root, "meshes")? {
            let mesh = self.parse_mesh(mesh)?;
            self.model.meshes.push(mesh);
        }
        for node in list_of(self.root, "nodes")? {
            let node = self.parse_node(node)?;
            self.model.nodes.push(node);
        }
        self.model.roots = self.roots()?;
        Ok(self.model)
    }
}

/// The model of the JSON of a file and its buffers; `parse_gltf(&root, &buffers)?`.
pub(super) fn parse_gltf(root: &JsonValue, buffers: &[Vec<u8>]) -> Result<ParsedGltf, Failure> {
    let source = AccessorSource::new(root, buffers)?;
    GltfParser {
        root,
        source,
        model: ParsedGltf::default(),
    }
    .parse()
}

#[cfg(test)]
mod tests {
    use super::{node_placement, triangles_of};
    use crate::rw_gltf::gltf_json::parse_json;

    #[test]
    fn strips_and_fans_become_triangles_that_keep_their_turn() {
        assert_eq!(
            triangles_of(4, &[0, 1, 2, 2, 1, 3]).unwrap(),
            [[0, 1, 2], [2, 1, 3]]
        );
        assert_eq!(
            triangles_of(5, &[0, 1, 2, 3]).unwrap(),
            [[0, 1, 2], [2, 1, 3]]
        );
        assert_eq!(
            triangles_of(6, &[0, 1, 2, 3]).unwrap(),
            [[0, 1, 2], [0, 2, 3]]
        );
        assert_eq!(triangles_of(5, &[0, 1, 2, 2, 3]).unwrap(), [[0, 1, 2]]);
        assert_eq!(triangles_of(1, &[0, 1]), None);
    }

    /// A quarter turn about Z, as a quaternion and as a matrix, takes X to Y.
    #[test]
    fn both_forms_of_a_placement_give_the_same_matrix() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let trs =
            format!(r#"{{"rotation":[0,0,{half},{half}],"translation":[1,2,3],"scale":[2,2,2]}}"#);
        let matrix = r#"{"matrix":[0,2,0,0, -2,0,0,0, 0,0,2,0, 1,2,3,1]}"#;
        let from_trs = node_placement(&parse_json(trs.as_bytes()).unwrap()).unwrap();
        let from_matrix = node_placement(&parse_json(matrix.as_bytes()).unwrap()).unwrap();
        for (a, b) in from_trs
            .rows
            .iter()
            .flatten()
            .zip(from_matrix.rows.iter().flatten())
        {
            assert!((a - b).abs() < 1e-15, "{from_trs:?}");
        }
        let still = node_placement(&parse_json(b"{}").unwrap()).unwrap();
        assert_eq!(
            still,
            martensite_tkrwmesh::rw_mesh::RwMeshPlacement::IDENTITY
        );
        assert!(node_placement(&parse_json(br#"{"rotation":[0,0,0,0]}"#).unwrap()).is_err());
    }
}
