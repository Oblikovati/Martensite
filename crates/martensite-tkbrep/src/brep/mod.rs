//! BRep: the boundary representation of the TopoDS shapes.
//!
//! The concrete TShapes [`BRepTVertex`], [`BRepTEdge`] and [`BRepTFace`] carry the
//! geometry: a point and a tolerance for a vertex, a list of curve representations
//! (3D curves, p-curves, regularities and polygons) for an edge, and a located
//! surface and triangulations for a face. [`BRepBuilder`] builds and updates them and
//! [`BRepTool`] queries them. The Rust mapping is in
pub mod access;
mod builder;
mod curve3d;
mod curve_on_2_surfaces;
mod curve_on_closed_surface;
mod curve_on_surface;
mod curve_representation;
pub mod cylindrical_split;
mod dump;
pub mod errors;
pub mod face_input_capture;
mod gcurve;
pub mod line_edge_capture;
pub mod planar_attachment;
mod point_on_curve;
mod point_representation;
mod points_on_surface;
mod polygon3d;
mod polygon_on_surface;
mod polygon_on_triangulation;
pub mod spherical_attachment;
mod tedge;
mod tface;
pub(crate) mod tool;
mod tvertex;

pub use builder::BRepBuilder;
pub use builder::update_curves;
pub use curve_on_2_surfaces::BRepCurveOn2Surfaces;
pub use curve_on_closed_surface::BRepCurveOnClosedSurface;
pub use curve_on_surface::{BRepCurveOnSurface, BRepCurveOnSurfaceSource, CurveOnSurfaceState};
pub use curve_representation::{
    BRepCurveRepresentation, CurveRepresentationBase, dump_curve_representation,
};
pub use curve3d::BRepCurve3D;
pub use gcurve::{BRepGCurve, GCurveBase, dump_gcurve};
pub use point_on_curve::BRepPointOnCurve;
pub use point_representation::{
    BRepPointRepresentation, PointRepresentationBase, dump_point_representation,
};
pub use points_on_surface::{
    BRepPointOnCurveOnSurface, BRepPointOnSurface, BRepPointsOnSurface, PointsOnSurfaceBase,
    dump_points_on_surface,
};
pub use polygon_on_surface::{
    BRepPolygonOnClosedSurface, BRepPolygonOnSurface, BRepPolygonOnSurfaceSource,
};
pub use polygon_on_triangulation::{
    BRepPolygonOnClosedTriangulation, BRepPolygonOnTriangulation, BRepPolygonOnTriangulationSource,
};
pub use polygon3d::BRepPolygon3D;
pub use tedge::BRepTEdge;
pub use tface::BRepTFace;
pub use tool::{BRepTool, EdgeCurve3D, EdgeCurveOnSurface, EdgePCurve};
pub use tvertex::BRepTVertex;
