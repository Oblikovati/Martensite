//! Disjoint, complete PR test parts via `cargo-nextest` hash partitioning (#470).
use super::*;
use crate::fake_runner::RecordingRunner;

const BASE: &str = "cargo nextest run --locked --package martensite-sample --no-fail-fast";
const DOC: &str = "cargo test --locked --package martensite-sample --doc --no-fail-fast";

fn run_part(runner: &RecordingRunner, index: usize, count: usize) {
    let tasks = CargoTasks::new(runner, Path::new("/repo"));
    let selection = PackageSelection::Packages(vec!["martensite-sample".into()]);
    let part = TestPart { index, count };
    tasks
        .test_part(&selection, &BuildTarget::Host, part)
        .unwrap();
}

#[test]
fn parts_partition_via_nextest_and_run_doctests_only_in_part_zero() {
    for index in 0..3 {
        let runner = RecordingRunner::default();
        run_part(&runner, index, 3);
        let partition = format!("{BASE} --partition hash:{}/3 --no-tests=pass", index + 1);
        if index == 0 {
            assert_eq!(runner.commands(), [partition, DOC.to_owned()]);
        } else {
            assert_eq!(runner.commands(), [partition]);
        }
    }
}

#[test]
fn build_driver_only_part_skips_doctests() {
    let runner = RecordingRunner::default();
    let tasks = CargoTasks::new(&runner, Path::new("/repo"));
    let selection = PackageSelection::Packages(vec!["martensite-build".into()]);
    tasks
        .test_part(
            &selection,
            &BuildTarget::Host,
            TestPart { index: 0, count: 2 },
        )
        .unwrap();
    assert_eq!(
        runner.commands(),
        [
            "cargo nextest run --locked --package martensite-build --no-fail-fast --partition hash:1/2 --no-tests=pass"
        ]
    );
}

#[test]
fn planned_rejects_out_of_range_part_indices() {
    assert!(TestPart::planned("martensite-tkmath", 0).unwrap().is_none());
    assert!(TestPart::planned("martensite-tkmath", 1).is_err());
    let part = TestPart::planned("martensite-vulkan", 1).unwrap().unwrap();
    assert_eq!(part.index, 1);
    assert!(part.count > 1);
}

#[test]
fn part_zero_still_runs_doctests_when_nextest_fails() {
    let partition = format!("{BASE} --partition hash:1/2 --no-tests=pass");
    let runner = RecordingRunner::default().with_exit_code(&partition, 1);
    let tasks = CargoTasks::new(&runner, Path::new("/repo"));
    let selection = PackageSelection::Packages(vec!["martensite-sample".into()]);
    let result = tasks.test_part(
        &selection,
        &BuildTarget::Host,
        TestPart { index: 0, count: 2 },
    );
    assert!(result.is_err());
    assert_eq!(runner.commands(), [partition, DOC.to_owned()]);
}
