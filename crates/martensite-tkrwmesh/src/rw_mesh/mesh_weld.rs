//! One mesh with shared vertices from the triangulations of the faces of a body.
//!
//! Faces keep their own nodes along a common edge. The nodes to share come from the topology: the
//! polygons of an edge on each triangulation, the vertices, and the degenerated edges. Only faces
//! without such polygons (meshes read from a file) are joined by equal coordinates.
//!
//! Moved here from the 3MF writer so that every mesh writer welds bodies the same way (#696).
use super::RwMeshBodyFace;
use super::RwMeshCoordinateSystemConverter;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape};
use martensite_tkbrep::toptools::ShapeMapHasher;
use martensite_tkernel::ncollection::DataMap;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::gp::Xyz;
use martensite_tkmath::poly::{PolygonOnTriangulation, Triangulation, mesh_purpose};
use martensite_tkmath::toploc::Location;
use std::collections::HashMap;

/// The formats count vertices and triangles below this number.
const MAX_INDEX: usize = 1 << 31;

/// A mesh with only the vertices that its triangles use.
#[derive(Default)]
pub struct RwMeshWeldedMesh {
    /// The vertices in the system of the file.
    pub vertices: Vec<[f64; 3]>,
    /// Three vertex ranks for each triangle, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
    /// The material rank of each triangle.
    pub materials: Vec<Option<u32>>,
}

/// Makes the failure of a writer from a reason; `|text| Failure::with_type("X", text, "")`.
pub type RwMeshWriteError = fn(&str) -> Failure;

/// Collects faces into one mesh with shared vertices; `add_face` for each face, then `finish`.
///
/// ```
/// use martensite_tkernel::standard::Failure;
/// use martensite_tkrwmesh::rw_mesh::{RwMeshCoordinateSystemConverter, RwMeshWeld};
/// let converter = RwMeshCoordinateSystemConverter::new();
/// let weld = RwMeshWeld::new(&converter, |text| Failure::with_type("Writer", text, ""));
/// assert!(weld.finish().triangles.is_empty());
/// ```
pub struct RwMeshWeld<'c> {
    converter: &'c RwMeshCoordinateSystemConverter,
    write_error: RwMeshWriteError,
    nodes: Vec<[f64; 3]>,
    /// The parent of each node in its set of joined nodes; a root is the lowest node of its set.
    parents: Vec<u32>,
    triangles: Vec<[u32; 3]>,
    materials: Vec<Option<u32>>,
    edges: DataMap<Shape, Vec<u32>, ShapeMapHasher>,
    vertices: DataMap<Shape, u32, ShapeMapHasher>,
    has_loose_faces: bool,
    unmeshed_faces: usize,
}

impl RwMeshWeldedMesh {
    /// True when each edge joins exactly two triangles, in opposite directions;
    /// `mesh.is_closed()`.
    pub fn is_closed(&self) -> bool {
        let mut edges: Vec<(u32, u32)> = self
            .triangles
            .iter()
            .flat_map(|[a, b, c]| [(*a, *b), (*b, *c), (*c, *a)])
            .collect();
        edges.sort_unstable();
        let is_single = edges.windows(2).all(|pair| pair[0] != pair[1]);
        is_single
            && self.triangles.len() >= 4
            && edges
                .iter()
                .all(|(from, to)| edges.binary_search(&(*to, *from)).is_ok())
    }
    /// The volume inside a closed mesh, negative when it is inside out; `mesh.volume()`.
    pub fn volume(&self) -> f64 {
        let Some(origin) = self.vertices.first() else {
            return 0.0;
        };
        let corner = |index: u32| {
            let point = self.vertices[index as usize];
            Xyz::new(
                point[0] - origin[0],
                point[1] - origin[1],
                point[2] - origin[2],
            )
        };
        let six_fold: f64 = self
            .triangles
            .iter()
            .map(|[a, b, c]| corner(*a).dot(corner(*b).crossed(corner(*c))))
            .sum();
        six_fold / 6.0
    }
}

impl<'c> RwMeshWeld<'c> {
    /// An empty mesh in the system of the file; the writer names its own failures;
    /// `RwMeshWeld::new(&converter, write_error)`.
    pub fn new(
        converter: &'c RwMeshCoordinateSystemConverter,
        write_error: RwMeshWriteError,
    ) -> Self {
        Self {
            converter,
            write_error,
            nodes: Vec::new(),
            parents: Vec::new(),
            triangles: Vec::new(),
            materials: Vec::new(),
            edges: DataMap::default(),
            vertices: DataMap::default(),
            has_loose_faces: false,
            unmeshed_faces: 0,
        }
    }
    /// The faces that had no triangles; `weld.unmeshed_faces()`.
    pub fn unmeshed_faces(&self) -> usize {
        self.unmeshed_faces
    }
    /// Adds the triangulation of a face; `weld.add_face(&body_face)?`.
    pub fn add_face(&mut self, body_face: &RwMeshBodyFace) -> Result<(), Failure> {
        let face = &body_face.face;
        let (handle, location) = BRepTool::triangulation(face, mesh_purpose::NONE)?;
        let Some(mesh) = handle.get().filter(|mesh| mesh.nb_triangles() > 0) else {
            self.unmeshed_faces += 1;
            return Ok(());
        };
        let first = self.nodes.len();
        self.add_nodes(mesh, &location)?;
        self.add_triangles(mesh, first, is_turned(face, &location))?;
        self.materials
            .resize(self.triangles.len(), body_face.material);
        if !self.join_edges(face, &handle, &location, first)? {
            self.has_loose_faces = true;
        }
        Ok(())
    }
    fn add_nodes(&mut self, mesh: &Triangulation, location: &Location) -> Result<(), Failure> {
        let trsf = location.transformation();
        for index in 1..=mesh.nb_nodes() {
            let mut position = Xyz::from(mesh.node(index)?.transformed(trsf));
            self.converter.transform_position(&mut position);
            let node = [position.x(), position.y(), position.z()];
            if !node.iter().all(|value| value.is_finite()) {
                return Err((self.write_error)(&format!(
                    "node {index} of a face is at {node:?}; expected finite coordinates"
                )));
            }
            self.parents.push(self.nodes.len() as u32);
            self.nodes.push(node);
        }
        self.check_count(self.nodes.len(), "nodes")
    }
    fn check_count(&self, count: usize, what: &str) -> Result<(), Failure> {
        if count < MAX_INDEX {
            return Ok(());
        }
        Err((self.write_error)(&format!(
            "a body has {count} {what}; expected less than {MAX_INDEX}"
        )))
    }
    fn add_triangles(
        &mut self,
        mesh: &Triangulation,
        first: usize,
        is_turned: bool,
    ) -> Result<(), Failure> {
        for index in 1..=mesh.nb_triangles() {
            let (a, b, c) = mesh.triangle(index)?.get();
            let (b, c) = if is_turned { (c, b) } else { (b, c) };
            let mut corners = [0; 3];
            for (corner, node) in corners.iter_mut().zip([a, b, c]) {
                *corner = global_node(first, node, mesh.nb_nodes(), self.write_error)?;
            }
            self.triangles.push(corners);
        }
        self.check_count(self.triangles.len(), "triangles")
    }
    /// Joins the nodes along the edges of a face; false when no edge has nodes on its mesh.
    fn join_edges(
        &mut self,
        face: &Face,
        mesh: &Handle<Triangulation>,
        location: &Location,
        first: usize,
    ) -> Result<bool, Failure> {
        let limit = mesh.get().map_or(0, Triangulation::nb_nodes);
        let mut has_polygons = false;
        let mut explorer = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
        while explorer.more() {
            let edge = topods::edge(explorer.current())?;
            let polygon = BRepTool::polygon_on_triangulation(&edge, mesh, location)?;
            if let Some(polygon) = polygon.get() {
                let nodes = edge_nodes(polygon, first, limit, self.write_error)?;
                self.join_edge(&edge, nodes)?;
                has_polygons = true;
            }
            explorer.next()?;
        }
        Ok(has_polygons)
    }
    /// The two sides of a seam come here one after the other, as two faces of an edge do.
    fn join_edge(&mut self, edge: &Edge, nodes: Vec<u32>) -> Result<(), Failure> {
        let (Some(start), Some(end)) = (nodes.first().copied(), nodes.last().copied()) else {
            return Ok(());
        };
        if BRepTool::degenerated(edge)? {
            nodes.iter().for_each(|node| self.join(start, *node));
        }
        let (first, last) = topexp::vertices(edge, false);
        self.join_vertex(first.into_shape(), start);
        self.join_vertex(last.into_shape(), end);
        let Some(known) = self.edges.seek(edge).cloned() else {
            self.edges.bind(edge.to_shape(), nodes);
            return Ok(());
        };
        // Two meshes that disagree on an edge stay apart; the body is then reported as open.
        if known.len() == nodes.len() {
            known
                .iter()
                .zip(&nodes)
                .for_each(|(a, b)| self.join(*a, *b));
        }
        Ok(())
    }
    fn join_vertex(&mut self, vertex: Shape, node: u32) {
        if vertex.is_null() {
            return;
        }
        match self.vertices.seek(&vertex).copied() {
            Some(known) => self.join(known, node),
            None => {
                self.vertices.bind(vertex, node);
            }
        }
    }
    fn root(&mut self, node: u32) -> u32 {
        let mut node = node;
        while self.parents[node as usize] != node {
            let above = self.parents[self.parents[node as usize] as usize];
            self.parents[node as usize] = above;
            node = above;
        }
        node
    }
    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.parents[a.max(b) as usize] = a.min(b);
    }
    fn join_equal_nodes(&mut self) {
        let mut known: HashMap<[u64; 3], u32> = HashMap::with_capacity(self.nodes.len());
        for index in 0..self.nodes.len() {
            // The sum makes the two zeros equal.
            let key = self.nodes[index].map(|value| (value + 0.0).to_bits());
            let first = *known.entry(key).or_insert(index as u32);
            self.join(first, index as u32);
        }
    }
    /// Triangles that the joined nodes reduce to a line have no area and leave no gap.
    fn compact(&mut self) -> RwMeshWeldedMesh {
        let mut mesh = RwMeshWeldedMesh::default();
        let mut ranks = vec![u32::MAX; self.nodes.len()];
        for index in 0..self.triangles.len() {
            let [a, b, c] = self.triangles[index].map(|node| self.root(node));
            if a == b || b == c || c == a {
                continue;
            }
            mesh.triangles.push([a, b, c].map(|root| {
                let rank = &mut ranks[root as usize];
                if *rank == u32::MAX {
                    *rank = mesh.vertices.len() as u32;
                    mesh.vertices.push(self.nodes[root as usize]);
                }
                *rank
            }));
            mesh.materials.push(self.materials[index]);
        }
        mesh
    }
    /// The mesh; coordinates join loose faces only when the mesh is not closed as it stands,
    /// because closed parts that touch must stay apart; `let mesh = weld.finish();`.
    pub fn finish(mut self) -> RwMeshWeldedMesh {
        let mesh = self.compact();
        if !self.has_loose_faces || mesh.is_closed() {
            return mesh;
        }
        self.join_equal_nodes();
        self.compact()
    }
}

/// True when the triangles must turn to look out of the body.
fn is_turned(face: &Face, location: &Location) -> bool {
    let is_mirrored = location.transformation().vectorial_part().determinant() < 0.0;
    (face.orientation() == Orientation::Reversed) != is_mirrored
}

/// The nodes of a polygon in the numbers of the body.
fn edge_nodes(
    polygon: &PolygonOnTriangulation,
    first: usize,
    limit: i32,
    write_error: RwMeshWriteError,
) -> Result<Vec<u32>, Failure> {
    (1..=polygon.nb_nodes())
        .map(|index| global_node(first, polygon.node(index)?, limit, write_error))
        .collect()
}

fn global_node(
    first: usize,
    node: i32,
    limit: i32,
    write_error: RwMeshWriteError,
) -> Result<u32, Failure> {
    if node < 1 || node > limit {
        return Err(write_error(&format!(
            "a triangulation refers to node {node}; expected 1 to {limit}"
        )));
    }
    Ok((first + node as usize - 1) as u32)
}

#[cfg(test)]
mod tests {
    use super::RwMeshWeldedMesh;

    fn tetrahedron() -> RwMeshWeldedMesh {
        RwMeshWeldedMesh {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
            materials: vec![None; 4],
        }
    }

    #[test]
    fn a_closed_mesh_has_each_edge_twice_in_opposite_directions() {
        let closed = tetrahedron();
        assert!(closed.is_closed());
        assert!((closed.volume() - 1.0 / 6.0).abs() < 1e-15);
        let mut open = tetrahedron();
        open.triangles.pop();
        assert!(!open.is_closed());
        let mut turned = tetrahedron();
        turned.triangles[0] = [0, 1, 2];
        assert!(!turned.is_closed());
        let mut doubled = tetrahedron();
        doubled.triangles.extend(tetrahedron().triangles);
        assert!(!doubled.is_closed());
    }

    #[test]
    fn an_empty_mesh_is_not_closed_and_has_no_volume() {
        assert!(!RwMeshWeldedMesh::default().is_closed());
        assert_eq!(RwMeshWeldedMesh::default().volume(), 0.0);
    }
}
