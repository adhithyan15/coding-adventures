//! # The four commands
//!
//! ```text
//! gen --out DIR                          write every file Yosys reads (and the mutants)
//! record --work DIR [--results DIR]      turn the script's outcomes into results/*.json
//! check [--results DIR]                  no external tool: fail unless every record's binding
//!                                        fields match what the current sources regenerate
//! list                                   print the design names
//! ```
//!
//! Every file name is built from a corpus name (`[a-z0-9_]+`) and a fixed suffix; only the two
//! directories come from the command line, and they are used as given.

use std::fs;
use std::path::{Path, PathBuf};

use crate::corpus::corpus;
use crate::plan::{plan, Plan};
use crate::record::{files, problems, Record, Vote};

/// A failure, printed as is.
pub struct Failed(pub String);

impl std::fmt::Debug for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for Failed {
    fn from(s: String) -> Self {
        Failed(s)
    }
}

/// The directory the committed records live in, relative to the program directory.
pub const DEFAULT_RESULTS: &str = "results";

/// Build every plan.
pub fn all_plans() -> Result<Vec<Plan>, Failed> {
    let mut v = Vec::new();
    for e in corpus()? {
        v.push(plan(&e)?);
    }
    Ok(v)
}

/// `gen`: write the working files into `out` (created if needed; not a symlink).
pub fn gen(out: &Path) -> Result<Vec<String>, Failed> {
    if fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Failed(format!("{} is a symlink", out.display())));
    }
    fs::create_dir_all(out).map_err(|e| Failed(format!("cannot create {}: {e}", out.display())))?;
    let plans = all_plans()?;
    for p in &plans {
        for (name, text) in files(p) {
            fs::write(out.join(&name), text)
                .map_err(|e| Failed(format!("cannot write {name}: {e}")))?;
        }
    }
    Ok(vec![format!("wrote {} designs", plans.len())])
}

fn read(dir: &Path, name: &str) -> Result<String, Failed> {
    fs::read_to_string(dir.join(name)).map_err(|e| Failed(format!("cannot read {name}: {e}")))
}

/// The `key<TAB>value` lines of a file.
fn pairs(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// `record`: read the outcomes `votes.sh` left in `work` and write `results/<name>.json`.
pub fn record(work: &Path, results: &Path) -> Result<Vec<String>, Failed> {
    let plans = all_plans()?;
    let tools = pairs(&read(work, "tools.txt")?);
    fs::create_dir_all(results)
        .map_err(|e| Failed(format!("cannot create {}: {e}", results.display())))?;
    let mut lines = Vec::new();
    for p in &plans {
        let text = read(work, &format!("{}.results", p.name))?;
        let votes: Vec<Vote> = text
            .lines()
            .filter_map(|l| {
                let mut it = l.splitn(3, '\t');
                Some(Vote {
                    id: it.next()?.to_string(),
                    outcome: it.next()?.to_string(),
                    detail: it.next().unwrap_or("").to_string(),
                })
            })
            .collect();
        let rec = Record {
            fields: crate::record::fields(p),
            tools: tools.clone(),
            votes,
        };
        let bad = problems(&Record::parse(&rec.render()).map_err(Failed)?, p);
        fs::write(results.join(format!("{}.json", p.name)), rec.render())
            .map_err(|e| Failed(format!("cannot write the record of {}: {e}", p.name)))?;
        lines.push(format!(
            "{}: {}",
            p.name,
            if bad.is_empty() {
                "recorded, all votes pass".into()
            } else {
                bad.join("; ")
            }
        ));
    }
    Ok(lines)
}

/// `check`: every committed record matches the current sources and every vote passed.
pub fn check(results: &Path) -> Result<Vec<String>, Failed> {
    let plans = all_plans()?;
    let mut bad = Vec::new();
    let mut have: Vec<String> = fs::read_dir(results)
        .map_err(|e| Failed(format!("cannot read {}: {e}", results.display())))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".json"))
        .collect();
    have.sort();
    let mut want: Vec<String> = plans.iter().map(|p| format!("{}.json", p.name)).collect();
    want.sort();
    if have != want {
        bad.push(format!(
            "results/ holds {have:?}, the corpus needs {want:?}"
        ));
    }
    for p in &plans {
        let name = format!("{}.json", p.name);
        match read(results, &name).and_then(|t| Record::parse(&t).map_err(Failed)) {
            Ok(rec) => bad.extend(problems(&rec, p)),
            Err(Failed(e)) => bad.push(e),
        }
    }
    if bad.is_empty() {
        Ok(vec![format!(
            "{} records: every binding field matches what the current sources regenerate (hashes of the hierarchical, flat and mutant Verilog and scripts, the HNLF identity) and every vote passed",
            plans.len()
        )])
    } else {
        Err(Failed(format!(
            "{}\nrerun votes.sh where yosys is installed and commit results/",
            bad.join("\n")
        )))
    }
}

/// Run a command line; `(exit code, stdout lines, stderr lines)`.
pub fn run(args: &[String]) -> (u8, Vec<String>, Vec<String>) {
    let usage = || {
        (
            2,
            vec![],
            vec!["usage: hnl-flat-votes gen --out DIR | record --work DIR [--results DIR] | check [--results DIR] | list".to_string()],
        )
    };
    let flag = |name: &str| -> Option<PathBuf> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
    };
    let results = flag("--results").unwrap_or_else(|| PathBuf::from(DEFAULT_RESULTS));
    let done = |r: Result<Vec<String>, Failed>| match r {
        Ok(l) => (0, l, vec![]),
        Err(Failed(e)) => (1, vec![], vec![e]),
    };
    match args.first().map(String::as_str) {
        Some("gen") => match flag("--out") {
            Some(out) => done(gen(&out)),
            None => usage(),
        },
        Some("record") => match flag("--work") {
            Some(w) => done(record(&w, &results)),
            None => usage(),
        },
        Some("check") => done(check(&results)),
        Some("list") => done(
            corpus()
                .map_err(Failed)
                .map(|c| c.into_iter().map(|e| e.name).collect()),
        ),
        _ => usage(),
    }
}
