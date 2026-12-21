//! # The four commands
//!
//! ```text
//! gen --out DIR                       write the Verilog and the expectations the script needs
//! record --work DIR [--results DIR]   turn the script's outcomes into results/*.json
//! check [--results DIR] [--allowed DIR]
//!                                     no external tool: fail unless every record, and every
//!                                     allowed-warnings file, matches the writer's output now
//! list                                print the design names
//! ```
//!
//! Every file name is built from a design name (`[a-z0-9_]+`, fixed in `design.rs`) and a
//! fixed suffix; only the directories come from the command line, and they are used as given.
//!
//! ## Work directory layout (what `gen` writes, what `votes.sh` reads)
//!
//! ```text
//!   DIR/entries.txt                 the design names, one per line
//!   DIR/<name>/tt_um_ingot_g1.v     the writer's Verilog (a file name Verilator accepts: DECLFILENAME)
//!   DIR/<name>.allowed.txt          the derived allowed-warnings list
//!   DIR/<name>.vars                 FLOPS=..  MATCH_MIN=..  WARNINGS=..  (data, never sourced)
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use crate::design::{allowed_text, build_all, Built, TOP};
use crate::record::{clean, header_hex, problems, sha256_hex, Record, Vote};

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

fn put(dir: &Path, name: &str, text: &str) -> Result<(), Failed> {
    fs::write(dir.join(name), text).map_err(|e| Failed(format!("cannot write {name}: {e}")))
}

fn get(dir: &Path, name: &str) -> Result<String, Failed> {
    fs::read_to_string(dir.join(name)).map_err(|e| Failed(format!("cannot read {name}: {e}")))
}

/// The expectations `votes.sh` asserts, as data.
fn vars(b: &Built) -> String {
    format!(
        "FLOPS={}\nMATCH_MIN={}\nWARNINGS={}\n",
        b.facts.flops,
        b.facts.output_bits + b.facts.flops,
        b.facts.unused.len()
    )
}

/// `gen`: write the working files into `out` (created if needed).  `out` must not be a symlink;
/// ownership and permissions are checked by `votes.sh`, which creates it.
pub fn gen(out: &Path) -> Result<Vec<String>, Failed> {
    if fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Failed(
            "refusing an output directory that is a symlink".to_string(),
        ));
    }
    fs::create_dir_all(out)
        .map_err(|e| Failed(format!("cannot create the output directory: {e}")))?;
    let mut names = String::new();
    for b in build_all()? {
        let n = b.design.name;
        let dir = out.join(n);
        fs::create_dir_all(&dir).map_err(|e| Failed(format!("cannot create {n}: {e}")))?;
        put(&dir, &format!("{TOP}.v"), &b.verilog)?;
        put(out, &format!("{n}.allowed.txt"), &allowed_text(&b.facts))?;
        put(out, &format!("{n}.vars"), &vars(&b))?;
        names.push_str(n);
        names.push('\n');
    }
    put(out, "entries.txt", &names)?;
    Ok(names.lines().map(str::to_string).collect())
}

/// The HNL side of the BUF census (O12), as detail tokens: counted from the hierarchical
/// netlist by `design::buf_census`, not by any tool.
pub fn census_tokens(b: &Built) -> String {
    let c = b.facts.bufs;
    format!(
        "hnl_buf={} lane_id={} x={} port={} lane={} dead_cells={}",
        c.total, c.lane_id, c.x, c.port, c.lane, b.facts.dead_cells
    )
}

/// `list`: the design names.
pub fn list() -> Result<Vec<String>, Failed> {
    Ok(build_all()?
        .into_iter()
        .map(|b| b.design.name.to_string())
        .collect())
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

/// `record`: read the script's outcomes from `work`, check that the files the tools ran on are
/// byte-identical to what the writer produces now, and write `results/<name>.json`.  Fails
/// (after writing) if any record has a problem, a failed vote included.
pub fn record_results(work: &Path, results: &Path) -> Result<Vec<String>, Failed> {
    fs::create_dir_all(results)
        .map_err(|e| Failed(format!("cannot create the results directory: {e}")))?;
    let tools = read_tools(work)?;
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    for b in build_all()? {
        let n = b.design.name;
        let on_disk = get(&work.join(n), &format!("{TOP}.v"))?;
        if on_disk != b.verilog {
            return Err(Failed(format!(
                "{n}/{TOP}.v in the work directory is not what the writer produces now; rerun gen and the votes"
            )));
        }
        let allowed = get(work, &format!("{n}.allowed.txt"))?;
        if allowed != allowed_text(&b.facts) {
            return Err(Failed(format!(
                "{n}.allowed.txt in the work directory is not what the netlist derives now; rerun gen and the votes"
            )));
        }
        let rec = Record {
            name: n.to_string(),
            role: b.design.role.to_string(),
            hnlf_sha256: b
                .hnlf_identity
                .trim_start_matches("hnlf-sha256:")
                .to_string(),
            header_hnlf_sha256: header_hex(&b.verilog).unwrap_or_default(),
            verilog_sha256: sha256_hex(b.verilog.as_bytes()),
            allowed_sha256: sha256_hex(allowed.as_bytes()),
            tools: tools.clone(),
            votes: read_results(work, n)?
                .into_iter()
                .map(|mut v| {
                    // The script writes Yosys' side of O12; the netlist's side goes in front.
                    if v.id == "buf_survival" {
                        v.detail = format!("{} {}", census_tokens(&b), v.detail);
                    }
                    v
                })
                .collect(),
        };
        let bad = problems(&b, &rec);
        put(results, &format!("{n}.json"), &rec.render())?;
        if bad.is_empty() {
            lines.push(format!("recorded {n}"));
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

/// `check`: no external tool.  Every record must exist, parse, and match the writer's output
/// now; every committed allowed-warnings file must equal the derived one; no stray file may sit
/// in either directory.
pub fn check(results: &Path, allowed: &Path) -> Result<Vec<String>, Failed> {
    let built = build_all()?;
    let mut bad = Vec::new();
    let mut lines = Vec::new();
    for b in &built {
        let n = b.design.name;
        match get(results, &format!("{n}.json")).and_then(|t| Record::parse(&t).map_err(Failed)) {
            Ok(rec) => {
                let pr = problems(b, &rec);
                if pr.is_empty() {
                    lines.push(format!(
                        "ok {n:<6} verilog sha256 {}  votes {}",
                        &rec.verilog_sha256[..12],
                        rec.votes.len()
                    ));
                }
                bad.extend(pr);
            }
            Err(Failed(e)) => bad.push(format!("{n}: {e}")),
        }
        match get(allowed, &format!("{n}.txt")) {
            Ok(t) if t == allowed_text(&b.facts) => {}
            Ok(_) => bad.push(format!(
                "{n}: allowed/{n}.txt is not the list the netlist derives now"
            )),
            Err(Failed(e)) => bad.push(format!("{n}: {e}")),
        }
    }
    for (dir, suffix) in [(results, "json"), (allowed, "txt")] {
        let known: Vec<String> = built
            .iter()
            .map(|b| format!("{}.{suffix}", b.design.name))
            .collect();
        let entries =
            fs::read_dir(dir).map_err(|e| Failed(format!("cannot list {}: {e}", dir.display())))?;
        for ent in entries.flatten() {
            let n = ent.file_name().to_string_lossy().to_string();
            if !known.contains(&n) {
                bad.push(format!("stray file in {}: {}", dir.display(), clean(&n)));
            }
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

/// The default allowed-warnings directory: `<manifest dir>/allowed`.
pub fn default_allowed() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("allowed")
}

fn usage() -> Failed {
    Failed(
        "usage: ingotg1-verilog-votes gen --out DIR | record --work DIR [--results DIR] | check [--results DIR] [--allowed DIR] | list"
            .to_string(),
    )
}

/// `--flag value` pairs only, each flag one of `allowed`; anything else is a usage error.
fn flags(args: &[String], allowed: &[&str]) -> Result<Vec<(String, PathBuf)>, Failed> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(f) = it.next() {
        let v = it.next().ok_or_else(usage)?;
        if !allowed.contains(&f.as_str()) {
            return Err(usage());
        }
        out.push((f.clone(), PathBuf::from(v)));
    }
    Ok(out)
}

fn find(fl: &[(String, PathBuf)], name: &str) -> Option<PathBuf> {
    fl.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

/// The whole command line (without the program name): the lines to print, or why it failed.
pub fn run(args: &[String]) -> Result<Vec<String>, Failed> {
    let (cmd, rest) = args.split_first().ok_or_else(usage)?;
    match cmd.as_str() {
        "gen" => {
            let fl = flags(rest, &["--out"])?;
            let out = find(&fl, "--out").ok_or_else(usage)?;
            Ok(vec![format!("wrote {} designs", gen(&out)?.len())])
        }
        "record" => {
            let fl = flags(rest, &["--work", "--results"])?;
            let work = find(&fl, "--work").ok_or_else(usage)?;
            let results = find(&fl, "--results").unwrap_or_else(default_results);
            record_results(&work, &results)
        }
        "check" => {
            let fl = flags(rest, &["--results", "--allowed"])?;
            let results = find(&fl, "--results").unwrap_or_else(default_results);
            let allowed = find(&fl, "--allowed").unwrap_or_else(default_allowed);
            check(&results, &allowed)
        }
        "list" => list(),
        _ => Err(usage()),
    }
}
