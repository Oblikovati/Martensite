//! Native circle bounds, cell registration, and circumcircle arithmetic.
//! Circle bounds limit which registered candidates need geometric inspection.
use crate::brep_mesh_data::MeshAllocator;
use martensite_tkernel::{
    ncollection::{Array1, BaseAllocator, CellFilter, List},
    standard::Failure,
};
use martensite_tkg2d::geom2d::native::{std_max, std_min};
use martensite_tkmath::gp::{Circle2, Xy};
mod circle;
mod construction;
mod grid;
mod inspector;
pub use circle::BRepMeshCircle;
use grid::DenseCircleGrid;
pub use inspector::{BRepMeshCircleInspector, CircleInspectorPoint, CircleInspectorTarget};
/// Spatial circle index used by Delaunay insertion; `BRepMeshCircleTool::new(&allocator)`.
pub struct BRepMeshCircleTool {
    tolerance: f64,
    allocator: MeshAllocator,
    filter: CellFilter<BRepMeshCircleInspector>,
    filter_populated: bool,
    grid: DenseCircleGrid,
    selector: BRepMeshCircleInspector,
    sizes_buf: Array1<'static, f64>,
    cell_sizes: (f64, f64),
    face_max: Xy,
    face_min: Xy,
}
impl BRepMeshCircleTool {
    /// Create native ten-unit cells and 64-slot blocks; `BRepMeshCircleTool::new(&allocator)`.
    pub fn new(allocator: &MeshAllocator) -> Self {
        Self::with_reserved(64, allocator)
    }
    /// Reserve at least 64 circle slots; `BRepMeshCircleTool::with_reserved(100,&allocator)`.
    pub fn with_reserved(reserved: i32, allocator: &MeshAllocator) -> Self {
        let tolerance = martensite_tkernel::precision::p_confusion();
        let sizes_buf = Array1::with_bounds(1, 2).unwrap_or_default();
        let mut grid = DenseCircleGrid::default();
        grid.configure(Xy::default(), Xy::default(), 10., 10.);
        Self {
            tolerance,
            allocator: allocator.clone(),
            filter: CellFilter::with_allocator(10., optional_arena(allocator)),
            filter_populated: false,
            grid,
            selector: BRepMeshCircleInspector::new(tolerance, reserved.max(64), allocator),
            sizes_buf,
            cell_sizes: (10., 10.),
            face_max: Xy::default(),
            face_min: Xy::default(),
        }
    }
    /// Reset the unused native tolerance field without clearing circles; `tool.init(100)`.
    pub fn init(&mut self, _reserved: i32) {
        self.tolerance = martensite_tkernel::precision::p_confusion();
    }
    /// Reset spatial cells while retaining registered circles; `tool.set_cell_size(0.5)?`.
    pub fn set_cell_size(&mut self, size: f64) -> Result<(), Failure> {
        self.filter.reset(size, optional_arena(&self.allocator))?;
        self.filter_populated = false;
        self.cell_sizes = (size, size);
        self.grid
            .configure(self.face_min, self.face_max, size, size);
        Ok(())
    }
    /// Retain native one-based axis-size bounds; `tool.set_cell_sizes(0.5,0.25)?`.
    pub fn set_cell_sizes(&mut self, x: f64, y: f64) -> Result<(), Failure> {
        if self.sizes_buf.len() != 2 {
            self.sizes_buf =
                Array1::with_bounds(1, 2).map_err(|e| e.into_failure("BRepMesh_CircleTool"))?;
        }
        self.sizes_buf.as_mut_slice().copy_from_slice(&[x, y]);
        self.filter
            .reset_sizes(&self.sizes_buf, optional_arena(&self.allocator));
        self.filter_populated = false;
        self.cell_sizes = (x, y);
        self.grid.configure(self.face_min, self.face_max, x, y);
        Ok(())
    }
    pub(crate) fn reset_for_reuse(&mut self) {
        self.tolerance = martensite_tkernel::precision::p_confusion();
        self.grid.clear_active_cells();
        if self.filter_populated {
            self.filter
                .reset_sizes(&self.sizes_buf, optional_arena(&self.allocator));
            self.filter_populated = false;
        }
        self.selector.reset_for_reuse();
        self.face_max = Xy::default();
        self.face_min = Xy::default();
    }
    /// Clip subsequent insertion boxes to these bounds; `tool.set_min_max_size(min,max)`.
    pub fn set_min_max_size(&mut self, min: Xy, max: Xy) {
        self.face_min = min;
        self.face_max = max;
        if !self.grid.is_populated() && !self.filter_populated {
            self.grid
                .configure(min, max, self.cell_sizes.0, self.cell_sizes.1);
            return;
        }
        if self.grid.is_populated() && !self.grid.covers_bounds(min, max) {
            let filter = &mut self.filter;
            self.grid
                .drain_to(|lo, hi, id| filter.add_range(&id, &lo, &hi));
            self.filter_populated = true;
        }
    }
    #[inline]
    pub(crate) fn face_bounds(&self) -> (Xy, Xy) {
        (self.face_min, self.face_max)
    }
    #[inline]
    pub(crate) fn cell_sizes(&self) -> (f64, f64) {
        self.cell_sizes
    }
    pub(crate) fn regrid(
        &mut self,
        min: Xy,
        max: Xy,
        size_x: f64,
        size_y: f64,
    ) -> Result<(), Failure> {
        self.grid.clear_active_cells();
        self.set_min_max_size(min, max);
        self.set_cell_sizes(size_x, size_y)?;
        let len = self.selector.circles().length();
        for index in 1..len {
            if let Some(circle) = self.selector.active_circle(index) {
                self.insert_range(index, *circle.location(), circle.radius());
            }
        }
        Ok(())
    }
    /// Test circle storage rather than populated cells; `tool.is_empty()`.
    pub fn is_empty(&self) -> bool {
        self.selector.circles().is_empty()
    }
    /// Register a gp circle without removing old cell references; `tool.bind(1,&circle)?`.
    pub fn bind(&mut self, index: i32, circle: &Circle2) -> Result<(), Failure> {
        self.bind_parameters(index, circle.location().xy(), circle.radius())
    }
    /// Construct a circle, retaining previous storage if construction fails; `tool.bind_points(1,&points)?`.
    pub fn bind_points(&mut self, index: i32, points: &[Xy; 3]) -> Result<bool, Failure> {
        let mut center = Xy::default();
        let mut radius = 0.;
        if !Self::make_circle(points, &mut center, &mut radius) {
            return Ok(false);
        }
        self.bind_parameters(index, center, radius)?;
        Ok(true)
    }
    /// Register a deleted circle without spatial insertion; `tool.moc_bind(1)?`.
    pub fn moc_bind(&mut self, index: i32) -> Result<(), Failure> {
        self.selector
            .bind(index, BRepMeshCircle::new(Xy::default(), -1.))
    }
    /// Mark strictly positive radii deleted; zero, negative and NaN remain unchanged; `tool.delete(1)?`.
    pub fn delete(&mut self, index: i32) -> Result<(), Failure> {
        let circle = self.selector.circle(index)?;
        if circle.radius() > 0. {
            circle.set_radius(-1.);
        }
        Ok(())
    }
    /// Inspect the point's cell and return the live mutable hit list; `tool.select(&point)?`.
    pub fn select(&mut self, point: &Xy) -> Result<&mut List<i32>, Failure> {
        self.selector.set_point(*point);
        let selector = &mut self.selector;
        if self.grid.is_active() {
            self.grid.inspect_cell(*point, |id, in_cell| {
                if in_cell {
                    return selector.inspect(id);
                }
                Ok(purge_if_deleted(selector.is_deleted(id)))
            })?;
        } else {
            self.filter
                .try_inspect_with(point, |index| selector.inspect(*index))?;
        }
        Ok(self.selector.get_shot_circles())
    }
    /// Inspect the point's cell directly into `out` without touching the arena hit list.
    #[inline]
    pub(crate) fn select_into(&mut self, point: Xy, out: &mut Vec<i32>) -> Result<(), Failure> {
        let selector = &self.selector;
        if self.grid.is_active() {
            return self.grid.inspect_cell(point, |id, in_cell| {
                if in_cell {
                    return selector.inspect_into(point, id, out);
                }
                Ok(purge_if_deleted(selector.is_deleted(id)))
            });
        }
        self.filter
            .try_inspect_with(&point, |index| selector.inspect_into(point, *index, out))
    }
    fn bind_parameters(&mut self, index: i32, location: Xy, radius: f64) -> Result<(), Failure> {
        self.insert_range(index, location, radius);
        self.selector
            .bind(index, BRepMeshCircle::new(location, radius))
    }
    #[inline]
    fn insert_range(&mut self, index: i32, location: Xy, radius: f64) {
        let max = Xy::new(
            std_min(location.x() + radius, self.face_max.x()),
            std_min(location.y() + radius, self.face_max.y()),
        );
        let min = Xy::new(
            std_max(location.x() - radius, self.face_min.x()),
            std_max(location.y() - radius, self.face_min.y()),
        );
        if self.grid.is_active() {
            self.grid.add_range(index, min, max);
            return;
        }
        self.filter_populated = true;
        self.filter.add_range(&index, &min, &max);
    }
}
fn optional_arena(allocator: &MeshAllocator) -> Option<BaseAllocator> {
    allocator
        .get()
        .map(|_| BaseAllocator::from_handle(allocator))
}
fn resource(allocator: &MeshAllocator) -> BaseAllocator {
    optional_arena(allocator).unwrap_or_else(BaseAllocator::common)
}
#[inline]
fn purge_if_deleted(deleted: bool) -> martensite_tkernel::ncollection::CellAction {
    if deleted {
        martensite_tkernel::ncollection::CellAction::Purge
    } else {
        martensite_tkernel::ncollection::CellAction::Keep
    }
}
