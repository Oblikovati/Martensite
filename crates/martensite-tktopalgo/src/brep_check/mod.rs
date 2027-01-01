//! The validity checks of a BRep shape.
//!
//! Each checker derives from the abstract [`BRepCheckResult`]: [`BRepCheckVertex`], [`BRepCheckEdge`], [`BRepCheckWire`],
//! [`BRepCheckFace`], [`BRepCheckShell`] and [`BRepCheckSolid`] record the defects
//! ([`BRepCheckStatus`]) of their shape itself and of the shape in each context it was
//! checked in, and [`BRepCheckAnalyzer`] runs them over a whole shape.
mod analyzer;
mod analyzer_contexts;
mod cylindrical_curve_bounds;
mod edge;
mod edge_bezier_boundary;
mod edge_context;
mod edge_tolerance;
mod errors;
pub(crate) mod explore;
mod face;
mod face_classify;
mod face_wires;
mod package;
mod result;
mod shell;
mod shell_closed;
mod shell_orientation;
mod solid;
mod status;
mod vertex;
mod wire;
mod wire_choix_uv;
mod wire_closed;
mod wire_orientation;
mod wire_self_intersect;
mod wire_self_pairs;
mod wire_simple_cycle;

pub use analyzer::BRepCheckAnalyzer;
pub use cylindrical_curve_bounds::CylindricalCurveBounds;
pub use edge::BRepCheckEdge;
pub use face::BRepCheckFace;
pub use package::BRepCheck;
pub use result::{BRepCheckResult, ResultBase};
pub use shell::BRepCheckShell;
pub use solid::BRepCheckSolid;
pub use status::{BRepCheckStatus, ListOfStatus};
pub use vertex::BRepCheckVertex;
pub use wire::BRepCheckWire;
