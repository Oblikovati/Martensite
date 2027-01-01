//! One executable per toolkit keeps repeated linkage out of Martensite tests.
#![allow(clippy::module_inception, clippy::duplicate_mod)] // Preserve case identity and fixture isolation.
include!("suites/cases_00.rs");
#[path = "brep_mesh_angular_scaling_740.rs"]
mod brep_mesh_angular_scaling_740;
