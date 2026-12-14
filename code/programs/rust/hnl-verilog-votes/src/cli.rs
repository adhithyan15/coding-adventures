//! # The four commands
//!
//! ```text
//! gen --out DIR                          write every file the tools need (and the mutants)
//! record --work DIR [--results DIR]      turn the script's outcomes into results/*.json
//! check [--results DIR]                  no external tool: fail unless every record matches
//!                                        the writer's current output byte for byte
//! list                                   print the design names
//! ```
//!
//! Every file name is built from a design name (`[a-z0-9_]+`, fixed in the
//! corpus) and a fixed suffix; only the two directories come from the command
//! line and they are used as given.

use std::fs;
use std::path::{Path, PathBuf};

use crate::corpus::corpus;
use crate::plan::{plan, vars, Plan};
use crate::record::{clean, header_hex, problems, sha256_hex, xedge_hash, Record, Vote};

/// Why a command failed: text, printed as is.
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

fn all_plans() -> Result<Vec<Plan>, Failed> {
    let mut v = Vec::new();
    for e in corpus()? {
        v.push(plan(&e)?);
    }
    Ok(v)
}

fn put(dir: &Path, name: &str, text: &str) -> Result<(), Failed> {
    fs::write(dir.join(name), text).map_err(|e| Failed(format!("cannot write {name}: {e}")))
}

fn get(dir: &Path, name: &str) -> Result<String, Failed> {
    fs::read_to_string(dir.join(name)).map_err(|e| Failed(format!("cannot read {name}: {e}")))
}

/// `gen`: write the working files into `out` (created if needed).
///
/// `out` must not be a symlink.  Ownership and permissions of the directory are
/// checked by `votes.sh`, which creates it (`mktemp -d`, umask 077); `gen` writes
/// only into a directory it is handed and follows no link at the top.
pub fn gen(out: &Path) -> Result<Vec<String>, Failed> {
    if fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Failed(
            "refusing an output directory that is a symlink".to_string(),
        ));
    }
    fs::create_dir_all(out)
        .map_err(|e| Failed(format!("cannot create the output directory: {e}")))?;
    let plans = all_plans()?;
    let mut names = String::new();
    for p in &plans {
        put(out, &format!("{}.v", p.name), &p.verilog)?;
        put(out, &format!("{}.gold.v", p.name), &p.gold)?;
        put(out, &format!("{}.tb.v", p.name), &p.tb)?;
        if let Some(x) = &p.xedge_tb {
            put(out, &format!("{}.xedge.tb.v", p.name), x)?;
        }
        put(out, &format!("{}.vars", p.name), &vars(p))?;
        for (m, text) in &p.mutants {
            put(out, &format!("{}.mut_{m}.v", p.name), text)?;
        }
        names.push_str(&p.name);
        names.push('\n');
    }
    put(out, "entries.txt", &names)?;
    Ok(plans.into_iter().map(|p| p.name).collect())
}

/// `list`: the design names.
pub fn list() -> Result<Vec<String>, Failed> {
    Ok(all_plans()?.into_iter().map(|p| p.name).collect())
}

fn read_tools(work: &Path) -> Result<Vec<(String, String)>, Failed> {
    let text = get(work, "tools.txt")?;
    Ok(text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect())
}

fn read_results(work: &Path, name: &str) -> Result<Vec<Vote>, Failed> {
    let text = get(work, &format!("{name}.results"))?;
    let mut v = Vec::new();
    for l in text.lines().filter(|l| !l.is_empty()) {
        let mut it = l.splitn(3, '\t');
        match (it.next(), it.next(), it.next()) {
            (Some(id), Some(outcome), Some(detail)) => v.push(Vote {
                id: id.to_string(),
                outcome: outcome.to_string(),
                detail: detail.to_string(),
            }),
            _ => return Err(Failed(format!("{name}.results: bad line"))),
        }
    }
    Ok(v)
}

/// `record`: read the script's outcomes from `work`, check that the files the
/// tools ran on are byte-identical to what the writer produces now, and write
/// `results/<name>.json`.  Fails (after writing) if any record has a problem,
/// a failed vote included.
pub fn record_results(work: &Path, results: &Path) -> Result<Vec<String>, Failed> {
    fs::create_dir_all(results)
        .map_err(|e| Failed(format!("cannot create the results directory: {e}")))?;
    let tools = read_tools(work)?;
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    for p in all_plans()? {
        let mut files = vec![("v", &p.verilog), ("gold.v", &p.gold), ("tb.v", &p.tb)];
        if let Some(x) = &p.xedge_tb {
            files.push(("xedge.tb.v", x));
        }
        for (suffix, expected) in files {
            let on_disk = get(work, &format!("{}.{suffix}", p.name))?;
            if &on_disk != expected {
                return Err(Failed(format!(
                    "{}.{suffix} in the work directory is not what the writer produces now; rerun gen and the votes",
                    p.name
                )));
            }
        }
        let rec = Record {
            name: p.name.clone(),
            role: p.role.to_string(),
            hnlf_sha256: p
                .hnlf_identity
                .trim_start_matches("hnlf-sha256:")
                .to_string(),
            header_hnlf_sha256: header_hex(&p.verilog).unwrap_or_default(),
            verilog_sha256: sha256_hex(p.verilog.as_bytes()),
            gold_sha256: sha256_hex(p.gold.as_bytes()),
            testbench_sha256: sha256_hex(p.tb.as_bytes()),
            xedge_testbench_sha256: xedge_hash(&p),
            strict_async: clean(&p.strict.text()),
            tools: tools.clone(),
            votes: read_results(work, &p.name)?,
        };
        let bad = problems(&p, &rec);
        put(results, &format!("{}.json", p.name), &rec.render())?;
        if bad.is_empty() {
            lines.push(format!("recorded {}", p.name));
        } else {
            failed.extend(bad);
        }
    }
    if failed.is_empty() {
        Ok(lines)
    } else {
        Err(Failed(failed.join("\n")))
    }
}

/// `check`: no external tool.  Every record must exist, parse, and match the
/// writer's output now; no stray file may sit in `results`.
pub fn check(results: &Path) -> Result<Vec<String>, Failed> {
    let plans = all_plans()?;
    let mut bad = Vec::new();
    let mut lines = Vec::new();
    for p in &plans {
        let file = format!("{}.json", p.name);
        match get(results, &file).and_then(|t| Record::parse(&t).map_err(Failed)) {
            Ok(rec) => {
                let pr = problems(p, &rec);
                if pr.is_empty() {
                    lines.push(format!(
                        "ok {:<16} verilog sha256 {}  votes {}",
                        p.name,
                        &rec.verilog_sha256[..12],
                        rec.votes.len()
                    ));
                }
                bad.extend(pr);
            }
            Err(Failed(e)) => bad.push(format!("{}: {e}", p.name)),
        }
    }
    let known: Vec<String> = plans.iter().map(|p| format!("{}.json", p.name)).collect();
    let entries = fs::read_dir(results).map_err(|e| Failed(format!("cannot list results: {e}")))?;
    for ent in entries.flatten() {
        let n = ent.file_name().to_string_lossy().to_string();
        if !known.contains(&n) {
            bad.push(format!("stray file in results: {}", clean(&n)));
        }
    }
    if bad.is_empty() {
        Ok(lines)
    } else {
        Err(Failed(bad.join("\n")))
    }
}

/// The default results directory: `<manifest dir>/results`.
pub fn default_results() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("results")
}
