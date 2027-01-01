//! Insert ordered vertices by replacing their connected circumcircle cavity.
use super::BRepMeshDelaun;
use crate::brep_mesh::vertex_tool::inspector::read_vertex_from_array;
use martensite_tkernel::message::{ProgressRange, ProgressScope};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::{bnd::BoundingBox2, gp::Point2};

impl BRepMeshDelaun {
    /// `AddVertices(theVerticesIndices, theRange)`: sorts the indices in place by the
    /// native `x + y` heap order, inserts each into its circumcircle cavity, then
    /// processes the constraints; `delaun.add_vertices(&mut indices, &range)?`.
    pub fn add_vertices(
        &mut self,
        indices: &mut [i32],
        range: &ProgressRange<'_>,
    ) -> Result<(), Failure> {
        self.ensure_circle_grid_for_insertion(indices)?;
        self.sort_vertex_indices(indices)?;
        self.create_triangles_on_new_vertices(indices, range)
    }

    /// `perform(theVertexIndices, theCellsCountU, theCellsCountV)`: nothing for two
    /// indices or fewer; else the circle grid over the indexed vertices, the super
    /// triangle, the sorted insertion and the removal of the auxiliary elements.
    pub(super) fn perform(
        &mut self,
        indices: &mut [i32],
        cells: (i32, i32),
    ) -> Result<(), Failure> {
        if indices.len() <= 2 {
            return Ok(());
        }
        let bounds = self.insertion_bounds(indices)?;
        self.initialize_circle_bounds(&bounds, cells.0, cells.1)?;
        let (_, super_edges) = self.build_super_mesh(bounds.get()?)?;
        self.sort_vertex_indices(indices)?;
        self.compute(indices, super_edges)
    }

    /// `compute`: the fan of the first vertex over the super triangle, every vertex
    /// (the first one again included, as natively), then RemoveAuxElements.
    fn compute(&mut self, indices: &[i32], super_edges: [i32; 3]) -> Result<(), Failure> {
        let mut boundary = self.take_scratch_loop();
        for edge in super_edges {
            boundary.bind(edge.abs(), true);
        }
        if let Some(first) = indices.first() {
            let outcome = self.create_triangles(*first, &mut boundary);
            self.recycle_scratch_loop(boundary);
            outcome?;
            self.create_triangles_on_new_vertices(indices, &ProgressRange::default())?;
        } else {
            self.recycle_scratch_loop(boundary);
        }
        self.remove_aux_elements()
    }

    /// `createTrianglesOnNewVertices`: the progress scope counts `Upper` (length less
    /// one) steps, as natively; a user break stops before ProcessConstraints.
    fn create_triangles_on_new_vertices(
        &mut self,
        indices: &[i32],
        range: &ProgressRange<'_>,
    ) -> Result<(), Failure> {
        let (tolerance_u, tolerance_v) = self.mesh_ref()?.vertex_tool().get_tolerance();
        let squared_tolerance = tolerance_u * tolerance_u + tolerance_v * tolerance_v;
        let upper = indices.len() as f64 - 1.0;
        let scope =
            ProgressScope::with_literal(range, "Create triangles on new vertices", upper, false);
        for &index in indices {
            if !scope.more() {
                return Ok(());
            }
            let vertex = self.get_vertex(index)?;
            self.insert_vertex_in_circle_cavity(index, &vertex, squared_tolerance)?;
            drop(scope.next(1.0));
        }
        self.process_constraints()
    }

    fn insert_vertex_in_circle_cavity(
        &mut self,
        vertex_id: i32,
        vertex: &super::BRepMeshVertex,
        squared_tolerance: f64,
    ) -> Result<(), Failure> {
        let mut candidates = std::mem::take(&mut self.scratch_candidates);
        let outcome =
            self.insert_with_candidates(vertex_id, vertex, squared_tolerance, &mut candidates);
        candidates.clear();
        self.scratch_candidates = candidates;
        outcome
    }

    fn insert_with_candidates(
        &mut self,
        vertex_id: i32,
        vertex: &super::BRepMeshVertex,
        squared_tolerance: f64,
        candidates: &mut Vec<i32>,
    ) -> Result<(), Failure> {
        candidates.clear();
        self.circles.select_into(*vertex.coord(), candidates)?;
        let Some(idx) =
            self.mesh_ref()?
                .find_containing_candidate(candidates, vertex, squared_tolerance)?
        else {
            return Ok(());
        };
        self.replace_circle_cavity(vertex_id, idx, candidates)
    }

    fn replace_circle_cavity(
        &mut self,
        vertex_id: i32,
        insert_idx: usize,
        candidates: &mut Vec<i32>,
    ) -> Result<(), Failure> {
        let mut boundary = self.take_scratch_loop();
        let outcome = (|| -> Result<(), Failure> {
            self.expand_cavity_from(insert_idx, candidates, &mut boundary)?;
            self.create_triangles(vertex_id, &mut boundary)
        })();
        self.recycle_scratch_loop(boundary);
        outcome
    }

    pub(super) fn insertion_bounds(&self, indices: &[i32]) -> Result<BoundingBox2, Failure> {
        let mesh = self.mesh_ref()?;
        let mut bounds = BoundingBox2::default();
        mesh.with_nodes_read(|vertices| -> Result<(), Failure> {
            for &index in indices {
                let coord = *read_vertex_from_array(vertices, index)?.coord();
                bounds.add_point(Point2::from(coord));
            }
            Ok(())
        })?;
        bounds.enlarge(martensite_tkernel::precision::p_confusion());
        Ok(bounds)
    }
}
