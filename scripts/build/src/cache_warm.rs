//! The scheduled job that refreshes PR build caches on `main` (#472).
//!
//! GitHub lets a pull request restore caches saved on its own ref or on the
//! default branch, never another pull request's. PR test jobs therefore only
//! restore; this job compiles each long suite's tests on `main`, with the
//! exact PR test command, and the workflow saves the resulting store there.

use crate::cargo::{BuildTarget, CargoTasks, PackageSelection};
use crate::context::BuildContext;
use crate::error::{BuildError, BuildResult};
use crate::process::CommandSpec;

/// The run that asks for a refresh, as GitHub describes it to the job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WarmTrigger {
    /// `GITHUB_EVENT_NAME`: `schedule`, or `workflow_dispatch` when a person asks.
    pub event: String,
    /// `GITHUB_REPOSITORY`, e.g. `owner/name`.
    pub repository: String,
    /// `GITHUB_SHA`: the commit this run would compile.
    pub commit: String,
}

impl WarmTrigger {
    /// Reads the trigger through `lookup`, normally `std::env::var`.
    ///
    /// ```ignore
    /// let trigger = WarmTrigger::from_lookup(|key| std::env::var(key).ok());
    /// ```
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let read = |key: &str| lookup(key).unwrap_or_default();
        Self {
            event: read("GITHUB_EVENT_NAME"),
            repository: read("GITHUB_REPOSITORY"),
            commit: read("GITHUB_SHA"),
        }
    }
}

/// The `warm-needed` switch and the `warm-matrix` of packages to refresh.
///
/// ```ignore
/// write_outputs(&warm_plan_outputs(&context, &trigger)?, github_output)?;
/// ```
pub fn warm_plan_outputs(
    context: &BuildContext<'_>,
    trigger: &WarmTrigger,
) -> BuildResult<Vec<(&'static str, String)>> {
    let needed = !already_scheduled(context, trigger)?;
    let packages = crate::suite_weights::warm_packages();
    let matrix = serde_json::json!({"package": packages});
    Ok(vec![
        ("warm-needed", needed.to_string()),
        ("warm-matrix", matrix.to_string()),
    ])
}

/// Whether the previous scheduled run already had this commit, so a refresh would
/// compile the same sources again (#682). A failed run counts too: an unchanged
/// commit fails again each night. A manual dispatch is the way to retry.
fn already_scheduled(context: &BuildContext<'_>, trigger: &WarmTrigger) -> BuildResult<bool> {
    if trigger.event != "schedule" {
        return Ok(false);
    }
    let endpoint = format!(
        "repos/{}/actions/workflows/martensite.yml/runs?event=schedule&branch=main&status=completed&per_page=1",
        trigger.repository
    );
    let query =
        CommandSpec::new("gh", context.root()).args(["api", &endpoint, "--jq", PREVIOUS_COMMIT]);
    Ok(context.runner.capture(&query)?.trim() == trigger.commit)
}

/// Empty when no scheduled run has completed yet.
const PREVIOUS_COMMIT: &str = ".workflow_runs[0].head_sha // empty";

/// Compiles `package`'s tests as its PR job would, refusing other packages so
/// a stale matrix cannot spend the cache budget on an unplanned store.
///
/// ```ignore
/// warm_package(&context, "martensite-vulkan", &target)?;
/// ```
pub fn warm_package(
    context: &BuildContext<'_>,
    package: &str,
    target: &BuildTarget,
) -> BuildResult<()> {
    let planned = crate::suite_weights::warm_packages();
    if !planned.contains(&package) {
        return Err(BuildError::Usage(format!(
            "warm package {package:?}; expected one of {planned:?}"
        )));
    }
    let selection = PackageSelection::Packages(vec![package.to_owned()]);
    CargoTasks::new(context.runner, context.root()).build_tests(&selection, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::tests::context_at;
    use crate::fake_runner::RecordingRunner;
    use std::path::Path;

    /// Plans a run of `event` on commit `new` after a scheduled run on `previous`.
    fn plan_after(previous: &str, event: &str) -> (Vec<(&'static str, String)>, Vec<String>) {
        let trigger = WarmTrigger::from_lookup(|key| match key {
            "GITHUB_EVENT_NAME" => Some(event.into()),
            "GITHUB_REPOSITORY" => Some("owner/name".into()),
            "GITHUB_SHA" => Some("new".into()),
            _ => None,
        });
        let runner = RecordingRunner::default().with_stdout(&history_query(), previous);
        let outputs = warm_plan_outputs(&context_at(&runner, Path::new("/repo")), &trigger);
        let mut api_calls = runner.commands();
        api_calls.retain(|command| command.starts_with("gh "));
        (outputs.unwrap(), api_calls)
    }

    fn history_query() -> String {
        let endpoint = "repos/owner/name/actions/workflows/martensite.yml/runs?event=schedule&branch=main&status=completed&per_page=1";
        CommandSpec::new("gh", Path::new("/repo"))
            .args(["api", endpoint, "--jq", PREVIOUS_COMMIT])
            .display()
    }

    #[test]
    fn plan_lists_the_warm_packages_as_a_matrix() {
        let (outputs, _) = plan_after("old\n", "schedule");
        let matrix: serde_json::Value = serde_json::from_str(&outputs[1].1).unwrap();
        assert_eq!(outputs[1].0, "warm-matrix");
        assert_eq!(matrix["package"][0], "martensite-vulkan");
    }

    #[test]
    fn schedule_refreshes_only_a_commit_the_previous_schedule_did_not_have() {
        for (previous, needed) in [("new\n", "false"), ("old\n", "true"), ("", "true")] {
            let (outputs, commands) = plan_after(previous, "schedule");
            assert_eq!(outputs[0], ("warm-needed", needed.into()), "{previous:?}");
            assert_eq!(commands, [history_query()]);
        }
    }

    #[test]
    fn manual_refresh_compiles_an_unchanged_commit_without_reading_history() {
        let (outputs, commands) = plan_after("new\n", "workflow_dispatch");
        assert_eq!(outputs[0], ("warm-needed", "true".into()));
        assert!(commands.is_empty(), "{commands:?}");
    }

    #[test]
    fn unreadable_history_fails_the_plan() {
        let runner = RecordingRunner::default().with_exit_code(&history_query(), 1);
        let trigger = WarmTrigger {
            event: "schedule".into(),
            repository: "owner/name".into(),
            commit: "new".into(),
        };
        let context = context_at(&runner, Path::new("/repo"));
        assert!(warm_plan_outputs(&context, &trigger).is_err());
    }

    #[test]
    fn workflow_starts_the_cache_jobs_only_when_the_plan_needs_them() {
        let workflow =
            include_str!("../../../.github/workflows/martensite.yml").replace("\r\n", "\n");
        let job = |name: &str| workflow.split(&format!("\n  {name}:\n")).nth(1).unwrap();
        let plan = job("cache-plan").split("\n  cache-warm:\n").next().unwrap();
        for required in [
            "warm-needed: ${{ steps.warm.outputs.warm-needed }}",
            "actions: read",
            "GH_TOKEN: ${{ github.token }}",
        ] {
            assert!(plan.contains(required), "cache-plan lacks {required}");
        }
        let guard = "needs: cache-plan\n    if: needs.cache-plan.outputs.warm-needed == 'true'\n";
        assert!(job("cache-warm").trim_start().starts_with(guard));
    }

    #[test]
    fn warming_builds_planned_packages_and_refuses_others() {
        let runner = RecordingRunner::default();
        let context = context_at(&runner, Path::new("/repo"));
        let target = BuildTarget::Triple("x86_64-unknown-linux-gnu".into());
        warm_package(&context, "martensite-vulkan", &target).unwrap();
        let commands = runner.commands();
        let command = commands.last().unwrap();
        // nextest refuses the two flags together (#682).
        assert!(command.ends_with("--no-run"), "{command}");
        assert!(!command.contains("--no-fail-fast"), "{command}");
        let error = warm_package(&context, "martensite-tkmath", &target).unwrap_err();
        assert!(
            error.to_string().contains("\"martensite-tkmath\""),
            "{error}"
        );
    }
}
