//! Borrowed single-pass topology traversal and stack L1 identity-edge cache for
//! `BRepBndLib::add` and `BRepBndLib::add_close` (#738).
use super::add::add_free_edge_shape;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Edge, Face, Shape};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::{self, Orientation, ShapeEnum};
use martensite_tkgeombase::bnd_lib::{Add3dCurve, AddSurface};
use martensite_tkgeombase::geom_bnd_lib::Line;
use martensite_tkmath::bnd::BoundingBox3;
use martensite_tkmath::toploc::Location;

const EDGE_CACHE_LEN: usize = 4096;
const EDGE_CACHE_MASK: usize = EDGE_CACHE_LEN - 1;

/// Action left after inspecting a `BRep_TFace` under its single read lock.
enum FaceStep {
    Done,
    Plane(f64),
    Surface(f64),
}

/// Operation-local traversal state: lazy curve adaptor and stack L1 edge cache.
pub(super) struct AddWalk<'b> {
    pub(super) bounds: &'b mut BoundingBox3,
    adaptor: Option<BRepAdaptorCurve>,
    seen_identity_edges: [usize; EDGE_CACHE_LEN],
    pub(super) use_triangulation: bool,
    pub(super) saw_non_face_branch: bool,
    pub(super) saw_face_free_vertex: bool,
}

impl<'b> AddWalk<'b> {
    pub(super) fn new(bounds: &'b mut BoundingBox3, use_triangulation: bool) -> Self {
        Self {
            bounds,
            adaptor: None,
            seen_identity_edges: [0; EDGE_CACHE_LEN],
            use_triangulation,
            saw_non_face_branch: false,
            saw_face_free_vertex: false,
        }
    }

    /// Pass 1 of `Add`: visits faces without cloning `Shape` or `Location` handles,
    /// recording whether free edges or free vertices exist for Passes 2 and 3.
    pub(super) fn visit_node(
        &mut self,
        node: &Shape,
        loc: &Location,
        ori: Orientation,
    ) -> Result<(), Failure> {
        let Some(kind) = shape_kind(node) else {
            return Ok(());
        };
        if is_face_container(kind) {
            return node.with_children(|c| self.visit_children(c, loc, ori));
        }
        if kind == ShapeEnum::Face {
            return self.visit_face(node, loc, ori);
        }
        self.saw_non_face_branch |= kind != ShapeEnum::Shape;
        Ok(())
    }

    fn visit_children(
        &mut self,
        children: &[Shape],
        parent_loc: &Location,
        parent_ori: Orientation,
    ) -> Result<(), Failure> {
        for child in children {
            let ori = compose_ori(parent_ori, child.orientation());
            with_composed_loc(parent_loc, child.location(), |loc| {
                self.visit_node(child, loc, ori)
            })?;
        }
        Ok(())
    }

    fn visit_face(
        &mut self,
        face: &Shape,
        face_loc: &Location,
        face_ori: Orientation,
    ) -> Result<(), Failure> {
        match self.inspect_face(face, face_loc)? {
            FaceStep::Done => {
                self.record_face_free_vertices(face);
                Ok(())
            }
            FaceStep::Plane(face_tol) => self.add_planar_face(face, face_loc, face_ori, face_tol),
            FaceStep::Surface(face_tol) => {
                self.record_face_free_vertices(face);
                add_adapted_face(face, face_loc, face_ori, face_tol, self.bounds)
            }
        }
    }

    fn record_face_free_vertices(&mut self, face: &Shape) {
        if self.saw_face_free_vertex {
            return;
        }
        self.saw_face_free_vertex =
            face.with_children(|children| children.iter().any(is_non_wire_or_has_non_edge));
    }

    fn inspect_face(&mut self, face: &Shape, face_loc: &Location) -> Result<FaceStep, Failure> {
        let (use_tri, bounds) = (self.use_triangulation, &mut *self.bounds);
        BRepTool::with_face_bounds(face, use_tri, |has_s, is_plane, tol, mesh| {
            if let Some(tri) = mesh
                && tri.min_max(bounds, face_loc.transformation(), false)
            {
                bounds.enlarge(tri.deflection() + tol);
                return FaceStep::Done;
            }
            classify_face_surface(has_s, is_plane, tol)
        })
    }

    fn add_planar_face(
        &mut self,
        face: &Shape,
        face_loc: &Location,
        face_ori: Orientation,
        face_tol: f64,
    ) -> Result<(), Failure> {
        let saw_edge = face.with_children(|c| self.bound_face_edges(c, face_loc, face_ori))?;
        if saw_edge {
            self.bounds.enlarge(face_tol);
            return Ok(());
        }
        add_adapted_face(face, face_loc, face_ori, face_tol, self.bounds)
    }

    fn bound_face_edges(
        &mut self,
        children: &[Shape],
        face_loc: &Location,
        face_ori: Orientation,
    ) -> Result<bool, Failure> {
        let mut saw_edge = false;
        for child in children {
            let ori = compose_ori(face_ori, child.orientation());
            with_composed_loc(face_loc, child.location(), |loc| {
                self.visit_planar_face_child(child, loc, ori, &mut saw_edge)
            })?;
        }
        Ok(saw_edge)
    }

    fn visit_planar_face_child(
        &mut self,
        child: &Shape,
        loc: &Location,
        ori: Orientation,
        saw_edge: &mut bool,
    ) -> Result<(), Failure> {
        let Some(kind) = shape_kind(child) else {
            return Ok(());
        };
        if kind == ShapeEnum::Wire {
            return child.with_children(|c| self.bound_wire_edges(c, loc, ori, saw_edge));
        }
        if kind == ShapeEnum::Edge {
            *saw_edge = true;
            return self.bound_cached_3d_edge(child, loc, ori, true);
        }
        self.saw_face_free_vertex = true;
        Ok(())
    }

    fn bound_wire_edges(
        &mut self,
        children: &[Shape],
        wire_loc: &Location,
        wire_ori: Orientation,
        saw_edge: &mut bool,
    ) -> Result<(), Failure> {
        for child in children {
            if shape_kind(child) != Some(ShapeEnum::Edge) {
                self.saw_face_free_vertex |= shape_kind(child).is_some();
                continue;
            }
            *saw_edge = true;
            let ori = compose_ori(wire_ori, child.orientation());
            with_composed_loc(wire_loc, child.location(), |loc| {
                self.bound_cached_3d_edge(child, loc, ori, true)
            })?;
        }
        Ok(())
    }

    /// Bounds an edge's 3D curve, deduplicating shared identity-located `BRep_TEdge`s
    /// once `bounds` is non-void so void-box gap initialization stays bit-identical.
    pub(super) fn bound_cached_3d_edge(
        &mut self,
        edge: &Shape,
        loc: &Location,
        ori: Orientation,
        use_edge_tol: bool,
    ) -> Result<(), Failure> {
        let is_identity = loc.is_identity();
        let addr = edge.tshape().object_address() as usize;
        let slot = (addr >> 6) & EDGE_CACHE_MASK;
        if is_identity && addr != 0 && self.seen_identity_edges[slot] == addr {
            return Ok(());
        }
        self.try_bound_3d_edge(edge, loc, ori, use_edge_tol)?;
        if is_identity && !self.bounds.is_void() {
            self.seen_identity_edges[slot] = addr;
        }
        Ok(())
    }

    /// Bounds `edge` directly when it is a 3D `GeomLine`, else via the reused adaptor.
    pub(super) fn try_bound_3d_edge(
        &mut self,
        edge: &Shape,
        loc: &Location,
        ori: Orientation,
        use_edge_tol: bool,
    ) -> Result<bool, Failure> {
        let mut direct_line = None;
        let Some(edge_tol) = BRepTool::direct_3d_edge(edge, loc, &mut direct_line)? else {
            return Ok(false);
        };
        let tol = if use_edge_tol { edge_tol } else { 0.0 };
        if let Some((lin, first, last)) = direct_line {
            self.bounds.add_box(&Line::lin_box(&lin, first, last, tol)?);
            return Ok(true);
        }
        self.add_adapted_edge(edge, loc, ori, tol)?;
        Ok(true)
    }

    fn add_adapted_edge(
        &mut self,
        edge: &Shape,
        loc: &Location,
        ori: Orientation,
        tol: f64,
    ) -> Result<(), Failure> {
        let located = Edge::unchecked(Shape::from_parts(edge.tshape().clone(), loc.clone(), ori));
        let adaptor = self.adaptor.get_or_insert_with(BRepAdaptorCurve::default);
        adaptor.initialize(&located)?;
        Add3dCurve::add(adaptor, tol, self.bounds)
    }

    pub(super) fn add_free_edges(&mut self, shape: &Shape) -> Result<(), Failure> {
        let mut edges = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Face)?;
        while edges.more() {
            add_free_edge_shape(self, edges.current())?;
            edges.next()?;
        }
        Ok(())
    }

    /// Single-pass borrowed edge walk for `AddClose(S, B)` (`tol = 0.0`).
    pub(super) fn visit_close_node(
        &mut self,
        node: &Shape,
        loc: &Location,
        ori: Orientation,
    ) -> Result<(), Failure> {
        let Some(kind) = shape_kind(node) else {
            return Ok(());
        };
        if kind == ShapeEnum::Edge {
            return self.bound_cached_3d_edge(node, loc, ori, false);
        }
        if kind == ShapeEnum::Vertex || kind == ShapeEnum::Shape {
            self.saw_face_free_vertex |= kind == ShapeEnum::Vertex;
            return Ok(());
        }
        node.with_children(|c| self.visit_close_children(c, loc, ori))
    }

    fn visit_close_children(
        &mut self,
        children: &[Shape],
        parent_loc: &Location,
        parent_ori: Orientation,
    ) -> Result<(), Failure> {
        for child in children {
            let ori = compose_ori(parent_ori, child.orientation());
            with_composed_loc(parent_loc, child.location(), |loc| {
                self.visit_close_node(child, loc, ori)
            })?;
        }
        Ok(())
    }
}

#[inline]
fn shape_kind(shape: &Shape) -> Option<ShapeEnum> {
    let tshape = shape.tshape().get()?;
    Some(tshape.shape_type())
}

#[inline]
fn is_face_container(kind: ShapeEnum) -> bool {
    matches!(
        kind,
        ShapeEnum::Compound | ShapeEnum::CompSolid | ShapeEnum::Solid | ShapeEnum::Shell
    )
}

#[inline]
fn classify_face_surface(has_surface: bool, is_plane: bool, tol: f64) -> FaceStep {
    if !has_surface {
        return FaceStep::Done;
    }
    if is_plane {
        FaceStep::Plane(tol)
    } else {
        FaceStep::Surface(tol)
    }
}

fn is_non_wire_or_has_non_edge(child: &Shape) -> bool {
    let Some(kind) = shape_kind(child) else {
        return false;
    };
    if kind != ShapeEnum::Wire {
        return true;
    }
    child.with_children(|edges| edges.iter().any(|e| shape_kind(e) != Some(ShapeEnum::Edge)))
}

fn add_adapted_face(
    face: &Shape,
    loc: &Location,
    ori: Orientation,
    face_tol: f64,
    bounds: &mut BoundingBox3,
) -> Result<(), Failure> {
    let located = Face::unchecked(Shape::from_parts(face.tshape().clone(), loc.clone(), ori));
    let surface = BRepAdaptorSurface::with_face(&located, true)?;
    AddSurface::add(&surface, face_tol, bounds)
}

#[inline]
fn compose_ori(parent_ori: Orientation, child_ori: Orientation) -> Orientation {
    if parent_ori == Orientation::Forward {
        return child_ori;
    }
    top_abs::compose(parent_ori, child_ori)
}

#[inline]
fn with_composed_loc<R>(
    parent_loc: &Location,
    child_loc: &Location,
    visit: impl FnOnce(&Location) -> Result<R, Failure>,
) -> Result<R, Failure> {
    if parent_loc.is_identity() {
        return visit(child_loc);
    }
    if child_loc.is_identity() {
        return visit(parent_loc);
    }
    let composed = parent_loc.multiplied(child_loc)?;
    visit(&composed)
}
