//! Native spatial uniqueness tool using the NCollection cell filter.
use super::{BRepMeshVertex, DegreeOfFreedom};
use crate::brep_mesh_data::MeshAllocator;
use martensite_tkernel::{
    impl_transient,
    ncollection::{BaseAllocator, CellFilter, DynamicArray, Shared},
    standard::{Failure, Handle, SharedState, StandardTransient},
};
use martensite_tkmath::gp::Xy;
pub(crate) mod inspector;
mod operations;
mod slot_reference;
pub use inspector::{
    BRepMeshVertexInspector, DeletedVertexIndices, MeshVertexCollection, MeshVertexCollectionSlot,
    VertexInspectorPoint, VertexInspectorTarget,
};
pub use slot_reference::{VertexSlotRead, VertexSlotWrite};
struct VertexToolState {
    filter: CellFilter<BRepMeshVertexInspector>,
    selector: BRepMeshVertexInspector,
    tolerance: [f64; 2],
}
/// Native indexed UV uniqueness tool; `BRepMeshVertexTool::new(&allocator)`.
pub struct BRepMeshVertexTool {
    allocator: MeshAllocator,
    vertices: MeshVertexCollectionSlot,
    state: SharedState<VertexToolState>,
}
impl_transient!(BRepMeshVertexTool, "BRepMesh_VertexTool", StandardTransient);
impl BRepMeshVertexTool {
    /// Initialize native confusion-sized cells and two-axis tolerance; `BRepMeshVertexTool::new(&allocator)`.
    pub fn new(allocator: &MeshAllocator) -> Self {
        Self::from_selector(allocator, BRepMeshVertexInspector::new(allocator))
    }
    pub(crate) fn with_reserved(allocator: &MeshAllocator, reserved_nodes: i32) -> Self {
        let selector = BRepMeshVertexInspector::with_reserved(allocator, reserved_nodes);
        Self::from_selector(allocator, selector)
    }
    fn from_selector(allocator: &MeshAllocator, mut selector: BRepMeshVertexInspector) -> Self {
        let tolerance = martensite_tkernel::precision::confusion();
        selector.set_tolerances(tolerance, tolerance);
        let vertices = selector.shared_vertices_slot();
        let filter = CellFilter::with_allocator(tolerance + 0.05 * tolerance, arena_opt(allocator));
        Self {
            allocator: allocator.clone(),
            vertices,
            state: SharedState::new(VertexToolState {
                filter,
                selector,
                tolerance: [tolerance; 2],
            }),
        }
    }
    #[inline]
    pub(crate) fn with_vertices_read<R>(
        &self,
        f: impl FnOnce(&DynamicArray<BRepMeshVertex>) -> R,
    ) -> R {
        let collection = self.vertices.read();
        f(&collection.read())
    }
    /// Reset uniform cells before clearing vertices; `tool.set_cell_size(0.1)?`.
    pub fn set_cell_size(&self, size: f64) -> Result<(), Failure> {
        let mut state = self.state.write();
        state.filter.reset(size, arena_opt(&self.allocator))?;
        state.selector.clear();
        Ok(())
    }
    /// Retain native one-based size-array bounds when resetting cells; `tool.set_cell_sizes(0.1,0.2)?`.
    pub fn set_cell_sizes(&self, first: f64, second: f64) -> Result<(), Failure> {
        let mut sizes = martensite_tkernel::ncollection::Array1::with_bounds(1, 2)
            .map_err(|e| e.into_failure("BRepMesh_VertexTool"))?;
        sizes.as_mut_slice().copy_from_slice(&[first, second]);
        let mut state = self.state.write();
        state.filter.reset_sizes(&sizes, arena_opt(&self.allocator));
        state.selector.clear();
        Ok(())
    }
    /// Set radial coincidence tolerance and symmetric insertion bounds; `tool.set_tolerance(1e-7)`.
    pub fn set_tolerance(&self, tolerance: f64) {
        let mut state = self.state.write();
        state.selector.set_tolerance(tolerance);
        state.tolerance = [tolerance; 2];
    }
    /// Set independent coincidence thresholds and insertion bounds; `tool.set_tolerances(0.1,0.2)`.
    pub fn set_tolerances(&self, first: f64, second: f64) {
        let mut state = self.state.write();
        state.selector.set_tolerances(first, second);
        state.tolerance = [first, second];
    }
    /// Read insertion tolerances without squaring; `tool.get_tolerance()`.
    pub fn get_tolerance(&self) -> (f64, f64) {
        let tolerance = self.state.read().tolerance;
        (tolerance[0], tolerance[1])
    }
    /// Retain the current vector handle; `tool.vertices()`.
    pub fn vertices(&self) -> Handle<MeshVertexCollection> {
        self.vertices.read().clone()
    }
    /// Access the native mutable handle through shared ownership; `*tool.change_vertices().write() = replacement`.
    pub fn change_vertices(&self) -> MeshVertexCollectionSlot {
        self.vertices.clone()
    }
    /// Read a one-based stored vertex; `tool.find_key(1)?`.
    #[inline]
    pub fn find_key(&self, index: i32) -> Result<BRepMeshVertex, Failure> {
        self.with_vertices_read(|arr| inspector::read_vertex_from_array(arr, index))
    }
    /// Read three one-based stored vertices under a single lock acquisition.
    #[inline]
    pub(crate) fn find_keys_3(&self, indices: [i32; 3]) -> Result<[BRepMeshVertex; 3], Failure> {
        self.with_vertices_read(|arr| {
            Ok([
                inspector::read_vertex_from_array(arr, indices[0])?,
                inspector::read_vertex_from_array(arr, indices[1])?,
                inspector::read_vertex_from_array(arr, indices[2])?,
            ])
        })
    }
    /// Retain a const reference to the current collection slot; `tool.find_key_reference(1)?`.
    pub fn find_key_reference(&self, index: i32) -> Result<VertexSlotRead, Failure> {
        VertexSlotRead::new(&self.vertices(), index)
    }
    /// Return allocated slots, including deleted vertices; `tool.extent()`.
    pub fn extent(&self) -> i32 {
        self.with_vertices_read(DynamicArray::length)
    }
    /// Test the native storage extent; `tool.is_empty()`.
    pub fn is_empty(&self) -> bool {
        self.extent() == 0
    }
    /// Delete the final allocated index without shrinking storage; `tool.remove_last()?`.
    pub fn remove_last(&self) -> Result<(), Failure> {
        self.delete_vertex(self.extent())
    }
    /// Retain a live deletion queue; `tool.get_list_of_del_nodes()`.
    pub fn get_list_of_del_nodes(&self) -> Handle<DeletedVertexIndices> {
        self.state.read().selector.get_list_of_del_points()
    }
    pub(crate) fn reset_for_reuse(&self) {
        let tolerance = martensite_tkernel::precision::confusion();
        let arena = arena_opt(&self.allocator);
        let cell = tolerance + 0.05 * tolerance;
        let mut state = self.state.write();
        reset_filter_cell(&mut state.filter, cell, arena);
        state.selector.reset_for_reuse();
        state.selector.set_tolerances(tolerance, tolerance);
        state.tolerance = [tolerance; 2];
    }
}
fn reset_filter_cell(
    filter: &mut CellFilter<BRepMeshVertexInspector>,
    cell: f64,
    arena: Option<BaseAllocator>,
) {
    if filter.reset(cell, arena.clone()).is_err()
        && let Ok(mut sizes) = martensite_tkernel::ncollection::Array1::with_bounds(0, 1)
    {
        sizes.as_mut_slice().fill(cell);
        filter.reset_sizes(&sizes, arena);
    }
}
fn arena_opt(allocator: &MeshAllocator) -> Option<BaseAllocator> {
    allocator
        .get()
        .map(|_| BaseAllocator::from_handle(allocator))
}
fn allocator_resource(allocator: &MeshAllocator) -> BaseAllocator {
    arena_opt(allocator).unwrap_or_else(BaseAllocator::common)
}
