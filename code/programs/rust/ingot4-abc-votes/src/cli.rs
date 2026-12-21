//! # `gen`, `record`, `check`
//!
//! ```text
//!   gen    --out DIR                   write DIR/<row>.aig, DIR/<row>.control.aig, DIR/files.txt
//!   (votes.sh DIR)                     yosys-abc on every file: DIR/<file>.iprove.log, .dsat.log,
//!                                      DIR/abc-version.txt
//!   record --work DIR [--receipt F]    regenerate in memory, require DIR's files to be those bytes,
//!                                      read ABC's logs, refuse any disagreement, write the receipt
//!   check  [--receipt F]               no external tool: regenerate everything, compare with the
//!                                      committed receipt byte for byte, fail on any disagreement
//! ```
//!
//! `check` is what CI runs. It cannot tell whether ABC was ever run; it shows only that the
//! recorded rows are for exactly these bytes (the files this repository generates today, each
//! control the first sabotage the search finds) and match the in-repository verdict. `votes.sh`
//! must be rerun locally.

use crate::plan::{find_control, miter_votes, Kind, Vote};
use crate::receipt::{self, Abc, Row, Verdicts};
use crate::Failed;
use ingot4_proofs::{jobs, Blocks, Specs};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The committed receipt of the block claims, whose `cnf` digests the miter rows must equal.
const BLOCKS_RECEIPT: &str = include_str!("../../ingot4-proofs/receipts/blocks.txt");

/// Where the committed receipt lives, relative to this crate.
pub fn default_receipt() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("receipts/abc-votes.txt")
}

/// `<subject>: <what>`, the one shape of every message that names a row or a file.
fn about(subject: &str, what: &str) -> Failed {
    Failed(format!("{subject}: {what}"))
}

const NOT_GENERATED: &str =
    "the file ABC was run on is not the file generated now; rerun gen, votes.sh";
const NOT_SOLVED: &str = "the CNF analysed here is not the one the block receipt was solved on";
const NO_ROW: &str = "no row of that id with a cnf digest in the committed block receipt";
const NO_CONTROL: &str = "the receipt has no control row after the miter row";
const NOT_FIRST: &str =
    "the control is not the first sabotage the search finds for this obligation";
const STALE: &str =
    "the AIGER file generated now is not the one ABC voted on (rerun gen, votes.sh, record)";
const USAGE: &str = "usage: ingot4-abc-votes gen --out DIR | record --work DIR [--receipt FILE] | check [--receipt FILE]";
const BYTES: &str = "the receipt is not byte for byte what this program writes";
const CHANGED: &str = "the in-repository CNF or verdict changed";

fn io(what: &str, path: &Path, e: std::io::Error) -> Failed {
    Failed(format!("{what} {}: {e}", path.display()))
}

/// `cnf` digest of every row of the committed block receipt, by row id.
pub fn committed_cnf_digests() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let claims = BLOCKS_RECEIPT
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<&str>>())
        .filter(|w| w.first() == Some(&"claim"));
    for w in claims {
        // `cnf <digest>`; a row without one has `cnf -`.
        let digest = w
            .iter()
            .position(|&t| t == "cnf")
            .and_then(|k| w.get(k + 1));
        if let Some(&d) = digest.filter(|&&d| d != "-") {
            out.insert(w[1].to_string(), d.to_string());
        }
    }
    out
}

/// Every obligation of the block receipt, each followed by its control (found by search).
pub fn all_votes() -> Result<Vec<Vote>, Failed> {
    let blocks = Blocks::build().map_err(Failed)?;
    let specs = Specs::default();
    let all = jobs(&blocks, &specs);
    let mut out = Vec::new();
    for m in miter_votes(&blocks, &specs)? {
        let c = find_control(&all, m.job, &m.id)?;
        out.push(m);
        out.push(c);
    }
    Ok(out)
}

/// `gen`: write every file. Returns the file names in plan order.
pub fn gen(out: &Path) -> Result<Vec<String>, Failed> {
    fs::create_dir_all(out).map_err(|e| io("creating", out, e))?;
    let votes = all_votes()?;
    let mut names = Vec::new();
    for v in &votes {
        let p = out.join(v.file_name());
        fs::write(&p, &v.aiger).map_err(|e| io("writing", &p, e))?;
        names.push(v.file_name());
    }
    let list = out.join("files.txt");
    fs::write(&list, names.join("\n") + "\n").map_err(|e| io("writing", &list, e))?;
    Ok(names)
}

fn read_text(p: &Path) -> Result<String, Failed> {
    fs::read_to_string(p).map_err(|e| io("reading", p, e))
}

/// `record`: read ABC's logs from `work`, refuse stale files and disagreements, write `receipt`.
pub fn record(work: &Path, receipt_path: &Path) -> Result<Vec<String>, Failed> {
    let votes = all_votes()?;
    let tool = receipt::parse_tool(&read_text(&work.join("abc-version.txt"))?)?;
    let mut rows = Vec::with_capacity(votes.len());
    for v in &votes {
        let name = v.file_name();
        let file = work.join(&name);
        let on_disk = fs::read(&file).map_err(|e| io("reading", &file, e))?;
        if on_disk != v.aiger {
            return Err(about(&name, NOT_GENERATED));
        }
        let engine = |suffix: &str| -> Result<Abc, Failed> {
            let log = work.join(format!("{name}.{suffix}.log"));
            let text = read_text(&log)?;
            receipt::check_echo(&text, &name, suffix)
                .and_then(|()| receipt::parse_log(&text))
                .map_err(|e| Failed(format!("{}: {e}", log.display())))
        };
        let abc = Verdicts {
            iprove: engine("iprove")?,
            dsat: engine("dsat")?,
        };
        rows.push(receipt::row_of(v, abc));
    }
    let bad = receipt::disagreements(&rows);
    if !bad.is_empty() {
        let list = bad.join("\n");
        return Err(Failed(format!("DISAGREEMENT, nothing written:\n{list}")));
    }
    ties(&rows)?;
    fs::write(receipt_path, receipt::render(&tool, &rows))
        .map_err(|e| io("writing", receipt_path, e))?;
    Ok(rows.iter().map(summary).collect())
}

/// One line of what `record` prints.
fn summary(r: &Row) -> String {
    let kind = if r.kind == Kind::Miter {
        "miter"
    } else {
        "control"
    };
    let (i, d) = (r.abc.iprove.word(), r.abc.dsat.word());
    format!(
        "{} {kind}: ours {}, ABC iprove {i}, dsat {d}",
        r.id,
        r.ours.word()
    )
}

/// Every miter row's `cnf` digest equals the committed block receipt's, and every row id is one.
fn ties(rows: &[Row]) -> Result<(), Failed> {
    let committed = committed_cnf_digests();
    for r in rows.iter().filter(|r| r.kind == Kind::Miter) {
        match committed.get(&r.id) {
            Some(d) if *d == r.cnf => {}
            Some(_) => return Err(about(&r.id, NOT_SOLVED)),
            None => return Err(about(&r.id, NO_ROW)),
        }
    }
    Ok(())
}

/// `check` on the receipt text `committed`.
pub fn check_text(committed: &str) -> Result<Vec<String>, Failed> {
    let (tool, rows) = receipt::parse(committed)?;
    let bad = receipt::disagreements(&rows);
    if !bad.is_empty() {
        let list = bad.join("\n");
        return Err(Failed(format!(
            "DISAGREEMENT in the committed receipt:\n{list}"
        )));
    }
    ties(&rows)?;

    // Regenerate what the receipt describes: the miters from the jobs, each control from the
    // mutant the row names (no search).
    let blocks = Blocks::build().map_err(Failed)?;
    let specs = Specs::default();
    let all = jobs(&blocks, &specs);
    let mut votes: Vec<Vote> = Vec::new();
    let mut rest = rows.iter().skip(1);
    for m in miter_votes(&blocks, &specs)? {
        let Some(Row {
            kind: Kind::Control(mutant),
            id,
            ..
        }) = rest.next()
        else {
            return Err(about(&m.id, NO_CONTROL));
        };
        if *id != m.id {
            return Err(about(&m.id, NO_CONTROL));
        }
        // The control is the first sabotage the search finds, nothing else (a later SAT mutant, or
        // the reset-network edit on a miter row, would also decide SAT and prove nothing).
        let c = find_control(&all, m.job, &m.id)?;
        if c.kind != Kind::Control(mutant.clone()) {
            return Err(about(&m.id, NOT_FIRST));
        }
        votes.push(m);
        votes.push(c);
        rest.next(); // the next miter row
    }
    if votes.len() != rows.len() {
        let (have, want) = (rows.len(), votes.len());
        return Err(Failed(format!(
            "the receipt has {have} rows, this repository has {want}"
        )));
    }
    // Field by field with a message that says which, then byte for byte.
    for (v, r) in votes.iter().zip(&rows) {
        let fresh = receipt::row_of(v, r.abc);
        if fresh.aiger != r.aiger || fresh.inputs != r.inputs || fresh.ands != r.ands {
            return Err(about(&r.id, STALE));
        }
        if fresh.cnf != r.cnf || fresh.ours != r.ours {
            return Err(about(&r.id, CHANGED));
        }
    }
    let fresh: Vec<Row> = votes
        .iter()
        .zip(&rows)
        .map(|(v, r)| receipt::row_of(v, r.abc))
        .collect();
    if receipt::render(&tool, &fresh) != committed {
        return Err(Failed(BYTES.into()));
    }
    let miters = rows.iter().filter(|r| r.kind == Kind::Miter).count();
    Ok(vec![format!(
        "{} votes agree: the committed receipt records ABC iprove and dsat saying the same as the in-repository solver on every AIGER file ({miters} miters unsat, {} controls sat); tool line: {tool}",
        rows.len(),
        rows.len() - miters
    )])
}

/// `check` on the receipt file.
pub fn check(path: &Path) -> Result<Vec<String>, Failed> {
    check_text(&read_text(path)?)
}

/// The usage error.
pub fn usage() -> Failed {
    Failed(USAGE.to_string())
}

/// `--flag value` pairs only; anything else is a usage error.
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

/// The whole command line (without the program name), returning the lines to print.
pub fn run(args: &[String]) -> Result<Vec<String>, Failed> {
    let (cmd, rest) = args.split_first().ok_or_else(usage)?;
    match cmd.as_str() {
        "gen" => {
            let fl = flags(rest, &["--out"])?;
            let out = find(&fl, "--out").ok_or_else(usage)?;
            Ok(vec![format!("wrote {} files", gen(&out)?.len())])
        }
        "record" => {
            let fl = flags(rest, &["--work", "--receipt"])?;
            let work = find(&fl, "--work").ok_or_else(usage)?;
            let receipt = find(&fl, "--receipt").unwrap_or_else(default_receipt);
            record(&work, &receipt)
        }
        "check" => {
            let fl = flags(rest, &["--receipt"])?;
            let receipt = find(&fl, "--receipt").unwrap_or_else(default_receipt);
            check(&receipt)
        }
        _ => Err(usage()),
    }
}
