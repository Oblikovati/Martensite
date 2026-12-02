//! One executable per toolkit keeps repeated linkage out of Martensite tests.
#![allow(clippy::module_inception, clippy::duplicate_mod)] // Preserve case identity and fixture isolation.
include!("suites/cases_00.rs");
#[path = "suites/geom_step_round_trip.rs"]
mod geom_step_round_trip;
include!("suites/cases_01.rs");
