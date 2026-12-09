//! Martensite's build driver: PR validation and releases, run identically by
//! the single CI workflow and by contributors (`cargo xtask --help`).

mod affected;
mod archive;
mod archive_graph;
mod bench;
mod cache_warm;
mod cargo;
mod changelog;
mod ci_tests;
mod cli;
mod compiler_inventory;
mod context;
mod error;
#[cfg(test)]
mod fake_runner;
mod git;
mod global_state_guard;
mod inventory_impact;
mod lint;
mod macos_vulkan;
mod occt_parity;
mod package_manifest;
mod plan;
mod pr;
mod pr_matrix;
mod process;
mod publication_plan;
mod publication_record;
mod publish;
mod published_history;
mod release;
mod release_build_inputs;
mod release_ci;
mod release_impact;
mod release_input_layout;
mod release_macro_inputs;
mod release_manifest;
mod release_manifest_inputs;
mod release_qa_manifest;
mod release_reuse;
mod release_scope;
mod release_sources;
mod release_test_inputs;
mod report;
mod shaders;
mod source_sdk;
mod suite_weights;
mod targets;
mod thread_safety_manifest;
mod thread_sanitizer;
mod thread_sanitizer_selection;
#[cfg(test)]
mod unsafe_inventory;
mod version;
mod wasm;
mod wgsl_lighting;
#[cfg(test)]
mod workflow_publish_tests;
mod workspace;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let command = cli::Cli::parse().command;
    match cli::execute(command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
