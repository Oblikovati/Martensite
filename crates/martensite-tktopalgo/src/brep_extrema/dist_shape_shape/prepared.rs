//! Retained `Send + Sync` per-face and per-edge extrema pools on `ShapeMaps` (#741).
use super::tasks::lock;
use crate::brep_extrema::ext_pf::face_bspline_revision;
use crate::brep_extrema::{BRepExtremaExtPC, BRepExtremaExtPF};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topods::{self, Edge, Face, ShapeIterator};
use martensite_tkernel::standard::Failure;
use martensite_tkgeombase::extrema::{ExtAlgo, ExtFlag};
use martensite_tkmath::gp::Point3;
use std::sync::{Arc, Mutex, OnceLock};

/// Thread-safe pool of initialized `BRepExtremaExtPF` workers for one loaded face.
#[derive(Default)]
pub(in crate::brep_extrema) struct PreparedFacePool {
    workers: Mutex<Vec<BRepExtremaExtPF>>,
}

impl PreparedFacePool {
    /// Checks out an initialized `BRepExtremaExtPF`, runs `query`, and returns it to the pool.
    pub(in crate::brep_extrema) fn with_extrema<R>(
        &self,
        face: &Face,
        (flag, algo): (ExtFlag, ExtAlgo),
        query: impl FnOnce(&mut BRepExtremaExtPF) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        let mut ext = lock(&self.workers).pop().unwrap_or_default();
        let rev = face_bspline_revision(face)?;
        if !ext.matches_initialized(face, flag, algo, rev) {
            ext.initialize(face, flag, algo)?;
        }
        let output = query(&mut ext)?;
        lock(&self.workers).push(ext);
        Ok(output)
    }
}

struct BoundaryVertex {
    point: Point3,
    param: f64,
    tolerance: f64,
}

/// Thread-safe pool of initialized `BRepExtremaExtPC` workers and boundary metadata for one edge.
pub(in crate::brep_extrema) struct PreparedEdgePool {
    is_degenerated: bool,
    boundary: Vec<BoundaryVertex>,
    workers: Mutex<Vec<BRepExtremaExtPC>>,
}

impl PreparedEdgePool {
    fn from_edge(edge: &Edge) -> Result<Self, Failure> {
        let is_degenerated = BRepTool::degenerated(edge)?;
        let boundary = if is_degenerated {
            Vec::new()
        } else {
            collect_boundary_vertices(edge)?
        };
        Ok(Self {
            is_degenerated,
            boundary,
            workers: Mutex::new(Vec::new()),
        })
    }

    #[inline]
    pub(in crate::brep_extrema) fn is_degenerated(&self) -> bool {
        self.is_degenerated
    }

    /// Reproduces `helpers::is_on_boundary` from cached topological boundary vertices.
    pub(in crate::brep_extrema) fn is_on_boundary(
        &self,
        sol: &Point3,
        param: f64,
        p_tol: f64,
    ) -> bool {
        self.boundary
            .iter()
            .any(|bv| (bv.param - param).abs() < p_tol && bv.point.distance(sol) < bv.tolerance)
    }

    /// Checks out an initialized `BRepExtremaExtPC`, runs `query`, and returns it to the pool.
    pub(in crate::brep_extrema) fn with_extrema<R>(
        &self,
        edge: &Edge,
        query: impl FnOnce(&mut BRepExtremaExtPC) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        let mut ext = lock(&self.workers).pop().unwrap_or_default();
        if !ext.is_current_for(edge) {
            ext.initialize(edge)?;
        }
        let output = query(&mut ext)?;
        lock(&self.workers).push(ext);
        Ok(output)
    }
}

fn collect_boundary_vertices(edge: &Edge) -> Result<Vec<BoundaryVertex>, Failure> {
    let mut vertices = Vec::new();
    for child in ShapeIterator::new(edge, true, true) {
        let vertex = topods::vertex(&child)?;
        vertices.push(BoundaryVertex {
            point: BRepTool::pnt(&vertex)?,
            param: BRepTool::parameter(&vertex, edge)?,
            tolerance: BRepTool::vertex_tolerance(&vertex)?,
        });
    }
    Ok(vertices)
}

/// Lazy per-edge and per-face prepared pools indexed 1-based alongside `ShapeMaps`.
#[derive(Default)]
pub(in crate::brep_extrema) struct PreparedSubShapes {
    edges: Vec<OnceLock<Arc<PreparedEdgePool>>>,
    faces: Vec<OnceLock<Arc<PreparedFacePool>>>,
}

impl Clone for PreparedSubShapes {
    fn clone(&self) -> Self {
        Self {
            edges: clone_slots(&self.edges),
            faces: clone_slots(&self.faces),
        }
    }
}

fn clone_slots<T>(slots: &[OnceLock<Arc<T>>]) -> Vec<OnceLock<Arc<T>>> {
    slots
        .iter()
        .map(|slot| {
            let copy = OnceLock::new();
            if let Some(value) = slot.get() {
                let _ = copy.set(Arc::clone(value));
            }
            copy
        })
        .collect()
}

impl PreparedSubShapes {
    /// Clears and resizes lazy slots when a shape side is decomposed; zero allocs when empty.
    pub(super) fn reset(&mut self, edge_count: usize, face_count: usize) {
        self.edges.clear();
        if edge_count > 0 {
            self.edges.resize_with(edge_count, OnceLock::new);
        }
        self.faces.clear();
        if face_count > 0 {
            self.faces.resize_with(face_count, OnceLock::new);
        }
    }

    /// Gets or initializes the prepared pool for 1-based edge `index`.
    pub(in crate::brep_extrema) fn edge_pool(
        &self,
        index: usize,
        edge: &Edge,
    ) -> Result<Option<&PreparedEdgePool>, Failure> {
        let Some(slot) = self.edges.get(index.wrapping_sub(1)) else {
            return Ok(None);
        };
        if let Some(pool) = slot.get() {
            return Ok(Some(pool.as_ref()));
        }
        let built = Arc::new(PreparedEdgePool::from_edge(edge)?);
        let _ = slot.set(built);
        Ok(slot.get().map(Arc::as_ref))
    }

    /// Gets or initializes the prepared pool for 1-based face `index`.
    pub(in crate::brep_extrema) fn face_pool(&self, index: usize) -> Option<&PreparedFacePool> {
        let slot = self.faces.get(index.wrapping_sub(1))?;
        Some(
            slot.get_or_init(|| Arc::new(PreparedFacePool::default()))
                .as_ref(),
        )
    }
}

/// Prepared pool table reference for one map of a `MapPair`.
#[derive(Clone, Copy)]
pub(in crate::brep_extrema) enum PreparedMapKind<'a> {
    Edges(&'a PreparedSubShapes),
    Faces(&'a PreparedSubShapes),
}

/// Prepared sub-shape pool handle for one concrete index in a `CheckPair`.
#[derive(Clone, Copy)]
pub(in crate::brep_extrema) enum PreparedSlot<'a> {
    Edge(&'a PreparedSubShapes, usize),
    Face(&'a PreparedSubShapes, usize),
}

impl<'a> PreparedMapKind<'a> {
    pub(super) fn at(self, index: usize) -> PreparedSlot<'a> {
        match self {
            Self::Edges(sub) => PreparedSlot::Edge(sub, index),
            Self::Faces(sub) => PreparedSlot::Face(sub, index),
        }
    }
}

/// Optional prepared slots for both sub-shapes handed to `BRepExtremaDistanceSS`.
#[derive(Clone, Copy, Default)]
pub(in crate::brep_extrema) struct PairPrepared<'a> {
    pub(in crate::brep_extrema) first: Option<PreparedSlot<'a>>,
    pub(in crate::brep_extrema) second: Option<PreparedSlot<'a>>,
}
