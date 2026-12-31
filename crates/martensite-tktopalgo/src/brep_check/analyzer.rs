//! `BRepCheck_Analyzer`: the checkers of a shape and of all its sub-shapes, run in
//! their contexts (the functor is in `analyzer_contexts.rs`), and the validity queries.
use super::analyzer_contexts::{check_in_contexts, check_scoped_faces};
use super::cylindrical_curve_bounds::CylindricalCurveBounds;
use super::edge::BRepCheckEdge;
use super::errors::null_object;
use super::face::BRepCheckFace;
use super::result::BRepCheckResult;
use super::shell::BRepCheckShell;
use super::solid::BRepCheckSolid;
use super::status::BRepCheckStatus;
use super::vertex::BRepCheckVertex;
use super::wire::BRepCheckWire;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Shape, ShapeIterator, edge, face, shell, solid, vertex, wire};
use martensite_tkernel::ncollection::IndexedDataMap;
use martensite_tkernel::osd::ThreadPool;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use std::num::NonZeroUsize;

/// `NCollection_IndexedDataMap<TopoDS_Shape, Handle(BRepCheck_Result)>` with the default
/// hasher: a sub-shape met with two orientations has two checkers.
pub(super) type CheckerMap = IndexedDataMap<Shape, Handle<dyn BRepCheckResult>>;

/// `BRepCheck_Analyzer`: checks the validity of a shape and of its sub-shapes; the
/// geometric controls can be switched off, the checks run in parallel and the edge
/// distances computed exactly.
///
/// ```
/// use martensite_tkbrep::brep::BRepBuilder;
/// use martensite_tkbrep::topods::Compound;
/// use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
/// let mut c = Compound::default();
/// BRepBuilder::default().make_compound(&mut c);
/// let analyzer = BRepCheckAnalyzer::new(&c, true, false, false).unwrap();
/// assert!(analyzer.is_valid().unwrap());
/// ```
pub struct BRepCheckAnalyzer {
    shape: Shape,
    map: CheckerMap,
    is_parallel: bool,
    is_exact: bool,
}

impl BRepCheckAnalyzer {
    /// `BRepCheck_Analyzer(S, GeomControls, theIsParallel, theIsExact)`: `Init(S,
    /// GeomControls)`; Standard_NullObject for a null shape;
    /// `BRepCheckAnalyzer::new(&shape, true, false, false)?`.
    pub fn new(
        shape: &Shape,
        geom_controls: bool,
        is_parallel: bool,
        is_exact: bool,
    ) -> Result<Self, Failure> {
        Self::build(shape, geom_controls, is_parallel, is_exact, None)
    }

    /// Run the usual exact edge checks with an optional full-interval distance bound
    /// for a verified cylindrical edge/face use.
    /// Example: `BRepCheckAnalyzer::with_cylindrical_curve_bounds(&shape, &bounds)?`.
    pub fn with_cylindrical_curve_bounds(
        shape: &Shape,
        bounds: &CylindricalCurveBounds,
    ) -> Result<Self, Failure> {
        Self::build(shape, true, false, true, Some(bounds))
    }

    /// Attempt one native checker stage with the same geometry flag as `Self::new`.
    /// Returns a provisional analyzer only for a solid with distinct face and wire contexts.
    /// The caller must inspect all required statuses and use the serial checker for any defect
    /// or incomplete context.
    /// Example: `BRepCheckAnalyzer::try_scoped_cylindrical_checks(&shape, &bounds, true, limit)`.
    pub fn try_scoped_cylindrical_checks(
        shape: &Shape,
        bounds: &CylindricalCurveBounds,
        geom_controls: bool,
        worker_limit: NonZeroUsize,
    ) -> Option<Self> {
        if worker_limit.get() == 1
            || bounds.is_empty()
            || shape.shape_type().ok()? != ShapeEnum::Solid
        {
            return None;
        }
        // The table qualifies this operation for scheduling. Only geometry uses its bounds.
        Self::try_scoped_faces(
            shape,
            geom_controls,
            geom_controls.then_some(bounds),
            worker_limit,
        )
    }

    fn try_scoped_faces(
        shape: &Shape,
        geom_controls: bool,
        bounds: Option<&CylindricalCurveBounds>,
        worker_limit: NonZeroUsize,
    ) -> Option<Self> {
        let mut analyzer = Self {
            shape: shape.clone(),
            map: CheckerMap::default(),
            is_parallel: false,
            is_exact: true,
        };
        analyzer.put(shape, geom_controls).ok()?;
        check_scoped_faces(&analyzer.map, bounds, worker_limit)?;
        Some(analyzer)
    }

    fn build(
        shape: &Shape,
        geom_controls: bool,
        is_parallel: bool,
        is_exact: bool,
        bounds: Option<&CylindricalCurveBounds>,
    ) -> Result<Self, Failure> {
        let mut analyzer = Self {
            shape: Shape::default(),
            map: CheckerMap::default(),
            is_parallel,
            is_exact,
        };
        analyzer.init_with_curve_bounds(shape, geom_controls, bounds)?;
        Ok(analyzer)
    }

    /// `Init(S, GeomControls)`: the checkers of `shape` and its sub-shapes, then their
    /// checks in context; Standard_NullObject for a null shape;
    /// `analyzer.init(&shape, true)?`.
    pub fn init(&mut self, shape: &Shape, geom_controls: bool) -> Result<(), Failure> {
        self.init_with_curve_bounds(shape, geom_controls, None)
    }

    fn init_with_curve_bounds(
        &mut self,
        shape: &Shape,
        geom_controls: bool,
        bounds: Option<&CylindricalCurveBounds>,
    ) -> Result<(), Failure> {
        if shape.is_null() {
            return Err(null_object("BRepCheck_Analyzer::Init() - NULL shape"));
        }
        self.shape = shape.clone();
        self.map.clear(false);
        self.put(shape, geom_controls)?;
        self.perform(bounds)
    }

    /// `SetExactMethod(theIsExact)`; `analyzer.set_exact_method(true)`.
    pub fn set_exact_method(&mut self, is_exact: bool) {
        self.is_exact = is_exact;
    }

    /// `IsExactMethod()`; `analyzer.is_exact_method()`.
    pub fn is_exact_method(&self) -> bool {
        self.is_exact
    }

    /// `SetParallel(theIsParallel)`; `analyzer.set_parallel(true)`.
    pub fn set_parallel(&mut self, is_parallel: bool) {
        self.is_parallel = is_parallel;
    }

    /// `IsParallel()`; `analyzer.is_parallel()`.
    pub fn is_parallel(&self) -> bool {
        self.is_parallel
    }

    /// `Result(theSubS)`: the checker of a sub-shape (null for a compound or a
    /// compsolid); Standard_NoSuchObject for a shape that is not a sub-shape (with its
    /// orientation); `analyzer.result(&sub)?`.
    pub fn result(&self, sub_shape: &Shape) -> Result<Handle<dyn BRepCheckResult>, Failure> {
        self.map.find_from_key(sub_shape).cloned()
    }

    /// `IsValid()`: no defect on the shape or its sub-shapes; `analyzer.is_valid()?`.
    pub fn is_valid(&self) -> Result<bool, Failure> {
        let mut visited = vec![false; self.map.extent() + 1];
        self.is_valid_shape_visited(&self.shape, &mut visited)
    }

    /// `IsValid(S)`: the first status of `shape` is `NoError`, its children are valid,
    /// and the vertices of an edge, the wires, edges and vertices of a face and the
    /// shells of a solid have no defect in its context; `analyzer.is_valid_shape(&sub)?`.
    pub fn is_valid_shape(&self, shape: &Shape) -> Result<bool, Failure> {
        let mut visited = vec![false; self.map.extent() + 1];
        self.is_valid_shape_visited(shape, &mut visited)
    }

    fn is_valid_shape_visited(&self, shape: &Shape, visited: &mut [bool]) -> Result<bool, Failure> {
        let index = self.map.find_index(shape);
        if index == 0 {
            self.map.find_from_key(shape)?;
            return Ok(false);
        }
        if visited[index] {
            return Ok(true);
        }
        if let Some(c) = self.map.find_from_index(index)?.get()
            && c.result_base().own_first_status()? != Some(BRepCheckStatus::NoError)
        {
            return Ok(false);
        }
        if !self.valid_direct_children(shape, visited)? || !self.valid_in_own_context(shape)? {
            return Ok(false);
        }
        visited[index] = true;
        Ok(true)
    }

    fn valid_direct_children(&self, shape: &Shape, visited: &mut [bool]) -> Result<bool, Failure> {
        let mut iterator = ShapeIterator::new(shape, true, true);
        while let Ok(child) = iterator.value() {
            if !self.is_valid_shape_visited(child, visited)? {
                return Ok(false);
            }
            iterator.next();
        }
        Ok(true)
    }

    fn valid_in_own_context(&self, shape: &Shape) -> Result<bool, Failure> {
        Ok(match shape.shape_type()? {
            ShapeEnum::Edge => self.valid_sub(shape, ShapeEnum::Vertex)?,
            ShapeEnum::Face => {
                self.valid_sub(shape, ShapeEnum::Wire)?
                    && self.valid_sub(shape, ShapeEnum::Edge)?
                    && self.valid_sub(shape, ShapeEnum::Vertex)?
            }
            ShapeEnum::Solid => self.valid_sub(shape, ShapeEnum::Shell)?,
            _ => true,
        })
    }

    /// `ValidSub(S, SubType)`: the sub-shapes of `kind` have no defect in the context of
    /// `shape`; the scan stops at the first sub-shape not checked in that context.
    fn valid_sub(&self, shape: &Shape, kind: ShapeEnum) -> Result<bool, Failure> {
        let mut explorer = Explorer::new(shape, kind, ShapeEnum::Shape)?;
        while explorer.more() {
            let rv = self
                .map
                .find_from_key(explorer.current())?
                .get()
                .ok_or_else(|| null_object("BRepCheck_Analyzer::ValidSub: null checker"))?;
            match rv.result_base().context_has_error(shape)? {
                None => break,
                Some(true) => return Ok(false),
                Some(false) => {}
            }
            explorer.next()?;
        }
        Ok(true)
    }

    /// `Put(S, Gctrl)`: the checker of `shape` (none for a compound or a compsolid),
    /// then those of its children, depth first.
    fn put(&mut self, shape: &Shape, geom_controls: bool) -> Result<(), Failure> {
        if self.map.contains(shape) {
            return Ok(());
        }
        let checker = self.make_checker(shape, geom_controls)?;
        if let Some(c) = checker.get() {
            c.set_parallel(self.is_parallel);
        }
        self.map.add(shape.clone(), checker);
        let mut iterator = ShapeIterator::new(shape, true, true);
        while let Ok(child) = iterator.value() {
            let child = child.clone();
            iterator.next();
            self.put(&child, geom_controls)?;
        }
        Ok(())
    }

    /// The checker of one shape by its type, with the analyzer options.
    fn make_checker(
        &self,
        shape: &Shape,
        geom_controls: bool,
    ) -> Result<Handle<dyn BRepCheckResult>, Failure> {
        Ok(match shape.shape_type()? {
            ShapeEnum::Vertex => Handle::new(BRepCheckVertex::new(&vertex(shape)?)?).into_upcast(),
            ShapeEnum::Edge => {
                let checker = BRepCheckEdge::new(&edge(shape)?)?;
                checker.set_geometric_controls(geom_controls);
                checker.set_exact_method(self.is_exact);
                Handle::new(checker).into_upcast()
            }
            ShapeEnum::Wire => {
                let checker = BRepCheckWire::new(&wire(shape)?)?;
                checker.set_geometric_controls(geom_controls);
                Handle::new(checker).into_upcast()
            }
            ShapeEnum::Face => {
                let checker = BRepCheckFace::new(&face(shape)?)?;
                checker.set_geometric_controls(geom_controls);
                Handle::new(checker).into_upcast()
            }
            ShapeEnum::Shell => Handle::new(BRepCheckShell::new(&shell(shape)?)?).into_upcast(),
            ShapeEnum::Solid => Handle::new(BRepCheckSolid::new(&solid(shape)?)?).into_upcast(),
            _ => Handle::default(),
        })
    }

    /// `Perform()`: actionable shapes (`Solid`, `Face`, `Edge`) dealt to tasks, with
    /// heavy multi-wire faces and solids scheduled as dedicated front tasks in parallel
    /// mode so workers do not stall behind one 100-wire face.
    fn perform(&self, bounds: Option<&CylindricalCurveBounds>) -> Result<(), Failure> {
        if !self.is_parallel {
            let mut ordered = Vec::with_capacity(self.map.extent());
            for index in 1..=self.map.extent() {
                let item = self.map.find_key(index)?;
                if is_actionable_shape(item)? {
                    ordered.push(item.clone());
                }
            }
            return check_in_contexts(&[ordered], &self.map, false, bounds);
        }
        let arrays = self.parallel_task_batches()?;
        check_in_contexts(&arrays, &self.map, true, bounds)
    }

    fn parallel_task_batches(&self) -> Result<Vec<Vec<Shape>>, Failure> {
        let mut heavy = Vec::new();
        let mut regular = Vec::new();
        for index in 1..=self.map.extent() {
            let item = self.map.find_key(index)?;
            if !is_actionable_shape(item)? {
                continue;
            }
            if is_heavy_parallel_item(item)? {
                heavy.push(vec![item.clone()]);
            } else {
                regular.push(item.clone());
            }
        }
        let threads = ThreadPool::default_pool(-1).nb_threads().max(1) as usize;
        let bucket_target = (threads * 8).max(1);
        let chunk_len = regular.len().div_ceil(bucket_target).max(8);
        for chunk in regular.chunks(chunk_len) {
            heavy.push(chunk.to_vec());
        }
        Ok(heavy)
    }
}

fn is_actionable_shape(shape: &Shape) -> Result<bool, Failure> {
    Ok(matches!(
        shape.shape_type()?,
        ShapeEnum::Edge | ShapeEnum::Face | ShapeEnum::Solid
    ))
}

fn is_heavy_parallel_item(shape: &Shape) -> Result<bool, Failure> {
    match shape.shape_type()? {
        ShapeEnum::Solid => Ok(true),
        ShapeEnum::Face => Ok(has_multiple_children(shape)),
        _ => Ok(false),
    }
}

fn has_multiple_children(shape: &Shape) -> bool {
    let mut iter = ShapeIterator::new(shape, false, false);
    if !iter.more() {
        return false;
    }
    iter.next();
    iter.more()
}
