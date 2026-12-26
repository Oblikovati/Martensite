//! Case files in `tests/*.rs` need an executable, a library test registration, or
//! a `[[test]]` target. Cargo's `autotests = false` skips unregistered files.
use std::collections::BTreeSet;
use std::path::Path;

fn case_files(tests: &Path) -> BTreeSet<String> {
    let entries = std::fs::read_dir(tests).expect("tests directory is readable");
    entries
        .map(|entry| entry.expect("tests directory entry").file_name())
        .filter_map(|name| name.into_string().ok())
        .filter(|name| name.ends_with(".rs") && name != "toolkit.rs")
        .collect()
}

fn suite_listed_files(tests: &Path) -> BTreeSet<String> {
    let entries = std::fs::read_dir(tests.join("suites")).expect("suites directory is readable");
    let mut listed = BTreeSet::new();
    for entry in entries {
        let text = std::fs::read_to_string(entry.expect("suite entry").path()).expect("suite file");
        listed.extend(quoted_after(&text, "#[path = \"../"));
    }
    listed
}

fn library_listed_files(root: &Path) -> BTreeSet<String> {
    let source = root.join("src");
    let library = std::fs::read_to_string(source.join("lib.rs")).expect("library root");
    let indices = library
        .lines()
        .zip(library.lines().skip(1))
        .filter(|(attribute, _)| attribute.trim() == "#[cfg(test)]")
        .filter_map(|(_, include)| include.trim().strip_prefix("include!(\""))
        .filter_map(|include| include.strip_suffix("\");"));
    let mut cases = BTreeSet::new();
    for index in indices {
        let index = std::fs::read_to_string(source.join(index)).expect("library test index");
        cases.extend(quoted_after(&index, "#[path = \"../../tests/"));
    }
    cases
}

fn separate_target_files(manifest: &str) -> BTreeSet<String> {
    quoted_after(manifest, "path = \"tests/").collect()
}

fn quoted_after<'a>(text: &'a str, prefix: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines()
        .filter_map(move |line| line.trim().strip_prefix(prefix))
        .filter_map(|rest| rest.split('"').next())
        .filter(|path| !path.contains('/'))
        .map(str::to_owned)
}

#[test]
fn every_case_file_belongs_to_a_test_target() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("crate manifest");
    let mut covered = suite_listed_files(&root.join("tests"));
    covered.extend(separate_target_files(&manifest));
    covered.extend(library_listed_files(root));
    let missing: Vec<String> = case_files(&root.join("tests"))
        .difference(&covered)
        .cloned()
        .collect();
    assert!(
        missing.is_empty(),
        "case files {missing:?}: expected each in a suite, a library test index, or a [[test]] target"
    );
}

#[test]
fn process_global_state_cases_stay_isolated_from_toolkit_suites() {
    // Regression guard for #706: tests that observe or mutate process-wide state
    // (common allocator handle counts, umask, failure stack length, default messenger
    // printers, resource settings, allocation callbacks) race with unrelated tests
    // when folded into `tests/toolkit.rs` under `cargo test`.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("crate manifest");
    let suites = suite_listed_files(&root.join("tests"));
    let separate = separate_target_files(&manifest);
    let required_isolated = [
        "aliased_array_exception_stacks.rs",
        "message_defaults_behavior.rs",
        "message_messenger.rs",
        "messenger_report_case_log.rs",
        "mmgr_opt_callback_unwind.rs",
        "mmgr_opt_initialize.rs",
        "ordered_borrowed_clear.rs",
        "ordered_copy_lifetimes.rs",
        "osd_umask_api_behavior.rs",
        "packed_map_iterator_errors.rs",
        "resource_api_behavior.rs",
        "standard_runtime_stack_api_behavior.rs",
        "standard_services_api_behavior.rs",
    ];
    for file in required_isolated {
        assert!(
            separate.contains(file),
            "process-global test {file}: expected a standalone [[test]] target in Cargo.toml"
        );
        assert!(
            !suites.contains(file),
            "process-global test {file}: must not be registered inside tests/suites/"
        );
    }
}
