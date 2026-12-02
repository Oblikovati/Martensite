//! `cargo xtask bench`: runs the recurring kernel API benchmark suite in `scripts/bench`.
use std::path::PathBuf;

use crate::context::BuildContext;
use crate::error::BuildResult;
use crate::process::CommandSpec;

/// Parameters passed from `cargo xtask bench` to `scripts/bench`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchRequest {
    /// Only run cases whose name contains this substring.
    pub filter: Option<String>,
    /// Warmup iterations before timing.
    pub warmup: usize,
    /// Timed iterations per case (median and min are reported).
    pub iters: usize,
    /// Emit machine-readable JSON instead of a human-readable table.
    pub json: bool,
    /// Write benchmark results as JSON to this path.
    pub save: Option<PathBuf>,
    /// Compare current results against a previously saved JSON baseline.
    pub compare: Option<PathBuf>,
}

/// Runs `scripts/bench` in release (`opt-level = 2`) mode with an isolated target directory.
pub fn run_bench(context: &BuildContext<'_>, request: &BenchRequest) -> BuildResult<()> {
    let spec = bench_command(context.git.root(), request);
    context
        .reporter
        .step("Kernel API benchmarks", || context.runner.run(&spec))
}

fn bench_command(root: &std::path::Path, request: &BenchRequest) -> CommandSpec {
    let manifest = root.join("scripts").join("bench").join("Cargo.toml");
    let target_dir = root.join("target").join("bench");
    let mut args = vec![
        "run".to_owned(),
        "--release".to_owned(),
        "--manifest-path".to_owned(),
        manifest.to_string_lossy().into_owned(),
        "--target-dir".to_owned(),
        target_dir.to_string_lossy().into_owned(),
        "--".to_owned(),
        "--warmup".to_owned(),
        request.warmup.to_string(),
        "--iters".to_owned(),
        request.iters.to_string(),
    ];
    if let Some(filter) = &request.filter {
        args.push("--filter".to_owned());
        args.push(filter.clone());
    }
    if request.json {
        args.push("--json".to_owned());
    }
    if let Some(save) = &request.save {
        args.push("--save".to_owned());
        args.push(save.to_string_lossy().into_owned());
    }
    if let Some(compare) = &request.compare {
        args.push("--compare".to_owned());
        args.push(compare.to_string_lossy().into_owned());
    }
    CommandSpec::new("cargo", root).args(args)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{BenchRequest, bench_command};

    #[test]
    fn bench_command_forwards_all_options_to_scripts_bench() {
        let request = BenchRequest {
            filter: Some("tkbrep".into()),
            warmup: 1,
            iters: 5,
            json: true,
            save: Some(PathBuf::from("/tmp/now.json")),
            compare: Some(PathBuf::from("/tmp/base.json")),
        };
        let root = Path::new("/repo");
        let spec = bench_command(root, &request);
        let rendered = spec.display();
        let expected_manifest = root.join("scripts").join("bench").join("Cargo.toml");
        let expected_target = root.join("target").join("bench");
        assert!(rendered.contains(&format!("--manifest-path {}", expected_manifest.display())));
        assert!(rendered.contains(&format!("--target-dir {}", expected_target.display())));
        assert!(rendered.contains("--warmup 1 --iters 5 --filter tkbrep --json"));
        assert!(rendered.contains("--save /tmp/now.json --compare /tmp/base.json"));
    }
}
