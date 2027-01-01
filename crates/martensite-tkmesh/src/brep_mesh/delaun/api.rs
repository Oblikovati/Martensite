//! Initialize mesh connectivity and remove vertices without discarding the active allocator.
use super::{BRepMeshCircleTool, BRepMeshDataStructureOfDelaun, BRepMeshDelaun, BRepMeshVertex};
use crate::brep_mesh::BRepMeshSelectorOfDataStructureOfDelaun;
use martensite_tkernel::ncollection::{
    DataMap, DefaultHashPolicy, DynamicArray, INC_DEFAULT_BLOCK_SIZE, IncrementalAllocatorObject,
    Sequence,
};
use martensite_tkernel::standard::{Failure, Handle};

pub(super) fn mesh_or_default_allocator(
    mesh: &Handle<BRepMeshDataStructureOfDelaun>,
) -> Handle<IncrementalAllocatorObject> {
    if let Some(structure) = mesh.get()
        && !structure.allocator().is_null()
    {
        return structure.allocator().clone();
    }
    Handle::new(IncrementalAllocatorObject::new(INC_DEFAULT_BLOCK_SIZE))
}

impl BRepMeshDelaun {
    /// An unfilled triangulator over `mesh` with a circle tool reserved for `reserved`
    /// circles (`myCircles(theVertices.Length(), allocator)`).
    fn reserved(mesh: &Handle<BRepMeshDataStructureOfDelaun>, reserved: i32) -> Self {
        let allocator = mesh_or_default_allocator(mesh);
        Self {
            mesh: mesh.clone(),
            circles: BRepMeshCircleTool::with_reserved(reserved, &allocator),
            auxiliary: DynamicArray::with_increment(3),
            super_edges: [0; 3],
            initialized_circles: false,
            scratch_loop: super::triangle_build::loop_edges(),
            scratch_candidates: Vec::with_capacity(8),
            scratch_cavity: super::cavity::CavityScratch::default(),
        }
    }

    /// Triangulate vertices in a new structure, which is null for two vertices or fewer;
    /// `BRepMeshDelaun::with_vertices(&vertices)?`.
    pub fn with_vertices(vertices: &[BRepMeshVertex]) -> Result<Self, Failure> {
        let count = vertices.len() as i32;
        if vertices.len() <= 2 {
            return Ok(Self::reserved(&Handle::default(), count));
        }
        let allocator = Handle::new(IncrementalAllocatorObject::new(INC_DEFAULT_BLOCK_SIZE));
        let mesh = Handle::new(BRepMeshDataStructureOfDelaun::new(&allocator, count));
        let mut result = Self::reserved(&mesh, count);
        result.init(vertices)?;
        Ok(result)
    }

    /// Add vertices to an existing structure and triangulate them; `BRepMeshDelaun::with_mesh_vertices(&mesh, &vertices)?`.
    pub fn with_mesh_vertices(
        mesh: &Handle<BRepMeshDataStructureOfDelaun>,
        vertices: &[BRepMeshVertex],
    ) -> Result<Self, Failure> {
        let mut result = Self::reserved(mesh, vertices.len() as i32);
        if vertices.len() > 2 {
            result.init(vertices)?;
        }
        Ok(result)
    }

    /// Triangulate nodes already in the structure; the indices are sorted in
    /// place; `(-1, -1)` cells select the default grid;
    /// `BRepMeshDelaun::with_indices(&mesh, &mut indices, (-1, -1))?`.
    pub fn with_indices(
        mesh: &Handle<BRepMeshDataStructureOfDelaun>,
        indices: &mut [i32],
        cells: (i32, i32),
    ) -> Result<Self, Failure> {
        let mut result = Self::reserved(mesh, indices.len() as i32);
        result.perform(indices, cells)?;
        Ok(result)
    }

    pub(crate) fn reuse_with_indices(
        &mut self,
        mesh: &Handle<BRepMeshDataStructureOfDelaun>,
        indices: &mut [i32],
        cells: (i32, i32),
    ) -> Result<(), Failure> {
        self.mesh = mesh.clone();
        self.auxiliary.clear(false);
        self.super_edges = [0; 3];
        self.initialized_circles = false;
        self.scratch_loop.clear(false);
        self.scratch_candidates.clear();
        self.scratch_cavity.reset_for_reuse();
        self.perform(indices, cells)
    }

    pub(crate) fn reset_for_reuse(&mut self) {
        self.mesh = Handle::default();
        self.circles.reset_for_reuse();
        self.auxiliary.clear(true);
        self.super_edges = [0; 3];
        self.initialized_circles = false;
        self.scratch_loop.clear(false);
        self.scratch_candidates.clear();
        self.scratch_cavity.reset_for_reuse();
    }

    /// `Init(theVertices)`: adds the vertices to the structure, then triangulates them;
    /// `delaun.init(&vertices)?`.
    pub fn init(&mut self, vertices: &[BRepMeshVertex]) -> Result<(), Failure> {
        let mut indices = Vec::with_capacity(vertices.len());
        for vertex in vertices {
            indices.push(self.mesh_ref()?.add_node(vertex, false)?);
        }
        self.perform(&mut indices, (-1, -1))
    }

    /// `RemoveVertex(theVertex)`: deletes the triangles around the node, walks their
    /// boundary into a polygon from the first loop edge, and meshes it again;
    /// `delaun.remove_vertex(&vertex)?`.
    pub fn remove_vertex(&mut self, vertex: &BRepMeshVertex) -> Result<(), Failure> {
        let selector = BRepMeshSelectorOfDataStructureOfDelaun::new(&self.mesh);
        selector.neighbours_of_vertex(vertex)?;
        // A single bucket fixes which boundary edge starts the walk.
        let mut boundary = DataMap::with_hasher(DefaultHashPolicy, 1);
        for triangle in selector.elements().iter() {
            self.delete_triangle(triangle, &mut boundary)?;
        }
        let Some((first_edge, forward)) = boundary.items().next().map(|(e, f)| (*e, *f)) else {
            return Ok(());
        };
        let polygon = self.walk_loop(first_edge, forward, &mut boundary)?;
        let mut polygon = self.boxed_polygon(&polygon)?;
        self.mesh_polygon(&mut polygon, None)
    }

    /// The native boundary walk of RemoveVertex: from the pivot node, the first bound
    /// link of its link list continues the polygon; at most `Extent` steps.
    fn walk_loop(
        &self,
        first_edge: i32,
        forward: bool,
        boundary: &mut super::triangle_build::LoopEdges,
    ) -> Result<Sequence<i32>, Failure> {
        let steps = boundary.extent() as i32;
        let (first, pivot, mut polygon) = self.seed_walk_loop(first_edge, forward, boundary)?;
        self.advance_walk_loop((first, pivot, first_edge), steps, boundary, &mut polygon)?;
        Ok(polygon)
    }

    fn seed_walk_loop(
        &self,
        first_edge: i32,
        forward: bool,
        boundary: &mut super::triangle_build::LoopEdges,
    ) -> Result<(i32, i32, Sequence<i32>), Failure> {
        let edge = self.get_edge(first_edge)?;
        let (mut first, mut pivot) = (edge.first_node(), edge.last_node());
        if !forward {
            std::mem::swap(&mut first, &mut pivot);
        }
        let mut polygon = Sequence::default();
        polygon.append(if forward { first_edge } else { -first_edge });
        boundary.unbind(&first_edge);
        Ok((first, pivot, polygon))
    }

    fn advance_walk_loop(
        &self,
        (first, mut pivot, mut edge_id): (i32, i32, i32),
        mut steps: i32,
        boundary: &mut super::triangle_build::LoopEdges,
        polygon: &mut Sequence<i32>,
    ) -> Result<(), Failure> {
        while pivot != first {
            if let Some((next, link)) = self.next_loop_link(pivot, edge_id, boundary)? {
                polygon.append(link);
                boundary.unbind(&link.abs());
                (pivot, edge_id) = (next, link.abs());
            }
            if steps <= 0 {
                break;
            }
            steps -= 1;
        }
        Ok(())
    }

    /// The first link around `pivot`, other than `edge_id`, still in the boundary, with
    /// the native node choice: its first node (and a negative index) when it does not
    /// end at pivot, else its last node. Both choices are the pivot itself, so the
    /// native walk never advances and stops on its step count (a native quirk kept).
    fn next_loop_link(
        &self,
        pivot: i32,
        edge_id: i32,
        boundary: &super::triangle_build::LoopEdges,
    ) -> Result<Option<(i32, i32)>, Failure> {
        let links = self.mesh_ref()?.links_connected_to_buf(pivot)?;
        for &link in links.as_slice() {
            if link == edge_id || !boundary.is_bound(&link) {
                continue;
            }
            let edge = self.get_edge(link)?;
            if edge.last_node() != pivot {
                return Ok(Some((edge.first_node(), -link)));
            }
            return Ok(Some((edge.last_node(), link)));
        }
        Ok(None)
    }
}
