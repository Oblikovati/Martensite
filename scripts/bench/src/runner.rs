//! Benchmark execution, JSON persistence, and baseline comparison.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

/// Timing summary of one benchmark case in milliseconds.
#[derive(Clone, Debug)]
pub struct BenchResult {
    pub name: String,
    pub median_ms: f64,
    pub min_ms: f64,
}

/// Configuration shared across all benchmark cases in one invocation.
#[derive(Clone, Debug)]
pub struct BenchConfig {
    pub filter: Option<String>,
    pub warmup: usize,
    pub iters: usize,
    pub json: bool,
}

/// Collects and runs matching benchmark cases.
pub struct BenchRunner {
    config: BenchConfig,
    results: Vec<BenchResult>,
}

impl BenchRunner {
    pub fn new(config: BenchConfig) -> Self {
        Self {
            config,
            results: Vec::new(),
        }
    }

    pub fn run<F: FnMut()>(&mut self, name: &str, mut body: F) {
        if let Some(filter) = &self.config.filter
            && !name.contains(filter.as_str())
        {
            return;
        }
        for _ in 0..self.config.warmup {
            body();
        }
        let mut samples = Vec::with_capacity(self.config.iters.max(1));
        for _ in 0..self.config.iters.max(1) {
            let started = Instant::now();
            body();
            samples.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(f64::total_cmp);
        let result = BenchResult {
            name: name.to_owned(),
            median_ms: samples[samples.len() / 2],
            min_ms: samples[0],
        };
        if !self.config.json {
            println!(
                "{:<48} median={:8.3} ms  min={:8.3} ms",
                result.name, result.median_ms, result.min_ms
            );
        }
        self.results.push(result);
    }

    pub fn results(&self) -> &[BenchResult] {
        &self.results
    }
}

/// Serializes results as a compact JSON array without extra dependencies.
pub fn to_json(results: &[BenchResult]) -> String {
    let mut out = String::from("[\n");
    for (index, item) in results.iter().enumerate() {
        let comma = if index + 1 < results.len() { "," } else { "" };
        let escaped = item.name.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!(
            "  {{\"name\": \"{escaped}\", \"median_ms\": {:.6}, \"min_ms\": {:.6}}}{comma}\n",
            item.median_ms, item.min_ms
        ));
    }
    out.push_str("]\n");
    out
}

/// Writes results to `path` as JSON.
pub fn save_json(path: &Path, results: &[BenchResult]) -> std::io::Result<()> {
    fs::write(path, to_json(results))
}

/// Parses a baseline JSON file written by [`save_json`].
pub fn load_baseline(path: &Path) -> Result<BTreeMap<String, f64>, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read baseline {}: {err}", path.display()))?;
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let Some(name) = extract_str_field(line, "\"name\": \"") else {
            continue;
        };
        let Some(median) = extract_num_field(line, "\"median_ms\": ") else {
            continue;
        };
        map.insert(name, median);
    }
    Ok(map)
}

/// Prints a side-by-side comparison table against a saved baseline.
pub fn print_comparison(results: &[BenchResult], baseline: &BTreeMap<String, f64>) {
    println!(
        "\n{:<48} {:>10} {:>10} {:>10}",
        "Benchmark", "Base (ms)", "Now (ms)", "Speedup"
    );
    println!("{}", "-".repeat(82));
    let (mut total_base, mut total_now) = (0.0, 0.0);
    for item in results {
        let Some(&base) = baseline.get(&item.name) else {
            continue;
        };
        total_base += base;
        total_now += item.median_ms;
        let speedup = base / item.median_ms.max(1e-9);
        println!(
            "{:<48} {:>10.3} {:>10.3} {:>9.2}x",
            item.name, base, item.median_ms, speedup
        );
    }
    if total_base > 0.0 && total_now > 0.0 {
        println!("{}", "-".repeat(82));
        println!(
            "{:<48} {:>10.3} {:>10.3} {:>9.2}x",
            "TOTAL (matched cases)",
            total_base,
            total_now,
            total_base / total_now
        );
    }
}

fn extract_str_field(line: &str, prefix: &str) -> Option<String> {
    let rest = line.split_once(prefix)?.1;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn extract_num_field(line: &str, prefix: &str) -> Option<f64> {
    let rest = line.split_once(prefix)?.1;
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    rest[..end].trim().parse().ok()
}
