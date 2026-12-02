//! Splits one package's tests across PR jobs using `cargo-nextest`'s stable
//! hash partitioning so parts are disjoint and run every test once (#470).
//! Doctests run in part 0 via `cargo test --doc`.

use super::*;

/// One part of a package whose PR tests are split across several jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestPart {
    index: usize,
    count: usize,
}

impl TestPart {
    /// The planned part `index` of `package`, or `None` for an unsplit package.
    /// An index outside the planned parts fails, so a stale job cannot skip tests.
    ///
    /// ```ignore
    /// let part = TestPart::planned("martensite-vulkan", 1)?;
    /// ```
    pub fn planned(package: &str, index: usize) -> BuildResult<Option<Self>> {
        let count = crate::suite_weights::pr_parts(package);
        if index >= count {
            return Err(BuildError::Usage(format!(
                "test part {index} of {package}; expected an index below {count}"
            )));
        }
        Ok((count > 1).then_some(Self { index, count }))
    }

    fn partition_arg(&self) -> String {
        format!("hash:{}/{}", self.index + 1, self.count)
    }
}

impl CargoTasks<'_> {
    /// Runs `part` of the selected package's unit, integration and doc tests.
    /// A failed target does not stop the remaining targets of the part.
    ///
    /// ```ignore
    /// tasks.test_part(&selection, &target, part)?;
    /// ```
    pub fn test_part(
        &self,
        selection: &PackageSelection,
        target: &BuildTarget,
        part: TestPart,
    ) -> BuildResult<()> {
        let outcomes: Vec<_> = script_budget_profiles::groups(selection, self.runner, self.root)?
            .into_iter()
            .map(|group| self.run_group_part(&group.selection, target, group.optimization, part))
            .collect();
        outcomes.into_iter().collect()
    }

    fn run_group_part(
        &self,
        selection: &PackageSelection,
        target: &BuildTarget,
        optimization: script_budget_profiles::Optimization,
        part: TestPart,
    ) -> BuildResult<()> {
        let partitioned = self.test_spec(selection, target, optimization).args([
            "--partition",
            &part.partition_arg(),
            "--no-tests=pass",
        ]);
        let mut outcomes = vec![self.runner.run(&partitioned)];
        if part.index == 0
            && let Some(doc) = self.doc_test_spec(selection, target, optimization)
        {
            outcomes.push(self.runner.run(&doc));
        }
        outcomes.into_iter().collect()
    }
}

#[cfg(test)]
#[path = "test_part_tests.rs"]
mod tests;
