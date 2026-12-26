//! Domain types and tolerance policy for exact convex polyhedron rounding (#699).
use crate::chfi3d::ChFi3dFilBuilder;
use martensite_tkbrep::topods::{Edge, Face, Shape, Vertex};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkmath::gp::{Direction3, Point3};
use std::collections::BTreeSet;

/// Distinct builder tolerances threaded through convex polyhedron rounding.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ConvexTolerances {
    /// Spatial 3D tolerance (`builder.base.tolesp`).
    pub spatial: f64,
    /// Parametric 2D tolerance (`builder.base.tol2d`).
    pub param_2d: f64,
    /// 3D approximation tolerance (`builder.base.tolapp3d`).
    pub approx_3d: f64,
    /// Angular tolerance (`builder.base.angular`).
    pub angular: f64,
}

impl ConvexTolerances {
    /// Extracts distinct tolerances from `builder`, clamping below kernel floor values.
    pub(crate) fn from_builder(builder: &ChFi3dFilBuilder) -> Self {
        Self {
            spatial: builder.base.tolesp.max(precision::confusion()),
            param_2d: builder.base.tol2d.max(precision::p_confusion()),
            approx_3d: builder.base.tolapp3d.max(precision::confusion()),
            angular: builder.base.angular.max(precision::angular()),
        }
    }

    /// Transitive vertex-clustering merge threshold scaled to polyhedron diagonal.
    pub(crate) fn merge_tol(self, diag: f64) -> f64 {
        (1.0e-7 * diag)
            .min(0.1 * self.spatial)
            .max(precision::confusion())
    }

    /// Minimum non-degenerate shrunk edge length.
    pub(crate) fn min_edge_length(self, diag: f64) -> f64 {
        (1.0e-7 * diag)
            .min(self.spatial)
            .max(precision::confusion())
    }

    /// Minimum dihedral sine for strict convexity along an edge.
    pub(crate) fn min_dihedral_sin(self) -> f64 {
        martensite_cmath::sin(self.angular)
            .min(1.0e-6)
            .max(precision::angular())
    }

    /// Bounded maximum entity tolerance accepted after solid assembly.
    pub(crate) fn tolerance_cap(self) -> f64 {
        (10.0 * self.approx_3d.max(self.spatial)).max(10.0 * precision::confusion())
    }
}

/// A closed half-space `{ x : normal · x <= offset }` with unit outward normal.
#[derive(Clone, Debug)]
pub(crate) struct HalfSpace {
    pub normal: Direction3,
    pub offset: f64,
    pub source_faces: Vec<Face>,
}

/// An original polyhedron edge mapped to the ordered pair of half-space indices it joins.
#[derive(Clone)]
pub(crate) struct OriginalEdgeRecord {
    pub edge: Edge,
    pub planes: (usize, usize),
}

/// An original polyhedron vertex mapped to the set of incident half-space indices.
#[derive(Clone)]
pub(crate) struct OriginalVertexRecord {
    pub vertex: Vertex,
    pub planes: BTreeSet<usize>,
}

/// Verified strictly convex polyhedron input ready for exact shrinking by `radius`.
pub(crate) struct ConvexPolyhedronInput {
    pub planes: Vec<HalfSpace>,
    pub vertices: Vec<Point3>,
    pub original_edges: Vec<OriginalEdgeRecord>,
    pub original_vertices: Vec<OriginalVertexRecord>,
    pub bbox_min: Point3,
    pub bbox_max: Point3,
    pub diag: f64,
    pub radius: f64,
    pub tolerances: ConvexTolerances,
}

/// One surviving face of the shrunk convex polyhedron `Q = P ⊖ B_R`.
#[derive(Clone, Debug)]
pub(crate) struct ShrunkFace {
    pub plane_index: usize,
    pub normal: Direction3,
    pub offset: f64,
    /// Indices into `ShrunkPolyhedron::vertices`, ordered CCW when viewed from outside `Q`.
    pub vertices: Vec<usize>,
}

/// One undirected manifold edge of `Q`, oriented along `face_left`'s half-edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShrunkEdge {
    pub v_start: usize,
    pub v_end: usize,
    /// Face containing directed half-edge `(v_start -> v_end)`.
    pub face_left: usize,
    /// Face containing directed half-edge `(v_end -> v_start)`.
    pub face_right: usize,
}

/// Verified closed 3D convex polyhedron `Q = P ⊖ B_R` with positive volume.
#[derive(Clone, Debug)]
pub(crate) struct ShrunkPolyhedron {
    pub vertices: Vec<Point3>,
    pub faces: Vec<ShrunkFace>,
    pub edges: Vec<ShrunkEdge>,
    pub interior_point: Point3,
}

/// Key identifying a shifted corner vertex `v + R * n_f`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CornerVertexKey {
    pub vertex: usize,
    pub face: usize,
}

/// Key identifying a straight boundary edge `(v_start -> v_end)` on planar `face`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct FaceSegmentKey {
    pub face: usize,
    pub v_start: usize,
    pub v_end: usize,
}

/// Key identifying the circular end arc of shrunk `edge` at endpoint `vertex`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EdgeEndpointKey {
    pub edge: usize,
    pub vertex: usize,
}

/// One step in the CCW face fan around a vertex of `Q`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FanStep {
    pub face: usize,
    pub prev_vertex: usize,
    pub next_face: usize,
}

/// Shared circular arc edge connecting two adjacent faces of `Q` at one endpoint vertex.
#[derive(Clone)]
pub(crate) struct ArcEdgeInfo {
    pub edge: Edge,
    /// Unit radial direction at parameter `t = 0` (`n_left`).
    pub x_axis: Direction3,
    /// Unit radial direction at parameter `t = PI/2` (`u_e x n_left`).
    pub y_axis: Direction3,
    /// Arc sweep angle in `(0, PI)`.
    pub angle: f64,
}

/// Specification for constructing one shared circular arc edge on a cylinder end.
pub(crate) struct ArcEdgeSpec<'a> {
    pub center: Point3,
    pub axis: Direction3,
    pub x_axis: Direction3,
    pub y_axis: Direction3,
    pub radius: f64,
    pub angle: f64,
    pub tol: f64,
    pub v_start: &'a Vertex,
    pub v_end: &'a Vertex,
}

/// Surviving planar face mapping from an input face to its outward-shifted replacement.
#[derive(Clone)]
pub(crate) struct FaceSplitRecord {
    pub original: Face,
    pub replacement: Face,
}

/// Generated cylindrical or spherical fillet face paired with its analytic surface.
#[derive(Clone)]
pub(crate) struct GeneratedSurfaceRecord {
    pub face: Face,
    pub surface: Handle<dyn GeomSurface>,
    pub tolerance: f64,
}

/// Complete output of the exact convex polyhedron fast path, ready to publish into a
/// [`ChFi3dFilBuilder`].
pub(crate) struct ConvexPolyhedronResult {
    pub compound: Shape,
    pub face_splits: Vec<FaceSplitRecord>,
    pub generated_surfaces: Vec<GeneratedSurfaceRecord>,
    pub edge_surfaces: Vec<(Edge, Vec<usize>)>,
    pub vertex_surfaces: Vec<(Vertex, Vec<usize>)>,
}
