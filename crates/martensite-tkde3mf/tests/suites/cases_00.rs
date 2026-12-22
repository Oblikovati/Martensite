// One module for each source file.
#[path = "../assembly_cases.rs"]
pub mod assembly_cases;
#[path = "../configuration.rs"]
pub mod configuration;
#[path = "../malformed_files.rs"]
pub mod malformed_files;
#[path = "../material_cases.rs"]
pub mod material_cases;
#[path = "../provider_cases.rs"]
pub mod provider_cases;
#[path = "../solid_round_trip.rs"]
pub mod solid_round_trip;
#[path = "../support/mod.rs"]
pub mod support;
#[path = "../writer_cases.rs"]
pub mod writer_cases;
