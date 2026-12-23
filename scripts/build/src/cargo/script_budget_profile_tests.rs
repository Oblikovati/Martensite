//! Local and CI test front doors must use the same script-budget compilation profile.
use super::*;
use crate::fake_runner::RecordingRunner;

const CI_SCRIPT_PACKAGES: [&str; 15] = [
    "martensite-tkbo",
    "martensite-boolean-cases",
    "martensite-tkbool",
    "martensite-tkfillet",
    "martensite-tkfeat",
    "martensite-tkoffset",
    "martensite-tkdestl",
    "martensite-tkmeshvs",
    "martensite-tkdestep",
    "martensite-tkdeiges",
    "martensite-tkdeobj",
    "martensite-vulkan",
    "martensite-webgpu",
    "martensite-tkvcaf",
    "martensite-tkxcaf",
];

fn specs(selection: PackageSelection) -> Vec<CommandSpec> {
    let runner = RecordingRunner::default();
    CargoTasks::new(&runner, Path::new("/repo"))
        .test(&selection, &BuildTarget::Host)
        .unwrap();
    runner.command_specs()
}
fn package_spec(name: &str) -> CommandSpec {
    let base = CommandSpec::new("cargo", Path::new("/repo")).args([
        "nextest",
        "run",
        "--locked",
        "--package",
        name,
        "--no-fail-fast",
    ]);
    apply_ci_artifact_defaults(base, |key| std::env::var_os(key).is_some())
}
fn doc_spec(name: &str) -> CommandSpec {
    let base = CommandSpec::new("cargo", Path::new("/repo")).args([
        "test",
        "--locked",
        "--package",
        name,
        "--doc",
        "--no-fail-fast",
    ]);
    apply_ci_artifact_defaults(base, |key| std::env::var_os(key).is_some())
}

#[test]
fn bounded_artifact_defaults_apply_unless_caller_overrides() {
    let base = CommandSpec::new("cargo", Path::new("/repo")).args(["test"]);
    let with_defaults = apply_ci_artifact_defaults(base.clone(), |_| false);
    let expected_all = base
        .clone()
        .environment("CARGO_INCREMENTAL", Some("0"))
        .environment("CARGO_PROFILE_DEV_DEBUG", Some("0"))
        .environment("CARGO_PROFILE_TEST_DEBUG", Some("0"))
        .environment("CARGO_PROFILE_DEV_STRIP", Some("debuginfo"))
        .environment("CARGO_PROFILE_TEST_STRIP", Some("debuginfo"));
    assert_eq!(with_defaults, expected_all);

    let with_override =
        apply_ci_artifact_defaults(base.clone(), |key| key == "CARGO_PROFILE_DEV_DEBUG");
    let expected_override = base
        .environment("CARGO_INCREMENTAL", Some("0"))
        .environment("CARGO_PROFILE_TEST_DEBUG", Some("0"))
        .environment("CARGO_PROFILE_DEV_STRIP", Some("debuginfo"))
        .environment("CARGO_PROFILE_TEST_STRIP", Some("debuginfo"));
    assert_eq!(with_override, expected_override);
}
fn optimized(spec: CommandSpec) -> CommandSpec {
    spec.environment("CARGO_PROFILE_DEV_OPT_LEVEL", Some("1"))
        .environment("CARGO_PROFILE_TEST_OPT_LEVEL", Some("1"))
}
#[test]
fn boolean_tests_bind_the_ci_optimization_profile() {
    let found = specs(PackageSelection::Packages(vec![
        "martensite-boolean-cases".into(),
    ]));
    assert_eq!(
        found,
        [
            optimized(package_spec("martensite-boolean-cases")),
            optimized(doc_spec("martensite-boolean-cases")),
        ]
    );
}
#[test]
fn all_existing_ci_script_packages_keep_light_optimization() {
    for name in CI_SCRIPT_PACKAGES {
        let expected = [package_spec(name), doc_spec(name)]
            .map(|spec| with_renderer_fonts(optimized(spec), name));
        assert_eq!(
            specs(PackageSelection::Packages(vec![name.into()])),
            expected
        );
    }
}
/// The Vulkan suite also gets its recorded fonts on Linux (#433).
fn with_renderer_fonts(spec: CommandSpec, name: &str) -> CommandSpec {
    if name != "martensite-vulkan" || !cfg!(target_os = "linux") {
        return spec;
    }
    let config = Path::new("/repo").join("scripts/install/renderer-fontconfig.conf");
    spec.environment_os("FONTCONFIG_FILE", Some(config.as_os_str()))
}
/// The packages the workflow sets the renderer up for; that step also sets level 1.
fn ci_renderer_packages() -> Vec<String> {
    let workflow =
        include_str!("../../../../.github/workflows/martensite.yml").replace("\r\n", "\n");
    let (condition, _) = workflow
        .split_once("matrix.package)\n        uses: ./.github/actions/setup-renderer-tests")
        .unwrap();
    let (_, list) = condition.rsplit_once("fromJSON('").unwrap();
    serde_json::from_str(list.split_once("')").unwrap().0).unwrap()
}
#[test]
fn packages_ci_optimizes_with_the_renderer_setup_are_optimized_locally() {
    // #694: CI ran the Vulkan cases at level 1 and the local gate at level 0.
    let setup = include_str!("../../../../.github/actions/setup-renderer-tests/action.yml");
    assert!(setup.contains("CARGO_PROFILE_DEV_OPT_LEVEL=1"));
    let packages = ci_renderer_packages();
    assert!(packages.contains(&"martensite-vulkan".to_owned()));
    for name in packages {
        assert!(
            CI_SCRIPT_PACKAGES.contains(&name.as_str()),
            "{name} runs at level 1 in CI; expected it in the script-budget packages"
        );
    }
}
#[test]
fn unrelated_package_keeps_its_original_ambient_profile() {
    assert_eq!(
        specs(PackageSelection::Packages(vec!["martensite-tkmath".into()])),
        [
            package_spec("martensite-tkmath"),
            doc_spec("martensite-tkmath")
        ]
    );
}
#[test]
fn mixed_selection_runs_each_package_once_without_losing_case_runner_features() {
    let found = specs(PackageSelection::Packages(vec![
        "martensite-boolean-cases".into(),
        "martensite-process-policy".into(),
    ]));
    let ordinary = package_spec("martensite-process-policy")
        .args(["--features", "martensite-process-policy/case-runner"]);
    let ordinary_doc = doc_spec("martensite-process-policy")
        .args(["--features", "martensite-process-policy/case-runner"]);
    assert_eq!(
        found,
        [
            ordinary,
            ordinary_doc,
            optimized(package_spec("martensite-boolean-cases")),
            optimized(doc_spec("martensite-boolean-cases")),
        ]
    );
}
#[test]
fn workspace_exclusions_apply_to_both_profile_groups() {
    let excluded = "martensite-boolean-cases".to_owned();
    let runner = workspace_runner(&[
        "martensite-boolean-cases",
        "martensite-tkmath",
        "martensite-tkbool",
        "martensite-process-policy",
    ]);
    let groups = script_budget_profiles::groups(
        &PackageSelection::WorkspaceExcept(vec![excluded.clone()]),
        &runner,
        Path::new("/repo"),
    )
    .unwrap();
    assert_eq!(groups.len(), 2);
    assert_membership_count(&groups, &excluded, 0);
    assert_single_membership(&groups);
}
fn assert_single_membership(groups: &[script_budget_profiles::TestGroup]) {
    for name in [
        "martensite-tkmath",
        "martensite-tkbool",
        "martensite-process-policy",
    ] {
        assert_membership_count(groups, name, 1);
    }
}

fn assert_membership_count(
    groups: &[script_budget_profiles::TestGroup],
    name: &str,
    expected: usize,
) {
    assert_eq!(
        groups
            .iter()
            .filter(|g| g.selection.includes_package(name))
            .count(),
        expected
    );
}

#[test]
fn a_failing_group_does_not_skip_the_other_profile_group() {
    let runner = RecordingRunner::default().with_exit_code(
        "cargo nextest run --locked --package martensite-tkmath --no-fail-fast",
        1,
    );
    let selection = PackageSelection::Packages(vec![
        "martensite-tkmath".into(),
        "martensite-boolean-cases".into(),
    ]);
    assert!(
        CargoTasks::new(&runner, Path::new("/repo"))
            .test(&selection, &BuildTarget::Host)
            .is_err()
    );
    assert_eq!(runner.commands().len(), 4);
}
#[test]
fn workflow_uses_driver_package_policy_and_preserves_release_wide_optimization() {
    let workflow =
        include_str!("../../../../.github/workflows/martensite.yml").replace("\r\n", "\n");
    let package_job = workflow
        .split("  tests:\n")
        .nth(1)
        .unwrap()
        .split("  release-tests:\n")
        .next()
        .unwrap();
    assert!(!package_job.contains("CARGO_PROFILE_DEV_OPT_LEVEL"));
    let release_job = workflow
        .split("  release-tests:\n")
        .nth(1)
        .unwrap()
        .split("  thread-sanitizer:\n")
        .next()
        .unwrap();
    assert!(release_job.contains("CARGO_PROFILE_DEV_OPT_LEVEL: '1'"));
}

pub(super) fn workspace_runner(names: &[&str]) -> RecordingRunner {
    let packages: Vec<_> = names
        .iter()
        .map(|name| {
            serde_json::json!({
                "name": name, "version": "0.1.0", "dependencies": [],
                "manifest_path": format!("/repo/crates/{name}/Cargo.toml"),
            })
        })
        .collect();
    let metadata = serde_json::json!({
        "workspace_root": "/repo",
        "target_directory": crate::workspace::tests::native_target_directory(Path::new("/repo")),
        "packages": packages,
    });
    RecordingRunner::default().with_stdout(
        "cargo metadata --format-version 1 --no-deps --locked",
        &metadata.to_string(),
    )
}
#[test]
fn a_reduced_workspace_never_selects_absent_script_packages() {
    let runner = workspace_runner(&["martensite-tkmath"]);
    CargoTasks::new(&runner, Path::new("/repo"))
        .test(&PackageSelection::Workspace, &BuildTarget::Host)
        .unwrap();
    let specs = runner.command_specs();
    assert_eq!(
        &specs[specs.len() - 2..],
        &[
            package_spec("martensite-tkmath"),
            doc_spec("martensite-tkmath")
        ]
    );
    assert_eq!(runner.commands().len(), 3);
}

#[test]
fn metadata_runner_emits_a_platform_absolute_cargo_output_directory() {
    let runner = workspace_runner(&["martensite-tkmath"]);
    let workspace = crate::workspace::CargoWorkspace::load(&runner, Path::new("/repo")).unwrap();
    assert!(workspace.target_directory.is_absolute());
    assert_eq!(workspace.target_directory.file_name().unwrap(), "target");
    #[cfg(windows)]
    assert!(!Path::new("/repo/target").is_absolute());
}
