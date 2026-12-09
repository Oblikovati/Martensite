//! Dependency-aware CI test jobs and their required aggregate gate (#250).

use std::collections::BTreeSet;

use crate::cargo::{BuildTarget, CargoTasks, PackageSelection};
use crate::context::BuildContext;
use crate::error::{BuildError, BuildResult};
use crate::plan::CiPlan;
use crate::workspace::CargoWorkspace;

struct PlannedPackages {
    names: BTreeSet<String>,
    history_sha256: Option<String>,
    changed: Vec<crate::git::ChangedFile>,
}

fn selected_packages(context: &BuildContext<'_>, plan: &CiPlan) -> BuildResult<BTreeSet<String>> {
    Ok(planned_packages(context, plan)?.names)
}

fn planned_packages(context: &BuildContext<'_>, plan: &CiPlan) -> BuildResult<PlannedPackages> {
    let workspace = CargoWorkspace::load(context.runner, context.root())?;
    match plan {
        CiPlan::PullRequest { base } => planned_pull_request(context, &workspace, base),
        CiPlan::Release { version, .. } => planned_release(context, &workspace, version),
        CiPlan::Sanitizer => Ok(PlannedPackages {
            names: BTreeSet::new(),
            history_sha256: None,
            changed: Vec::new(),
        }),
    }
}

fn planned_release(
    context: &BuildContext<'_>,
    workspace: &CargoWorkspace,
    version: &semver::Version,
) -> BuildResult<PlannedPackages> {
    let scope = crate::release_scope::ReleaseScope::load(context, workspace, version)?;
    let changed = match &scope.baseline {
        Some(base) => context.git.changed_files(base)?,
        None => Vec::new(),
    };
    Ok(PlannedPackages {
        changed,
        names: scope.tests.into_iter().collect(),
        history_sha256: scope.history_sha256,
    })
}

fn planned_pull_request(
    context: &BuildContext<'_>,
    workspace: &CargoWorkspace,
    base: &str,
) -> BuildResult<PlannedPackages> {
    let merge_base = context.git.merge_base(base)?;
    let changed = context.git.changed_files(&merge_base)?;
    Ok(PlannedPackages {
        names: crate::release_impact::pull_request_packages(
            context,
            workspace,
            &merge_base,
            &changed,
        )?,
        changed,
        history_sha256: None,
    })
}

/// Revalidates sanitizer ownership using the same pinned scope as package tests.
/// Example: `let controls = sanitizer_controls(context, plan)?;`.
pub(crate) fn sanitizer_controls(
    context: &BuildContext<'_>,
    plan: &CiPlan,
) -> BuildResult<Vec<crate::thread_sanitizer_selection::Control>> {
    if matches!(plan, CiPlan::Sanitizer) {
        return Ok(vec![
            crate::thread_sanitizer_selection::Control::ToolkitBorrowedJobs,
        ]);
    }
    let selection = planned_packages(context, plan)?;
    Ok(crate::thread_sanitizer_selection::select(
        &selection.names,
        &selection.changed,
    ))
}

/// Emits each affected package exactly once, including empty selections for documentation-only changes.
///
/// ```ignore
/// let outputs = matrix_outputs(&context, &plan)?;
/// ```
pub fn matrix_outputs(
    context: &BuildContext<'_>,
    plan: &CiPlan,
) -> BuildResult<Vec<(&'static str, String)>> {
    if matches!(plan, CiPlan::Sanitizer) {
        return Ok(vec![
            ("has-tests", "false".to_owned()),
            (
                "test-matrix",
                serde_json::json!({ "include": [] }).to_string(),
            ),
            ("has-sanitizer", "true".to_owned()),
            ("has-macos-vulkan-tests", "false".to_owned()),
        ]);
    }
    let selection = planned_packages(context, plan)?;
    let sanitizer = crate::thread_sanitizer_selection::select(&selection.names, &selection.changed);
    let macos_vulkan = crate::macos_vulkan::selected(&selection.names, &selection.changed);
    let packages = selection.names;
    let matrix = match plan {
        CiPlan::PullRequest { .. } => crate::pr_matrix::pr_test_matrix(&packages),
        CiPlan::Release { .. } => crate::release_ci::release_test_matrix(&packages),
        CiPlan::Sanitizer => unreachable!("handled above"),
    };
    let mut outputs = vec![
        ("has-tests", (!packages.is_empty()).to_string()),
        ("test-matrix", matrix.to_string()),
        ("has-sanitizer", (!sanitizer.is_empty()).to_string()),
        ("has-macos-vulkan-tests", macos_vulkan.to_string()),
    ];
    if let Some(history) = selection.history_sha256 {
        outputs.push(("release-history", history));
    }
    Ok(outputs)
}

/// Revalidates membership before running unit, integration and documentation tests.
/// A split package runs only part `part` of its planned parts (#470).
///
/// ```ignore
/// test_package(&context, &plan, "martensite-tkmath", 0, &BuildTarget::Host)?;
/// ```
pub fn test_package(
    context: &BuildContext<'_>,
    plan: &CiPlan,
    package: &str,
    part: usize,
    target: &BuildTarget,
) -> BuildResult<()> {
    if !selected_packages(context, plan)?.contains(package) {
        return Err(BuildError::Usage(format!(
            "test package {package:?}; expected a member of the affected package set"
        )));
    }
    let part = crate::cargo::TestPart::planned(package, part)?;
    let selection = PackageSelection::Packages(vec![package.to_owned()]);
    let cargo = CargoTasks::new(context.runner, context.root());
    match part {
        Some(part) => cargo.test_part(&selection, target, part),
        None => cargo.test(&selection, target),
    }
}

/// Recomputes a release shard before running its unit, integration and doc tests.
///
/// ```ignore
/// test_shard(&context, &plan, 0, &target)?;
/// ```
pub fn test_shard(
    context: &BuildContext<'_>,
    plan: &CiPlan,
    shard: usize,
    target: &BuildTarget,
) -> BuildResult<()> {
    let packages = selected_shard(context, plan, shard, target)?;
    context.reporter.note(&format!(
        "Release test shard {shard}: {}",
        packages.join(", ")
    ));
    if packages.is_empty() {
        return Ok(());
    }
    CargoTasks::new(context.runner, context.root())
        .test(&PackageSelection::Packages(packages), target)
}

fn selected_shard(
    context: &BuildContext<'_>,
    plan: &CiPlan,
    shard: usize,
    target: &BuildTarget,
) -> BuildResult<Vec<String>> {
    let release = release_target(target).filter(|_| matches!(plan, CiPlan::Release { .. }));
    let Some(release) = release else {
        return Err(BuildError::Usage(format!(
            "test shard {shard}, plan {plan:?}, target {target:?}; expected a release on a supported target"
        )));
    };
    let shards = crate::release_ci::release_shards(&selected_packages(context, plan)?, release);
    shards.get(shard).cloned().ok_or_else(|| {
        BuildError::Usage(format!(
            "test shard {shard}; expected an index below {}",
            shards.len()
        ))
    })
}

fn release_target(target: &BuildTarget) -> Option<&'static crate::targets::ReleaseTarget> {
    let triple = target.triple()?;
    crate::targets::RELEASE_TARGETS
        .iter()
        .find(|release| release.triple == triple)
}

/// Fails closed on failed, cancelled or unexpectedly skipped matrix jobs.
///
/// ```ignore
/// require_success("success", "success", true)?;
/// ```
pub fn require_success(checks: &str, tests: &str, has_tests: bool) -> BuildResult<()> {
    let expected_tests = if has_tests { "success" } else { "skipped" };
    if checks == "success" && tests == expected_tests {
        return Ok(());
    }
    Err(BuildError::Usage(format!(
        "CI jobs: checks={checks:?}, tests={tests:?}; expected checks=success, tests={expected_tests}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::tests::context_at;
    use crate::fake_runner::RecordingRunner;
    use crate::workspace::tests::sample_metadata;
    use std::path::Path;

    pub(super) fn fixture(path: &str) -> (RecordingRunner, CiPlan) {
        let runner = RecordingRunner::default()
            .with_stdout("git merge-base origin/main HEAD", "base1")
            .with_stdout(
                "git diff --name-status --no-renames -z base1",
                &format!("M\0{path}\0"),
            )
            .with_stdout(
                "cargo metadata --format-version 1 --no-deps --locked",
                &sample_metadata(),
            );
        (
            runner,
            CiPlan::PullRequest {
                base: "origin/main".into(),
            },
        )
    }

    #[test]
    fn matrix_covers_affected_packages_once_without_base_dependencies() {
        for (path, expected) in [
            (
                "crates/martensite-kernel/src/lib.rs",
                vec!["martensite-kernel"],
            ),
            (
                "crates/martensite-math/src/lib.rs",
                vec!["martensite-kernel", "martensite-math"],
            ),
            ("README.md", vec![]),
        ] {
            assert_matrix(path, expected);
        }
    }

    fn assert_matrix(path: &str, expected: Vec<&str>) {
        let (runner, plan) = fixture(path);
        let outputs = matrix_outputs(&context_at(&runner, Path::new("/repo")), &plan).unwrap();
        assert_eq!(outputs[0].1, (!expected.is_empty()).to_string());
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&outputs[1].1).unwrap(),
            single_part_rows(&expected)
        );
    }

    fn single_part_rows(packages: &[&str]) -> serde_json::Value {
        let rows: Vec<_> = packages
            .iter()
            .map(|package| {
                serde_json::json!({"package": package, "part": 0, "parts": 1, "label": package})
            })
            .collect();
        serde_json::json!({"include": rows})
    }

    #[test]
    fn package_job_runs_full_test_command_and_rejects_unaffected_package() {
        let (runner, plan) = fixture("crates/martensite-kernel/src/lib.rs");
        let context = context_at(&runner, Path::new("/repo"));
        test_package(&context, &plan, "martensite-kernel", 0, &BuildTarget::Host).unwrap();
        assert!(runner.commands().contains(
            &"cargo nextest run --locked --package martensite-kernel --no-fail-fast".into()
        ));
        assert!(test_package(&context, &plan, "martensite-math", 0, &BuildTarget::Host).is_err());
    }

    #[test]
    fn planned_package_remains_valid_after_remote_base_advances() {
        let sha = "a".repeat(40);
        let trigger = crate::plan::CiTrigger {
            event: "pull_request".into(),
            base_sha: sha.clone(),
            ..crate::plan::CiTrigger::default()
        };
        let plan = crate::plan::plan_for(&trigger).unwrap();
        for moving_base in ["base1", "merged-head"] {
            let (runner, _) = fixture("crates/martensite-kernel/src/lib.rs");
            let runner = runner
                .with_stdout("git merge-base origin/main HEAD", moving_base)
                .with_stdout(&format!("git merge-base {sha} HEAD"), "base1");
            assert_pinned_package_selection(&runner, &plan);
        }
    }

    fn assert_pinned_package_selection(runner: &RecordingRunner, plan: &CiPlan) {
        let context = context_at(runner, Path::new("/repo"));
        let outputs = matrix_outputs(&context, plan).unwrap();
        assert_eq!(
            outputs[1].1,
            r#"{"include":[{"label":"martensite-kernel","package":"martensite-kernel","part":0,"parts":1}]}"#
        );
        test_package(&context, plan, "martensite-kernel", 0, &BuildTarget::Host).unwrap();
        assert!(test_package(&context, plan, "martensite-math", 0, &BuildTarget::Host).is_err());
        assert!(
            !runner
                .commands()
                .iter()
                .any(|command| command.contains("origin/main"))
        );
    }

    #[test]
    fn aggregate_rejects_missing_failed_and_cancelled_jobs() {
        assert!(require_success("success", "success", true).is_ok());
        assert!(require_success("success", "skipped", false).is_ok());
        for status in ["failure", "cancelled", "skipped", ""] {
            assert!(require_success(status, "success", true).is_err());
            assert!(require_success("success", status, true).is_err());
        }
    }

    fn initial_release_fixture() -> (RecordingRunner, CiPlan) {
        let runner = RecordingRunner::default().with_stdout(
            "cargo metadata --format-version 1 --no-deps --locked",
            &sample_metadata(),
        );
        let plan = CiPlan::Release {
            version: semver::Version::new(0, 3, 6),
            publish: false,
        };
        (
            crate::published_history::fixtures::seed_releases(runner, ""),
            plan,
        )
    }

    #[test]
    fn release_matrix_covers_each_package_on_every_native_target() {
        let (runner, plan) = initial_release_fixture();
        let context = context_at(&runner, Path::new("/repo"));
        let outputs = matrix_outputs(&context, &plan).unwrap();
        assert_eq!(outputs[0].1, "true");
        let matrix: serde_json::Value = serde_json::from_str(&outputs[1].1).unwrap();
        let rows = matrix["include"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        for target in crate::targets::RELEASE_TARGETS {
            for shard in 0..2 {
                assert!(rows.contains(&serde_json::json!({
                    "target": target.triple, "runner": target.runner, "shard": shard
                })));
            }
        }
    }

    #[test]
    fn release_shards_execute_on_each_native_target() {
        let (runner, plan) = initial_release_fixture();
        let context = context_at(&runner, Path::new("/repo"));
        for target in crate::targets::RELEASE_TARGETS {
            for shard in 0..2 {
                let target = BuildTarget::Triple(target.triple.into());
                test_shard(&context, &plan, shard, &target).unwrap();
            }
        }
        let commands = runner.commands();
        let tests = commands
            .iter()
            .filter(|c| c.starts_with("cargo nextest run "));
        assert_eq!(tests.count(), 6);
    }

    #[test]
    fn release_shards_reject_out_of_range_indices_and_unsupported_targets() {
        let (runner, plan) = initial_release_fixture();
        let context = context_at(&runner, Path::new("/repo"));
        let target = BuildTarget::Triple(crate::targets::PRIMARY_TARGET.triple.into());
        assert!(test_shard(&context, &plan, 2, &target).is_err());
        for target in [
            BuildTarget::Host,
            BuildTarget::Triple("unlisted-target".into()),
            BuildTarget::Triple("x86_64-apple-darwin".into()),
        ] {
            assert!(test_shard(&context, &plan, 0, &target).is_err());
        }
        assert!(
            !runner
                .commands()
                .iter()
                .any(|c| c.starts_with("cargo test ") || c.starts_with("cargo nextest "))
        );
    }

    #[test]
    fn release_shards_reject_pull_request_plans() {
        let (runner, plan) = fixture("crates/martensite-kernel/src/lib.rs");
        let context = context_at(&runner, Path::new("/repo"));
        let target = BuildTarget::Triple(crate::targets::PRIMARY_TARGET.triple.into());
        assert!(test_shard(&context, &plan, 0, &target).is_err());
        assert!(
            !runner
                .commands()
                .iter()
                .any(|c| c.starts_with("cargo test ") || c.starts_with("cargo nextest "))
        );
    }
}

#[cfg(test)]
mod bookkeeping_tests {
    use super::*;
    use crate::{context::tests::context_at, fake_runner::RecordingRunner};

    struct ManifestBookkeepingFixture {
        root: tempfile::TempDir,
        runner: RecordingRunner,
    }

    impl ManifestBookkeepingFixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let directory = root.path().join("crates/martensite-math");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(root.path().join("Cargo.toml"), "[workspace]").unwrap();
            std::fs::write(
                directory.join("Cargo.toml"),
                "[package]\nname='martensite-math'\nversion='0.3.1'",
            )
            .unwrap();
            let runner = bookkeeping_runner(root.path());
            Self { root, runner }
        }
    }

    fn bookkeeping_runner(root: &std::path::Path) -> RecordingRunner {
        RecordingRunner::default()
            .with_stdout("git rev-parse --show-toplevel", &root.display().to_string())
            .with_stdout("git merge-base origin/main HEAD", "base")
            .with_stdout(
                "git diff --name-status --no-renames -z base",
                "M\0crates/martensite-math/Cargo.toml\0",
            )
            .with_stdout(
                "cargo metadata --format-version 1 --no-deps --locked",
                &crate::workspace::tests::metadata_at(&root.display().to_string(), "0.3.1"),
            )
            .with_stdout("git show base:Cargo.toml", "[workspace]")
            .with_stdout(
                "git ls-tree -r --name-only -z base",
                "crates/martensite-math/Cargo.toml\0",
            )
            .with_stdout(
                "git show base:crates/martensite-math/Cargo.toml",
                "[package]\nname='martensite-math'\nversion='0.3.0'",
            )
    }

    #[test]
    fn version_only_manifest_does_not_add_a_base_dependency_to_pr_tests() {
        let fixture = ManifestBookkeepingFixture::new();
        let context = context_at(&fixture.runner, fixture.root.path());
        let plan = CiPlan::PullRequest {
            base: "origin/main".into(),
        };
        assert_eq!(matrix_outputs(&context, &plan).unwrap()[0].1, "false");
    }
}

#[cfg(test)]
#[path = "ci_release_tests.rs"]
mod release_selection_tests;

#[cfg(test)]
#[path = "ci_sanitizer_tests.rs"]
mod sanitizer_selection_tests;
