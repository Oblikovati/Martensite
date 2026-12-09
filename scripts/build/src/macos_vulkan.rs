//! Portable macOS MoltenVK renderer regression suite for PR and release CI (#672).
use std::collections::BTreeSet;
use std::path::Path;

use crate::context::BuildContext;
use crate::error::BuildResult;
use crate::git::ChangedFile;
use crate::process::CommandSpec;

/// Exact GitHub Actions job name checked by release rehearsal receipts.
pub(crate) const JOB_NAME: &str = "macos vulkan tests (aarch64-apple-darwin)";

/// Integration suites in `martensite-vulkan` that run natively against MoltenVK on macOS
/// without requiring Linux Mesa lavapipe baselines or `VK_EXT_provoking_vertex` (#672).
const INTEGRATION_TESTS: [&str; 6] = [
    "moltenvk_render_regressions",
    "memory_info_public",
    "memory_info_gpu",
    "texture_limit_public",
    "line_width_public",
    "view_layer_clear_cpu",
];

/// Unit-test filters in `martensite-vulkan --lib` covering MoltenVK buffer and shadow-map fixes.
const UNIT_FILTERS: [&str; 2] = [
    "backend::memory_arena::tests",
    "backend::shadow_maps::tests",
];

/// Selects the macOS MoltenVK test job when `martensite-vulkan` is affected or CI wiring changes.
pub(crate) fn selected(packages: &BTreeSet<String>, changed: &[ChangedFile]) -> bool {
    packages.contains("martensite-vulkan")
        || changed.iter().any(|file| affects_execution(&file.path))
}

fn affects_execution(path: &str) -> bool {
    path == ".github/workflows/martensite.yml"
        || path.starts_with(".github/actions/setup-macos-renderer-tests/")
        || path == "scripts/build/src/macos_vulkan.rs"
}

/// Runs the portable macOS MoltenVK regression suites against the active host Vulkan runtime.
/// Example: `run(&context)?`.
pub(crate) fn run(context: &BuildContext<'_>) -> BuildResult<()> {
    let unit = unit_test_command(context.root());
    context
        .reporter
        .step("macOS MoltenVK unit regressions", || {
            context.runner.run(&unit)
        })?;
    let integration = integration_test_command(context.root());
    context
        .reporter
        .step("macOS MoltenVK render regressions", || {
            context.runner.run(&integration)
        })
}

fn unit_test_command(root: &Path) -> CommandSpec {
    let mut args = vec![
        "test",
        "--locked",
        "--no-fail-fast",
        "--package",
        "martensite-vulkan",
        "--lib",
        "--",
    ];
    args.extend(UNIT_FILTERS);
    args.push("--test-threads=1");
    CommandSpec::new("cargo", root).args(args)
}

fn integration_test_command(root: &Path) -> CommandSpec {
    let mut args = vec![
        "test",
        "--locked",
        "--no-fail-fast",
        "--package",
        "martensite-vulkan",
    ];
    for name in INTEGRATION_TESTS {
        args.push("--test");
        args.push(name);
    }
    args.extend(["--", "--test-threads=1"]);
    CommandSpec::new("cargo", root).args(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::tests::context_at;
    use crate::fake_runner::RecordingRunner;

    fn changed(path: &str) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            deleted: false,
            untracked: false,
        }
    }

    #[test]
    fn selection_tracks_vulkan_package_and_macos_ci_wiring() {
        let empty = BTreeSet::new();
        assert!(!selected(&empty, &[]));
        assert!(selected(&BTreeSet::from(["martensite-vulkan".into()]), &[]));
        assert!(!selected(
            &BTreeSet::from(["martensite-tkmath".into()]),
            &[changed("crates/martensite-tkmath/src/lib.rs")]
        ));
        for path in [
            ".github/workflows/martensite.yml",
            ".github/actions/setup-macos-renderer-tests/action.yml",
            "scripts/build/src/macos_vulkan.rs",
        ] {
            assert!(selected(&empty, &[changed(path)]), "{path}");
        }
    }

    #[test]
    fn run_executes_unit_and_integration_moltenvk_suites() {
        let runner = RecordingRunner::default();
        let dir = tempfile::tempdir().unwrap();
        let context = context_at(&runner, dir.path());
        run(&context).unwrap();
        let commands: Vec<_> = runner
            .commands()
            .into_iter()
            .filter(|cmd| cmd.starts_with("cargo "))
            .collect();
        assert_eq!(commands.len(), 2);
        assert!(
            commands[0]
                .contains("--lib -- backend::memory_arena::tests backend::shadow_maps::tests")
        );
        for suite in INTEGRATION_TESTS {
            assert!(commands[1].contains(&format!("--test {suite}")), "{suite}");
        }
    }

    #[test]
    fn workflow_wires_macos_vulkan_job_and_verify_gate() {
        let workflow =
            include_str!("../../../.github/workflows/martensite.yml").replace("\r\n", "\n");
        assert!(
            workflow.contains(
                "has-macos-vulkan-tests: ${{ steps.plan.outputs.has-macos-vulkan-tests }}"
            )
        );
        assert!(workflow.contains("  macos-vulkan-tests:\n    needs: plan\n"));
        assert!(workflow.contains(&format!("name: {JOB_NAME}")));
        assert!(workflow.contains("runs-on: macos-latest"));
        assert!(workflow.contains("uses: ./.github/actions/setup-macos-renderer-tests"));
        assert!(workflow.contains("run: cargo xtask ci macos-vulkan-tests"));
        assert!(workflow.contains("MACOS_VULKAN_RESULT: ${{ needs.macos-vulkan-tests.result }}"));
    }
}
