//! One executable per toolkit keeps repeated linkage out of Martensite tests.
#![allow(clippy::module_inception, clippy::duplicate_mod)] // Preserve case identity and fixture isolation.
include!("suites/cases_00.rs");
#[path = "brep_bnd_lib_mesh_faces_738.rs"]
mod brep_bnd_lib_mesh_faces_738;
#[path = "brep_extrema_bspline_point_face_741.rs"]
mod brep_extrema_bspline_point_face_741;
#[path = "closed_face_validation/mod.rs"]
mod closed_face_validation;
#[path = "int_curves_face_planar_742.rs"]
mod int_curves_face_planar_742;
#[path = "surface_integration_accuracy.rs"]
mod surface_integration_accuracy;
#[path = "surface_property_policy/mod.rs"]
mod surface_property_policy;
