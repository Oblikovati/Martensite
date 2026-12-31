//! `BRepClass3d_SolidExplorer`: the shells, faces, lazy face intersectors and lazy
//! UB-tree of edges and vertices of a shape, for the solid classifier.
#[path = "solid_explorer_bounds.rs"]
mod bounds;

use super::bnd_box_tree::BRepClass3dBndBoxTreeSelectorPoint;
use crate::int_curves_face::IntCurvesFaceIntersector;
use bounds::{BoundaryTree, ElementaryBound, build_boundary_tree};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape, Shell};
use martensite_tkbrep::toptools::{IndexedMapOfShape, ShapeMapHasher};
use martensite_tkernel::ncollection::{DataMap, UBTree};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::{ShapeEnum, State};
use martensite_tkmath::bnd::BoundingBox3;
use martensite_tkmath::gp::{Line3, Point2, Point3};
use std::sync::OnceLock;

/// `BRepClass3d_MapOfInter` (`NCollection_DataMap<TopoDS_Shape, void*,
/// TopTools_ShapeMapHasher>` natively): the intersector of each face, owned.
pub type BRepClass3dMapOfInter = DataMap<Shape, IntCurvesFaceIntersector, ShapeMapHasher>;

struct FaceIntersectorSlot {
    face: Face,
    restricted: bool,
    bound: ElementaryBound,
    intersector: OnceLock<IntCurvesFaceIntersector>,
}

impl FaceIntersectorSlot {
    fn new(face: Face) -> Self {
        let bound = ElementaryBound::of(&face);
        Self {
            face,
            restricted: true,
            bound,
            intersector: OnceLock::new(),
        }
    }

    fn get_or_build(&self) -> Result<&IntCurvesFaceIntersector, Failure> {
        if let Some(existing) = self.intersector.get() {
            return Ok(existing);
        }
        let built = IntCurvesFaceIntersector::new(
            &self.face,
            precision::confusion(),
            self.restricted,
            false,
        )?;
        Ok(self.intersector.get_or_init(|| built))
    }

    fn get_mut_or_build(&mut self) -> Result<&mut IntCurvesFaceIntersector, Failure> {
        if self.intersector.get().is_none() {
            let built = IntCurvesFaceIntersector::new(
                &self.face,
                precision::confusion(),
                self.restricted,
                false,
            )?;
            let _ = self.intersector.set(built);
        }
        self.intersector.get_mut().ok_or_else(|| {
            Failure::with_message(
                "Standard_NullObject",
                "BRepClass3d_SolidExplorer: face intersector was not initialized",
            )
        })
    }

    fn set_unrestricted(&mut self) -> Result<(), Failure> {
        let built =
            IntCurvesFaceIntersector::new(&self.face, precision::confusion(), false, false)?;
        self.restricted = false;
        self.intersector = OnceLock::from(built);
        Ok(())
    }
}

/// `BRepClass3d_SolidExplorer`: the shape, a lazy `IntCurvesFace_Intersector` per face,
/// the lazy UB-tree of edges and vertices, the shell and face explorers, and the state
/// of the segment search (`myFirstFace`, `myParamOnEdge`).
///
/// ```
/// use martensite_tkbrep::topods::Shape;
/// use martensite_tkmath::gp::Point3;
/// use martensite_tktopalgo::brep_class3d::BRepClass3dSolidExplorer;
/// // A shape without faces is the whole space: every point is rejected.
/// let explorer = BRepClass3dSolidExplorer::with_shape(&Shape::default())?;
/// assert!(explorer.reject(&Point3::new(1.0, 2.0, 3.0)));
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
pub struct BRepClass3dSolidExplorer {
    pub(super) my_shape: Shape,
    pub(super) my_reject: bool,
    pub(super) my_first_face: i32,
    pub(super) my_param_on_edge: f64,
    my_shell_explorer: Explorer,
    my_face_explorer: Explorer,
    my_faces: DataMap<Shape, FaceIntersectorSlot, ShapeMapHasher>,
    my_boundary: OnceLock<BoundaryTree>,
}

impl Default for BRepClass3dSolidExplorer {
    /// `BRepClass3d_SolidExplorer()`: no shape, rejecting, `myParamOnEdge` 0.
    fn default() -> Self {
        Self {
            my_shape: Shape::default(),
            my_reject: true,
            my_first_face: 0,
            my_param_on_edge: 0.0,
            my_shell_explorer: Explorer::default(),
            my_face_explorer: Explorer::default(),
            my_faces: DataMap::with_hasher(ShapeMapHasher, 8),
            my_boundary: OnceLock::new(),
        }
    }
}

impl BRepClass3dSolidExplorer {
    /// `BRepClass3d_SolidExplorer()`; `BRepClass3dSolidExplorer::new()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `BRepClass3d_SolidExplorer(S)`: `InitShape(S)`;
    /// `BRepClass3dSolidExplorer::with_shape(&solid)?`.
    pub fn with_shape(shape: &Shape) -> Result<Self, Failure> {
        let mut explorer = Self::default();
        explorer.init_shape(shape)?;
        Ok(explorer)
    }

    /// `InitShape(S)`: indexes the faces of `shape` for lazy intersector construction
    /// and resets the lazy edge/vertex UB-tree; `explorer.init_shape(&solid)?`.
    pub fn init_shape(&mut self, shape: &Shape) -> Result<(), Failure> {
        self.my_boundary = OnceLock::new();
        self.my_shape = shape.clone();
        self.my_first_face = 0;
        self.my_param_on_edge = 0.512345;
        self.my_faces.clear(true);
        self.my_reject = true;
        for face in Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape)? {
            let face = topods::face(&face)?;
            let key = face.clone().into_shape();
            self.my_faces.bind(key, FaceIntersectorSlot::new(face));
            self.my_reject = false;
        }
        Ok(())
    }

    fn try_boundary(&self) -> Result<&BoundaryTree, Failure> {
        if let Some(built) = self.my_boundary.get() {
            return Ok(built);
        }
        let built = build_boundary_tree(&self.my_shape)?;
        Ok(self.my_boundary.get_or_init(|| built))
    }

    fn boundary_or_empty(&self) -> &BoundaryTree {
        self.my_boundary
            .get_or_init(|| build_boundary_tree(&self.my_shape).unwrap_or_default())
    }

    /// `Destroy()`: deletes the face intersectors; `explorer.destroy()`.
    pub fn destroy(&mut self) {
        self.my_faces.clear(true);
    }

    /// `Reject(P)`: true for a shape without faces (the point is not used);
    /// `explorer.reject(&point)`.
    pub fn reject(&self, _point: &Point3) -> bool {
        self.my_reject
    }

    /// `InitShell()`: starts the exploration of the shells; `explorer.init_shell()?`.
    pub fn init_shell(&mut self) -> Result<(), Failure> {
        self.my_shell_explorer
            .init(&self.my_shape, ShapeEnum::Shell, ShapeEnum::Shape)
    }

    /// `MoreShell()`; `explorer.more_shell()`.
    pub fn more_shell(&self) -> bool {
        self.my_shell_explorer.more()
    }

    /// `NextShell()`; `explorer.next_shell()?`.
    pub fn next_shell(&mut self) -> Result<(), Failure> {
        self.my_shell_explorer.next()
    }

    /// `CurrentShell()`; `explorer.current_shell()?`.
    pub fn current_shell(&self) -> Result<Shell, Failure> {
        topods::shell(self.my_shell_explorer.current())
    }

    /// `RejectShell(L)`: never; `explorer.reject_shell(&line)`.
    pub fn reject_shell(&self, _line: &Line3) -> bool {
        false
    }

    /// `InitFace()`: starts the exploration of the faces of the current shell;
    /// `explorer.init_face()?`.
    pub fn init_face(&mut self) -> Result<(), Failure> {
        let shell = topods::shell(self.my_shell_explorer.current())?;
        self.my_face_explorer
            .init(&shell, ShapeEnum::Face, ShapeEnum::Shape)
    }

    /// `MoreFace()`; `explorer.more_face()`.
    pub fn more_face(&self) -> bool {
        self.my_face_explorer.more()
    }

    /// `NextFace()`; `explorer.next_face()?`.
    pub fn next_face(&mut self) -> Result<(), Failure> {
        self.my_face_explorer.next()
    }

    /// `CurrentFace()`; `explorer.current_face()?`.
    pub fn current_face(&self) -> Result<Face, Failure> {
        topods::face(self.my_face_explorer.current())
    }

    /// `RejectFace(L)`: never; `explorer.reject_face(&line)`.
    pub fn reject_face(&self, _line: &Line3) -> bool {
        false
    }

    /// Certified infinite-surface pre-rejection before building `IntCurvesFaceIntersector`.
    pub(super) fn line_definitely_misses(&self, face: &Face, line: &Line3, max_w: f64) -> bool {
        self.my_faces
            .seek(face)
            .is_some_and(|slot| slot.bound.line_definitely_misses(line, max_w))
    }

    /// `GetFaceSegmentIndex()`: the rank of the face of the last segment;
    /// `explorer.get_face_segment_index()`.
    pub fn get_face_segment_index(&self) -> i32 {
        self.my_first_face
    }

    /// `DumpSegment(P, L, Par, S)`: does nothing; `explorer.dump_segment(&p, &line, 1.0, State::In)`.
    pub fn dump_segment(&self, _point: &Point3, _line: &Line3, _par: f64, _state: State) {}

    /// `GetShape()`; `explorer.get_shape()`.
    pub fn get_shape(&self) -> &Shape {
        &self.my_shape
    }

    /// `Intersector(F)` mutable; `explorer.change_intersector(&face)?`.
    pub fn change_intersector(
        &mut self,
        face: &Face,
    ) -> Result<&mut IntCurvesFaceIntersector, Failure> {
        self.my_faces.change_find(face)?.get_mut_or_build()
    }

    /// `Intersector(F)` read only; `explorer.intersector(&face)?`.
    pub fn intersector(&self, face: &Face) -> Result<&IntCurvesFaceIntersector, Failure> {
        self.my_faces.find(face)?.get_or_build()
    }

    pub(super) fn seek_intersector(
        &self,
        face: &Face,
    ) -> Result<Option<&IntCurvesFaceIntersector>, Failure> {
        match self.my_faces.seek(face) {
            Some(slot) => slot.get_or_build().map(Some),
            None => Ok(None),
        }
    }

    pub(super) fn set_unrestricted_intersector(&mut self, face: &Face) -> Result<(), Failure> {
        if let Some(slot) = self.my_faces.change_seek(face) {
            slot.set_unrestricted()?;
        }
        Ok(())
    }

    /// `GetTree()`: the UB-tree of the edge and vertex boxes; `explorer.get_tree()`.
    pub fn get_tree(&self) -> &UBTree<i32, BoundingBox3> {
        &self.boundary_or_empty().tree
    }

    /// `GetMapEV()`: the edges and vertices indexed by the tree; `explorer.get_map_ev()`.
    pub fn get_map_ev(&self) -> &IndexedMapOfShape {
        &self.boundary_or_empty().map_ev
    }

    /// Protected `ClassifyUVPoint(theIntersector, theSurf, theP2d)`;
    /// `explorer.classify_uv_point(&inter, &surf, p)?`.
    pub fn classify_uv_point(
        &self,
        intersector: &IntCurvesFaceIntersector,
        surface: &BRepAdaptorSurface,
        point: Point2,
    ) -> Result<State, Failure> {
        let p3d = surface.value(point.x(), point.y())?;
        if self.selects_point(p3d)? {
            return Ok(State::On);
        }
        intersector.classify_uv_point(point)
    }

    /// Whether the point lies in the tolerance zone of an edge or vertex of the tree.
    pub(super) fn selects_point(&self, point: Point3) -> Result<bool, Failure> {
        let boundary = self.try_boundary()?;
        let mut selector = BRepClass3dBndBoxTreeSelectorPoint::new(&boundary.map_ev);
        selector.set_current_point(point);
        let selected: i32 = boundary.tree.select(&mut selector);
        if let Some(failure) = selector.take_failure() {
            return Err(failure);
        }
        Ok(selected > 0)
    }

    /// `Segment(P, L, Par)`; `explorer.segment(&p, &mut line, &mut par)?`.
    pub fn segment(
        &mut self,
        point: &Point3,
        line: &mut Line3,
        par: &mut f64,
    ) -> Result<i32, Failure> {
        self.my_first_face = 0;
        self.other_segment(point, line, par)
    }
}
