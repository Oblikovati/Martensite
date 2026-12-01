//! Benchmark suite registry across Martensite toolkits.
mod exchange;
mod foundation;
mod modeling;

use crate::fixtures::Fixtures;
use crate::runner::BenchRunner;

pub fn run_all(runner: &mut BenchRunner, fixtures: &Fixtures) {
    foundation::run(runner);
    modeling::run(runner, fixtures);
    exchange::run(runner, fixtures);
}
