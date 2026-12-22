# CI and release driver

Martensite has one CI workflow, `.github/workflows/martensite.yml`. The
workflow only prepares the runner: it checks out the code, installs the
toolchain pinned in `rust-toolchain.toml`, and moves release files between
jobs. Every decision and every check is in the Rust program in
`scripts/build` (package `martensite-build`). The `cargo xtask` alias in
`.cargo/config.toml` runs it.

Before you run the driver locally, install the development dependencies with
`install-linux.sh`, `install-macos.sh` or `install-windows.ps1` (see
[dev-environment-installers](../dev-environment-installers/README.md)).

This gives two properties:

- A contributor runs the same pipeline as CI, with the same command.
- The rules that select the pipeline (trigger, matrix, publish or not) are
  ordinary Rust code with unit tests, not YAML expressions.

## Commands

| Command | Who runs it | What it does |
| --- | --- | --- |
| `cargo xtask pr [--base origin/main]` | contributor, CI | PR validation of the current branch |
| `cargo xtask release --version X.Y.Z [--target T]` | contributor | Release rehearsal for one target; never publishes |
| `cargo xtask ci plan` | CI | Writes `mode`, `version`, `publish`, target `matrix`, `test-matrix` and `has-tests` to `GITHUB_OUTPUT` |
| `cargo xtask ci run --target T` | CI | Runs the planned pipeline for one matrix target |
| `cargo xtask ci run --target T --checks-only` | CI | Runs shared checks and release packaging, delegating tests to the matrix |
| `cargo xtask ci run --target T --checks-only --stage S` | CI | Runs one PR check stage: `lint`, `clippy` or `build` |
| `cargo xtask ci test --package P --target T` | CI | Revalidates affected-package membership and runs all tests for that package |
| `cargo xtask ci test --package P --part K --target T` | CI | Runs part `K` of a package whose PR tests are split across jobs |
| `cargo xtask ci test --shard N --target T` | CI | Recomputes a release shard and runs all selected package suites on that target |
| `cargo xtask ci gate --checks success --tests success --has-tests` | CI | Requires successful shared checks and package tests |
| `cargo xtask ci publish --dist DIR` | CI | Checks every asset against its checksum and creates the GitHub release |

`ci run` reads the trigger again instead of getting the mode from the plan job.
The trigger is the same in both jobs, so the plan is the same.

For PRs, the planner emits one job per affected package, or several jobs for
a package whose suite would otherwise bound the run (#470). Jobs are listed
longest first by the measured minutes in `scripts/build/src/suite_weights.rs`,
and no job limit applies, so the longest suites start first (#469). They run
alongside the shared checks, which PRs split into three parallel jobs (#473):
`lint` (changed-file whitespace and formatting, the source unsafe ratchet and
the compiler unsafe inventory), `clippy`, and `build` (every target of the
affected packages). Each job computes the same affected set; the aggregate
check requires all three. Release checks keep one job per platform, because
packaging needs the complete sequential pipeline.

A split package's parts build the same test targets. Each part lists every
libtest target, assigns each test by a fixed FNV-1a hash of its target and name,
and runs its share with `--exact` filters, so the parts are disjoint and
together run every test once. A target that cannot be listed, such as a custom
harness, runs whole in one part; doctests run in part 0. A part index outside
the planned count fails instead of running nothing.

Each test job runs unit, integration and documentation tests with
`--no-fail-fast`; a failed job does not cancel the others. The existing
`pr (x86_64-unknown-linux-gnu)` check aggregates their results. Documentation-only
changes produce no package jobs; only that empty selection permits skipped tests.
If the formatting check fails, run `rustfmt -- <file>` for each checked path
listed in its error, replacing `<file>` with the path quoted for your shell.
The list uses Rust string notation to show spaces, quotes and control characters;
it is not a shell command. `cargo fmt --all` can miss sources reached through
`include!`, so it may leave the same failure unchanged (#122).

Local `cargo xtask pr` still runs all stages sequentially. Release pipelines
compute package scope since the previous release and run the selected suites
on each release target. CI partitions that selection into up to four shards
per platform. Each package appears once per platform. Packages are assigned
longest measured suite first
to the least-loaded shard (#474); a platform that cannot run a suite never
receives it. The shard count bounds repeated dependency compilation across runners.
The shared checks and packaging run alongside tests. A required `release` result
checks both matrices before publication. Local `cargo xtask release` and `ci run`
without `--checks-only` retain the complete sequential pipeline.

The driver selects the level-1 dev/test profile for script-budget packages,
matching package CI. Existing per-package Cargo overrides remain in force. Local mixed selections run those
packages in a separate Cargo command and keep every other package on its
existing ambient profile. Each selected package runs once; workspace exclusions
apply before profile grouping. A failed group does not skip later groups.
The release matrix retains its existing level-1 setting for the whole shard.
See [script-budget profiles](script-budget-profiles.md) for the policy and
Bug #447's measurements.

When process-policy is selected, the shared test command explicitly enables
`martensite-process-policy/case-runner`. This preserves the unit tests that a
combined toolkit invocation enabled through dependency feature unification.
Host-math and optional external integration features remain disabled.

Each package job, and each part of a split package, compiles its own
dependencies, so splitting raises total runner minutes while it lowers elapsed time. Compare job compilation time, elapsed
workflow time and summed runner time before claiming a cost improvement.
The [timing investigation](parallel-tests.md) records the baseline and remaining
slow cases (#250).

## Triggers

| Trigger | Pipeline | Targets | Publishes |
| --- | --- | --- | --- |
| `pull_request` | PR validation against `origin/<base branch>` | primary | no |
| push of a `v*` tag | release of the tag's version | all | yes |
| `workflow_dispatch`, mode `pr` | PR validation against `origin/main` | primary | no |
| `workflow_dispatch`, mode `release` | release rehearsal of the `version` input | all | no |
| `schedule` (daily), or `workflow_dispatch` mode `cache` on `main` | PR build-cache refresh | primary | no |

The cache refresh skips `ci plan` and every validation job. A scheduled refresh
compiles nothing when `main` is still on the commit of the previous scheduled
run, even if that run failed (#682). To retry a failed refresh, or to rebuild
caches that GitHub evicted after a week without use, dispatch mode `cache` on
`main`; a dispatch always compiles. Any other trigger
fails in `ci plan` and names the trigger. Use the dispatch
release mode to run the full matrix on a release candidate before you push the
tag.

The release targets are in `scripts/build/src/targets.rs`. Each one builds on a
native runner for the target platform.

- `x86_64-unknown-linux-gnu` on `ubuntu-24.04` (primary)
- `aarch64-apple-darwin` on `macos-latest`
- `x86_64-pc-windows-msvc` on `windows-2025`

The [GitHub runner reference] assigns `macos-latest` to ARM64. The release
publishes platform-independent Rust source crates from the primary target.
If native binaries are added, the packager keeps the targets separate. A
universal Mach-O binary would require a combine-and-verify step.

[GitHub runner reference]: https://docs.github.com/en/actions/reference/runners/github-hosted-runners

## PR validation

1. Find the merge base of `HEAD` and the base branch. The change set is every
   file that differs between the merge base and the working tree, plus
   untracked files. A local run checks what the pushed PR will contain.
2. Check whitespace (`git diff --check`) and `rustfmt --check` on the changed
   files only. Both checks run before the step fails, so one run shows all
   problems.
3. For changes to crate Rust sources, the build driver, safe-toolkit evidence,
   Cargo manifests or lockfile, the pinned toolchain, `.cargo/`, or the workflow,
   collect expanded unsafe diagnostics and compare the host-target baseline.
   This runs even when no package is affected, including baseline-only changes.
4. Find the affected packages: the package that owns each changed file (the
   longest package directory that contains it), plus every workspace package
   that depends on an affected package. Manifest version bookkeeping does not
   select unchanged packages. Lockfile changes follow exact package identities
   and changed workspace dependency edges; package-specific optimization changes
   follow their dependency consumers. Global build configuration, toolchain or
   `.cargo/` changes affect the whole workspace. Formatting and lint settings do
   not select behavioral suites. A change that affects no package stops here
   after any required inventory check.
5. Run clippy with `-D warnings`, a build of all targets, and the tests for
   the affected packages.

Whitespace checks retain Git diagnostics and fail on unreadable inputs or
unexpected results. Untracked regular-file symlinks use Git's link semantics;
directory symlinks that Git cannot compare are rejected with the command and
diagnostic. The check never changes a symlink or its target ([#75]).

[#75]: https://github.com/Oblikovati/Martensite/issues/75

Frozen fixture paths use byte-preserving Git attributes so automatic line-ending
conversion cannot alter embedded inputs or expected answers. A real checkout
regression exercises this policy with `core.autocrlf=true` ([#197]).

[#197]: https://github.com/Oblikovati/Martensite/issues/197

## Release pipeline

1. Semver gate:
   - The tag is `vMAJOR.MINOR.PATCH[-PRERELEASE]`, without build metadata.
   - Each package is compared with the previous final release. Changed package
     source needs a newer version; unchanged source must keep its version.
     Own-version and local dependency requirement edits are bookkeeping, so they
     cannot justify a version bump by themselves (#256).
   - `CHANGELOG.md` has a `## [X.Y.Z]` section with at least one heading.
   - The bump from the previous final release (the highest earlier final GitHub release
     with a valid version tag) is at least what the headings require:
     `Fixed`/`Security` need a patch, `Added`/`Changed`/`Deprecated` need a
     minor, and `Removed` or a `BREAKING` marker needs a major. Before 1.0.0
     every level moves down one, as cargo's compatibility rules expect: an
     additive change (`Added`, `Deprecated`, a non-breaking `Changed`) needs
     only a patch bump, and a breaking change (`Removed` or a `BREAKING`
     marker) needs a minor bump. The first release has no baseline, so only
     the section is checked.
2. `cargo fmt --package <name> --check` for each package and workspace clippy, then the changed and affected
   package suites, including doctests, since the previous release. Tests include
   transitive dependents, without selecting base dependencies merely because
   they need compiling. Lockfile changes select consumers of changed external
   dependencies; package-specific optimization changes select their consumers;
   global build settings select all packages. The four supported targets remain
   mandatory. The first release tests the whole workspace.
3. Release build of the releasable packages. The driver reads cargo's JSON
   messages to find executables and native libraries (`cdylib`, `staticlib`,
   `dylib`).
4. Packaging into `target/dist/v<version>/`:
   - `martensite-<version>-<target>.tar.gz` with `bin/`, `lib/`,
     `LICENSE-APACHE`, `README.md` and `CHANGELOG.md`. The archive is
     reproducible: entries are sorted, and owners, timestamps and modes are
     fixed. A target without executables or native libraries gets no
     archive.
   - On the primary target only: changed-source and never-published `.crate`
     identities, named with each package's own version (#283). Complete paginated
     GitHub release and asset history establishes publication; a Git tag alone
     does not. Already-published identities reuse their verified immutable bytes.
     The schema-2 catalog records each publication reason, archive digest and
     historical origins separately from affected tests. Incomplete history,
     missing assets or inconsistent receipts stop the release. Cargo verifies all workspace
     source packages together so unchanged dependencies remain available in the
     local overlay registry. Cargo builds each package from its
     packaged sources to verify it. A kernel crate that depends on another
     unreleased kernel crate resolves it through cargo's local overlay
     registry, which cargo uses only for publishable packages, so kernel
     crates must not set `publish = false`. Each `.crate` must contain
     `LICENSE-GPL`, which cargo copies from the workspace `license-file`; the
     release stops when a crate does not set `license-file.workspace = true`.
     Test dependencies also declare versions. Keep them acyclic: a reciprocal
     development dependency can pass local tests but cannot be ordered for the
     temporary package registry (#241).
   - The primary target also ships a [production-library SDK bundle](../source-workspace-bundle/README.md)
     with the committed source workspace and vendored locked dependencies.
     It verifies the extracted libraries and an external consumer with private
     Cargo caches and offline dependency resolution. Dataset contents remain
     separately provisioned for the supported-platform test matrix.
   - Schema-2 `martensite-<version>-packages.json` on the primary target records every
     package version, which source packages this release ships, the previous
     release baseline, and the selected test suites. It names the verified SDK
     bundle as the source-consumption route and separately records dependency
     requirement checks from exact checksum-verified individual archives.
     Incompatible individual archives are reported explicitly; regenerating a
     local manifest never substitutes for inspecting the published bytes.
   - A `<file>.sha256` file in `sha256sum` format next to each asset.
5. Collect expanded unsafe diagnostics for the selected target and compare its
   compiler baseline. Collection cleans only its dedicated build cache and
   retains workspace and dependency diagnostics separately. CI uploads the
   report and raw compiler streams, including fresh evidence from failed checks.

The publish job requires the aggregate release result to pass. Failed, cancelled
or unexpectedly skipped tests block it. It downloads the files from all targets, checks every asset
against its `.sha256`, and runs `gh release create v<version> --verify-tag`.
The release notes are the version's `CHANGELOG.md` section. Pre-release
versions are marked as pre-releases.

## Known limits

- The shared target setup installs Rust and the FreeType test dependency on macOS and Windows. The kernel crates also need
  Tcl/Tk, FreeType, fontconfig and Vulkan. When the first kernel crate lands,
  the workflow's setup step must run the matching installer
  (`install-linux.sh --no-cargo-tools` and so on) on each runner.
- `cargo deny` and `cargo audit` are not in the driver yet.
- Only PR test jobs use a build cache (#472). GitHub lets a pull request
  restore caches saved on its own ref or on `main`, never another pull
  request's. The scheduled refresh therefore compiles each package listed by
  `cargo xtask ci warm-plan` (suites of five or more measured minutes) with the
  exact PR test command (`cargo xtask ci warm`) and saves its kache store on
  `main` under `kache-<package>-<lockfile hash>-<run id>`. PR jobs restore the
  newest store by key prefix through `.github/actions/restore-build-cache` and
  never save, so the stores stay within the 10 GB repository budget. Release,
  thread-sanitizer and compiler-inventory builds compile from scratch, because
  a cache hit does not replay every diagnostic.
- The workspace member list is `["scripts/build"]` until the first kernel
  crate lands. Then add `"crates/*"` (cargo rejects a glob that matches no
  directory).

Source SDK packaging serializes native filesystem components as slash-separated
archive members. Extraction validates the original member spelling before native
path reconstruction; backslashes, drive names and traversal remain rejected (#290).

### Affected ThreadSanitizer controls (#410)

The planner selects Linux ThreadSanitizer controls from the same immutable PR
base or previous-release scope as package tests. Manual PR runs resolve their
comparison commit once in the planner and pass that SHA to every validation job;
a later update to `main` cannot change the selection. Each control belongs to its
owning toolkit; dependency changes select affected consumers. Changes to the
sanitizer runner, startup fixture, scope calculation or CI workflow select all
controls. Documentation and unrelated driver changes do not select controls.

An empty selection skips the sanitizer job. The aggregate accepts that skip only
when the planner succeeded and selected no controls. Every nonempty selection
runs the pinned nightly startup check before its controls; runtime startup
failures, race reports, cancelled jobs and unexpected skips fail validation.
The runner recomputes scope using the planner's release-history pin.

The `document-transactions` control runs tklcaf’s internal sparse-transaction
lease and race controls when that toolkit is affected (#489).

The `shared-context` control runs tkbo's context-task, cache and serial-versus-parallel
self-check tests, where workers share one intersection context (#496).

An explicit local `cargo xtask ci thread-sanitizer` invocation runs all controls.
Hosted CI requires a valid trigger and recomputes its affected selection.

## Reusing a release rehearsal

A tag push looks for a successful manual release rehearsal on the same commit
and in this repository's `martensite.yml` workflow (#275). The rehearsal's final
job records its version, commit, run attempt and distribution artifact IDs and
SHA-256 digests. It also records the baseline tag and commit, publication-history
fingerprint, changed packages, exact selected test suites and sanitizer control IDs.
Reuse requires those inputs to match the tag run, even when a changed scope has the same number
of test shards. Old rehearsals without this receipt take the normal validation
path. PR validation never qualifies, and a manual run never publishes.

The tag run derives the required check and test jobs from its current release
plan, then checks their results in the recorded attempt. It requires every
platform check, selected test shard and release aggregate. The sanitizer job is
required when the plan selects ownership controls. When the plan selects ARM64
renderer admission, that job is required too. A partial retry
whose current attempt lacks a required job does not qualify.

If evidence qualifies, the tag run skips rebuilding and retesting. Its verify
job checks the evidence again, downloads artifacts by their immutable IDs,
verifies the GitHub ZIP digests, and checks each payload's checksum companion.
Only then does the existing publisher receive those files. A changed receipt,
expired artifact, missing job or mismatched version stops reuse. If discovery
finds no qualifying run, normal validation runs. If selected evidence changes
before the verify job restores it, verification fails and publication stops. The verifier
reads flat ZIP entries through Python's standard library on Ubuntu, with a
1 GiB compressed and expanded limit per artifact; it never extracts archive paths.
No release tag or package version is created by this process.

## Shared Vulkan control ownership (#471)

The `martensite-vulkan` integration target `support_units` owns the unit
controls for shared viewer/session helpers, native example fixtures and
regular-grid construction. Other regression hosts include the same helper
implementation with those control-module declarations disabled. Their distinct
native regression cases and worker CPU/stream policies remain in each host.

Shared modules declare control modules through `support_unit_tests!`. The
owner expands the declarations, and ordinary hosts use the empty declaration
macro from `tests/support/support_unit_tests_elsewhere.rs`. Assertion bodies
remain in ordinary Rust sibling files. This preserves their module paths,
including the exact identities used by checkpoint worker dispatch. The owner
also includes the regular-grid controls formerly registered by
`regular_surface_tessellation_cpu`.

The library's private `hatch_surface` module already uses the canonical
`tests/support/hatch_scene.rs` fixture. Its controls now run through that same
source in the owner, against the compiled renderer library. Native backend
regressions stay in the library harness; only the nested example window's
channel-mask control moves to `support_units`. No renderer implementation is
copied into the owner.

Ownership validation compares native libtest `--list` inventories before and
after the change. Every distinct shared control must have one owner, every
host-specific regression must remain, and transferred regular-grid controls
must appear in `support_units`. Repeat the comparison for diagnostic features
and supported platforms; a default Linux inventory cannot establish those
configurations. Keep temporary-root uniqueness, process leases and state
restoration checks when controls share a harness.

The Linux default-feature `--list` inventory of existing gate executables on
2026-11-20 listed 240 common controls in 116 helper-bearing targets: 27,840
registrations, or 27,600 beyond one registration per control. The same inventory
listed 126 integration targets and 1,752 library tests. The Linux timing target uses
`cfg(all(target_os = "linux", not(debug_assertions)))` and listed no cases with
debug assertions enabled. Each candidate needs its own inventory;
source-level preservation alone cannot prove that every control is reachable.

An earlier partial gate-log snapshot showed 239 fully captured common control
names in each of 99 completed hosts. Interleaved output hid one name from the
simple status-line parser. Neither those counts nor whole-host elapsed times
measure the controls' individual cost. Compile time, executable size, test wall
time and peak RSS need separate before/after measurements. Shared helper source
is still parsed and type-checked in each including target.

The package's test targets come from Cargo metadata; the owner needs no
hard-coded target-name classifier. Compiler-inventory rows include target
names, so a changed target inventory needs a fresh reviewed capture. An old
worktree's compiler-baseline edits are not evidence for a new candidate.

The fresh Linux compiler capture adds two `support_units` attribution rows:
11 emitted unsafe-block spans from `examples/support/native_window.rs` and one
from `tests/support/dataset_shape.rs`. These existing implementations and their
unsafe attributes are unchanged. The owner reaches channel-mask and dataset
parsing controls; the real environment-setter callers remain unchanged. Their
existing policy and safety gap is tracked by [#573](https://github.com/Oblikovati/Martensite/issues/573),
related to #95. This attribution review grants no new unsafe allowance.
