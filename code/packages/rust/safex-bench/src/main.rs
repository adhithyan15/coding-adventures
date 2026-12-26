//! The program: it makes the real clock, reads the candidate file that
//! `tools/extract.py` wrote, asks the machine what it is, and writes results.

use safex_bench::clock::{Clock, Sampling};
use safex_bench::{h1, h2, h4, report};
use serde_json::{json, Value};
use std::process::{Command, ExitCode};
use std::time::Instant;

const USAGE: &str = "usage:
  safex-bench run (--smoke | --full) --candidates FILE --out DIR [--only h1,h2,h4]
  safex-bench report RESULTS.json";

struct Monotonic(Instant);

impl Clock for Monotonic {
    fn now_ns(&mut self) -> u64 {
        u64::try_from(self.0.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

struct Plan {
    h1: h1::Config,
    h2: h2::Config,
    /// Corpus patterns per ecosystem for H2; `usize::MAX` is all of them.
    h2_patterns: usize,
}

fn plan(full: bool) -> Plan {
    let sampling = if full {
        Sampling {
            samples: 30,
            min_sample_ns: 100_000_000,
        }
    } else {
        Sampling {
            samples: 7,
            min_sample_ns: 2_000_000,
        }
    };
    Plan {
        h1: h1::Config {
            sampling,
            haystack_bytes: if full { 1 << 20 } else { 16 << 10 },
            iteration_sizes: if full {
                vec![1_000, 2_000, 4_000, 8_000, 16_000]
            } else {
                vec![500, 1_000, 2_000]
            },
            corpus_patterns: if full { 200 } else { 5 },
        },
        h2: h2::Config {
            families: if full { 48 } else { 16 },
            short: if full { 2_000 } else { 1_000 },
            floor_ns: 500_000,
            // PCRE2's limits do not bound a whole search (see `pcre2.rs`).
            deadline_ns: if full { 10_000_000_000 } else { 2_000_000_000 },
        },
        h2_patterns: if full { usize::MAX } else { 60 },
    }
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn machine() -> Value {
    json!({
        "cpu": output("sysctl", &["-n", "machdep.cpu.brand_string"])
            .or_else(|| output("uname", &["-p"])),
        "cores": std::thread::available_parallelism().map(usize::from).ok(),
        "os": output("uname", &["-srm"]),
        "rustc": output("rustc", &["-V"]),
        "uptime_and_load_at_start": output("uptime", &[]),
        "profile": if cfg!(debug_assertions) { "debug (timings are meaningless)" } else { "release" },
        "engines": {
            "pcre2": cfg!(feature = "pcre2"),
            "re2": cfg!(feature = "re2"),
        },
    })
}

/// One JSON object per line: `{"set": ..., "pattern": ...}`.
fn candidates(path: &str) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    text.lines()
        .map(|line| {
            let v: Value = serde_json::from_str(line).map_err(|e| format!("{path}: {e}"))?;
            match (v["set"].as_str(), v["pattern"].as_str()) {
                (Some(set), Some(pattern)) => Ok((set.to_owned(), pattern.to_owned())),
                _ => Err(format!("{path}: a line lacks set or pattern")),
            }
        })
        .collect()
}

#[cfg(feature = "pcre2")]
fn pcre2_factory() -> Option<Box<h2::Factory<'static>>> {
    Some(Box::new(|pattern: &str| {
        let engine = safex_bench::pcre2::Pcre2::new(pattern, 10_000_000).ok()?;
        Some(Box::new(engine) as Box<dyn h2::Backtracker>)
    }))
}

#[cfg(not(feature = "pcre2"))]
fn pcre2_factory() -> Option<Box<h2::Factory<'static>>> {
    None
}

fn run(args: &[String]) -> Result<bool, String> {
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };
    let full = match (
        args.iter().any(|a| a == "--full"),
        args.iter().any(|a| a == "--smoke"),
    ) {
        (true, false) => true,
        (false, true) => false,
        _ => return Err(USAGE.to_owned()),
    };
    let input = value("--candidates").ok_or(USAGE)?;
    let out = value("--out").ok_or(USAGE)?;
    let only = value("--only").map_or("h1,h2,h4", String::as_str);
    let wanted = |key: &str| only.split(',').any(|o| o == key);

    let plan = plan(full);
    let all = candidates(input)?;
    let mut clock = Monotonic(Instant::now());
    let mut results = serde_json::Map::new();
    results.insert("mode".into(), json!(if full { "full" } else { "smoke" }));
    results.insert("machine".into(), machine());
    let mut ok = true;

    if wanted("h1") {
        eprintln!("H1 ...");
        let corpus: Vec<String> = all
            .iter()
            .filter(|c| c.0 == "fse18-pypi")
            .map(|c| c.1.clone())
            .collect();
        let value = h1::run(&mut clock, &plan.h1, &corpus);
        ok &= value["failures"].as_array().is_some_and(Vec::is_empty)
            && value["corpus"]["failures"]
                .as_array()
                .is_some_and(Vec::is_empty)
            && value["iteration"]["failed"].is_null();
        results.insert("h1".into(), value);
    }
    if wanted("h2") {
        eprintln!("H2 ...");
        let mut corpus = Vec::new();
        for (set, ecosystem) in [
            ("fse18-npm", h2::Ecosystem::Npm),
            ("fse18-pypi", h2::Ecosystem::Pypi),
        ] {
            corpus.extend(
                all.iter()
                    .filter(|c| c.0 == set)
                    .take(plan.h2_patterns)
                    .map(|c| (ecosystem, c.1.clone())),
            );
        }
        let factory = pcre2_factory();
        let value = h2::run(&mut clock, plan.h2, &corpus, factory.as_deref());
        ok &= value["bound"]["violations"] == 0
            && (value["backtracker"].is_null()
                || value["backtracker"]["controls"]["passed"] == true);
        results.insert("h2".into(), value);
    }
    if wanted("h4") {
        eprintln!("H4 ...");
        results.insert("h4".into(), h4::run(&all));
    }

    let results = Value::Object(results);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?;
    std::fs::write(format!("{out}/results.json"), json).map_err(|e| e.to_string())?;
    std::fs::write(format!("{out}/report.md"), report::markdown(&results))
        .map_err(|e| e.to_string())?;
    eprintln!("wrote {out}/results.json and {out}/report.md");
    Ok(ok)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        Some("run") => run(&args[1..]),
        Some("report") => args
            .get(1)
            .ok_or_else(|| USAGE.to_owned())
            .and_then(|path| {
                let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
                let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                print!("{}", report::markdown(&value));
                Ok(true)
            }),
        _ => Err(USAGE.to_owned()),
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("a sanity control failed: see the report");
            ExitCode::FAILURE
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}
