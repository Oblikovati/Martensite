//! Martensite recurring kernel benchmark suite (`cargo xtask bench`).
mod fixtures;
mod runner;
mod suites;

use std::path::PathBuf;
use std::process;

use fixtures::Fixtures;
use runner::{BenchConfig, BenchRunner, load_baseline, print_comparison, save_json, to_json};

struct CliArgs {
    config: BenchConfig,
    save: Option<PathBuf>,
    compare: Option<PathBuf>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut filter = None;
    let mut warmup = 2usize;
    let mut iters = 9usize;
    let mut json = false;
    let mut save = None;
    let mut compare = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--filter" => filter = Some(next_value(&mut args, "--filter")?),
            "--warmup" => warmup = parse_usize(&mut args, "--warmup")?,
            "--iters" => iters = parse_usize(&mut args, "--iters")?,
            "--json" => json = true,
            "--save" => save = Some(PathBuf::from(next_value(&mut args, "--save")?)),
            "--compare" => compare = Some(PathBuf::from(next_value(&mut args, "--compare")?)),
            "--help" | "-h" => {
                println!(
                    "Usage: martensite-bench [--filter SUBSTR] [--warmup N] [--iters N] [--json] [--save PATH] [--compare BASELINE.json]"
                );
                process::exit(0);
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(CliArgs {
        config: BenchConfig {
            filter,
            warmup,
            iters,
            json,
        },
        save,
        compare,
    })
}

fn next_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("missing value for `{flag}`"))
}

fn parse_usize(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<usize, String> {
    let raw = next_value(args, flag)?;
    raw.parse()
        .map_err(|_| format!("invalid integer `{raw}` for `{flag}`"))
}

fn main() {
    let cli = match parse_args() {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };
    let fixtures = Fixtures::build();
    let mut runner = BenchRunner::new(cli.config.clone());
    suites::run_all(&mut runner, &fixtures);

    if cli.config.json {
        print!("{}", to_json(runner.results()));
    }
    if let Some(path) = &cli.save
        && let Err(err) = save_json(path, runner.results())
    {
        eprintln!("error: failed to save {}: {err}", path.display());
        process::exit(1);
    }
    if let Some(path) = &cli.compare {
        match load_baseline(path) {
            Ok(baseline) => print_comparison(runner.results(), &baseline),
            Err(err) => {
                eprintln!("error: {err}");
                process::exit(1);
            }
        }
    }
}
