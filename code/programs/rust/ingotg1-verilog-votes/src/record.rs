//! # The committed record, and every way it can disagree with the writer
//!
//! One JSON file per design under `results/`, written by `record` from what the
//! local script (`votes.sh`) measured, and re-read by `check` in CI, which has no
//! Yosys and no Verilator:
//!
//! ```json
//! {
//!   "schema": "ingotg1-verilog-votes 1",
//!   "name": "g1",
//!   "role": "...",
//!   "hnlf_sha256": "<hex of the HNLF file>",
//!   "verilog_header_hnlf_sha256": "<hex read from the Verilog's own header>",
//!   "verilog_sha256": "<hex of the file the tools read>",
//!   "allowed_sha256": "<hex of the allowed-warnings file>",
//!   "tools": { "yosys": "Yosys 0.33 ...", "verilator": "Verilator 5.020 ..." },
//!   "votes": { "verilator_lint": {"outcome": "pass", "detail": "warnings=16 ..."}, ... }
//! }
//! ```
//!
//! ## What `check` compares
//!
//! 1. **Bytes.** The Verilog and the allowed-warnings file are regenerated in memory and
//!    hashed; the record must carry exactly those hashes. A change to `ingotg1-netlist`,
//!    `hnl-flat`'s converter or `hnl-verilog` changes the bytes and fails the check until
//!    `votes.sh` is rerun where the tools are installed.
//! 2. **Numbers that the netlist itself fixes.** A vote's detail is a line of `key=value`
//!    tokens. Where the netlist alone decides a number (flip-flops, output bits, the BUF
//!    census, the dead cells, the warning list), the recorded number must equal the one
//!    derived here. A Yosys that counted 228 flops where HNL has 229 is a disagreement.
//! 3. **Arithmetic.** The gate-equivalent figures are re-derived from the recorded
//!    transistor and flop counts ([`ge_cmos`], [`um2_cmos`], [`ge_spec6`]).
//! 4. **Outcomes.** Every vote must be `pass`; there is no `omitted` here. A failed vote
//!    is written (so it can be read) and then reported as an error.
//!
//! The file is one value per line, read back one line at a time; there is no general
//! JSON parser and none is needed. Free text is cleaned to printable ASCII without quotes
//! or backslashes.

use std::collections::BTreeMap;

use hnl_flat::identity;

use crate::design::{allowed_text, Built};

/// The `schema` value.
pub const SCHEMA: &str = "ingotg1-verilog-votes 1";

/// The votes of one design, in record order.
pub const VOTES: [&str; 7] = [
    "verilator_lint",
    "yosys_stat_generic",
    "yosys_stat_cmos",
    "yosys_equiv_generic",
    "yosys_equiv_cmos",
    "yosys_equiv_controls",
    "buf_survival",
];

/// The two negative controls of `yosys_equiv_controls`, in the order `votes.sh` runs them.
pub const CONTROLS: [&str; 2] = ["xor_to_xnor", "reset_value"];

/// One vote's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vote {
    /// One of [`VOTES`].
    pub id: String,
    /// `pass` or `fail`.
    pub outcome: String,
    /// Space-separated `key=value` tokens.
    pub detail: String,
}

/// A parsed or to-be-written record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub role: String,
    pub hnlf_sha256: String,
    pub header_hnlf_sha256: String,
    pub verilog_sha256: String,
    pub allowed_sha256: String,
    pub tools: Vec<(String, String)>,
    pub votes: Vec<Vote>,
}

/// Lower-case hex SHA-256 of `bytes` (the digest the HNLF identity uses).
pub fn sha256_hex(bytes: &[u8]) -> String {
    identity(bytes)
        .trim_start_matches("hnlf-sha256:")
        .to_string()
}

/// Printable ASCII only, no `"` and no `\`, at most 600 bytes.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '"' => '\'',
            '\\' => '/',
            c if (' '..='~').contains(&c) => c,
            _ => ' ',
        })
        .take(600)
        .collect::<String>()
        .trim()
        .to_string()
}

/// The hex digest on line 2 of a Verilog file (`// source hnlf-sha256:<hex>`).
pub fn header_hex(verilog: &str) -> Option<String> {
    verilog
        .lines()
        .nth(1)?
        .strip_prefix("// source hnlf-sha256:")
        .map(str::to_string)
}

/// Split a detail into its `key=value` tokens.  A token without `=` is an error, so a
/// garbled detail cannot slip through as "no keys to check".
pub fn tokens(detail: &str) -> Result<BTreeMap<String, String>, String> {
    let mut m = BTreeMap::new();
    for t in detail.split(' ').filter(|t| !t.is_empty()) {
        let (k, v) = t
            .split_once('=')
            .ok_or_else(|| format!("detail token without '=': {t}"))?;
        if m.insert(k.to_string(), v.to_string()).is_some() {
            return Err(format!("detail key repeated: {k}"));
        }
    }
    Ok(m)
}

// ------------------------------------------------------------------ the units ---

/// Gate-equivalents of the **transistor model** (spec 6.4's unit, NAND2 = 1 GE).
///
/// ```text
///   ge_cmos = T / 4  +  F * 20/3        T = Yosys `stat -tech cmos` transistors of the
///                                           combinational cells (4 per NAND2),
///                                       F = flip-flops, each 20/3 GE: a sky130 reset flop
///                                           (dfrtp_1, about 25.0 um2) over a NAND2 (about 3.75 um2)
///         = (3T + 80F) / 12, rounded to the nearest integer
/// ```
///
/// The transistor model counts an inverter as half a gate, where a library cell for it is a
/// full NAND2-sized cell, and ignores buffering, clock tree and filler: it is a **model of
/// logic area, not a layout**.
///
/// `None` when the arithmetic overflows `u64`: `t` comes from a record on disk, which may have
/// been tampered with, and a tampered receipt must give an error, not a panic.
pub fn ge_cmos(t: u64, f: u64) -> Option<u64> {
    let n = t.checked_mul(3)?.checked_add(f.checked_mul(80)?)?;
    Some(n.checked_add(6)? / 12)
}

/// Cell area implied by [`ge_cmos`] at 3.75 um2 per gate-equivalent, in um2 (rounded).
/// `None` on overflow, as for [`ge_cmos`].
pub fn um2_cmos(t: u64, f: u64) -> Option<u64> {
    let n = t.checked_mul(3)?.checked_add(f.checked_mul(80)?)?;
    Some(n.checked_mul(5)?.checked_add(8)? / 16)
}

/// Spec section 6.4's own rule of thumb applied to a measured count: **5.5 GE per flip-flop
/// and 2 GE per combinational cell**, rounded.
/// `None` on overflow, as for [`ge_cmos`].
pub fn ge_spec6(flops: u64, comb: u64) -> Option<u64> {
    let n = flops.checked_mul(11)?.checked_add(comb.checked_mul(4)?)?;
    Some(n / 2 + n % 2)
}

// ------------------------------------------------------------------ rendering ---

impl Record {
    /// The fixed layout.
    pub fn render(&self) -> String {
        let mut s = String::from("{\n");
        let mut kv = |k: &str, v: &str| s.push_str(&format!("  \"{k}\": \"{}\",\n", clean(v)));
        kv("schema", SCHEMA);
        kv("name", &self.name);
        kv("role", &self.role);
        kv("hnlf_sha256", &self.hnlf_sha256);
        kv("verilog_header_hnlf_sha256", &self.header_hnlf_sha256);
        kv("verilog_sha256", &self.verilog_sha256);
        kv("allowed_sha256", &self.allowed_sha256);
        s.push_str("  \"tools\": {\n");
        for (i, (k, v)) in self.tools.iter().enumerate() {
            let comma = if i + 1 == self.tools.len() { "" } else { "," };
            s.push_str(&format!("    \"{}\": \"{}\"{comma}\n", clean(k), clean(v)));
        }
        s.push_str("  },\n  \"votes\": {\n");
        for (i, v) in self.votes.iter().enumerate() {
            let comma = if i + 1 == self.votes.len() { "" } else { "," };
            s.push_str(&format!(
                "    \"{}\": {{\"outcome\": \"{}\", \"detail\": \"{}\"}}{comma}\n",
                clean(&v.id),
                clean(&v.outcome),
                clean(&v.detail)
            ));
        }
        s.push_str("  }\n}\n");
        s
    }

    /// Read a record written by [`Record::render`].
    pub fn parse(text: &str) -> Result<Record, String> {
        let lines: Vec<&str> = text.lines().collect();
        if lines.first() != Some(&"{") || lines.last() != Some(&"}") {
            return Err("not a record: missing braces".to_string());
        }
        let field = |key: &str| -> Result<String, String> {
            let head = format!("  \"{key}\": \"");
            lines
                .iter()
                .find_map(|l| l.strip_prefix(head.as_str()))
                .and_then(|r| r.strip_suffix("\","))
                .map(str::to_string)
                .ok_or_else(|| format!("missing field {key}"))
        };
        let schema = field("schema")?;
        if schema != SCHEMA {
            return Err(format!("unknown schema {schema}"));
        }
        let section = |name: &str| -> Result<Vec<&str>, String> {
            let open = format!("  \"{name}\": {{");
            let at = lines
                .iter()
                .position(|l| *l == open)
                .ok_or_else(|| format!("missing section {name}"))?;
            Ok(lines[at + 1..]
                .iter()
                .take_while(|l| !l.starts_with("  }"))
                .copied()
                .collect())
        };
        let mut tools = Vec::new();
        for l in section("tools")? {
            let (k, v) = l
                .trim()
                .trim_end_matches(',')
                .strip_prefix('"')
                .and_then(|r| r.split_once("\": \""))
                .and_then(|(k, v)| v.strip_suffix('"').map(|v| (k, v)))
                .ok_or_else(|| format!("bad tool line {l}"))?;
            tools.push((k.to_string(), v.to_string()));
        }
        let mut votes = Vec::new();
        for l in section("votes")? {
            let t = l.trim().trim_end_matches(',');
            let bad = || format!("bad vote line {l}");
            let (id, rest) = t
                .strip_prefix('"')
                .and_then(|r| r.split_once("\": {\"outcome\": \""))
                .ok_or_else(bad)?;
            let (outcome, rest) = rest.split_once("\", \"detail\": \"").ok_or_else(bad)?;
            let detail = rest.strip_suffix("\"}").ok_or_else(bad)?;
            votes.push(Vote {
                id: id.to_string(),
                outcome: outcome.to_string(),
                detail: detail.to_string(),
            });
        }
        Ok(Record {
            name: field("name")?,
            role: field("role")?,
            hnlf_sha256: field("hnlf_sha256")?,
            header_hnlf_sha256: field("verilog_header_hnlf_sha256")?,
            verilog_sha256: field("verilog_sha256")?,
            allowed_sha256: field("allowed_sha256")?,
            tools,
            votes,
        })
    }
}

// ------------------------------------------------------------------- checking ---

/// A number key of a detail, parsed.
fn num(m: &BTreeMap<String, String>, k: &str) -> Result<u64, String> {
    m.get(k)
        .ok_or_else(|| format!("missing key {k}"))?
        .parse::<u64>()
        .map_err(|_| format!("key {k} is not a number"))
}

/// Require `m[k] == want`.
fn eq(m: &BTreeMap<String, String>, k: &str, want: u64, p: &mut Vec<String>) {
    match num(m, k) {
        Ok(got) if got == want => {}
        Ok(got) => p.push(format!("{k} is {got}, expected {want}")),
        Err(e) => p.push(e),
    }
}

/// Require `m[k] == want`, where `want` is a derived figure that may have overflowed.
fn eq_derived(m: &BTreeMap<String, String>, k: &str, want: Option<u64>, p: &mut Vec<String>) {
    match want {
        Some(w) => eq(m, k, w, p),
        None => p.push(format!("{k} cannot be derived: the counts overflow")),
    }
}

/// A sum of two counts read from a record, or a problem if it overflows.
fn sum(a: u64, b: u64, what: &str, p: &mut Vec<String>) -> Option<u64> {
    let s = a.checked_add(b);
    if s.is_none() {
        p.push(format!("{what} overflows"));
    }
    s
}

/// Every problem with one vote's detail against what the netlist fixes.  `generic_comb` is the
/// combinational cell count of the generic flow, for the cross-vote figure of `yosys_stat_cmos`.
fn vote_problems(b: &Built, v: &Vote, generic_comb: Option<u64>) -> Vec<String> {
    let f = &b.facts;
    let mut p = Vec::new();
    let m = match tokens(&v.detail) {
        Ok(m) => m,
        Err(e) => return vec![e],
    };
    let flops = f.flops as u64;
    match v.id.as_str() {
        "verilator_lint" => {
            let lines = allowed_text(f)
                .lines()
                .filter(|l| !l.starts_with('#'))
                .count();
            eq(&m, "warnings", lines as u64, &mut p);
            let want = sha256_hex(allowed_text(f).as_bytes());
            if m.get("allowed_sha256") != Some(&want) {
                p.push("allowed_sha256 is not the hash of the derived allowed list".to_string());
            }
        }
        "yosys_stat_generic" => {
            eq(&m, "flops", flops, &mut p);
            match (num(&m, "cells"), num(&m, "comb")) {
                (Ok(c), Ok(k)) => match sum(k, flops, "comb + flops", &mut p) {
                    Some(total) if total == c => {
                        // Yosys can only merge and split HNL cells, never invent a design twice
                        // the size.
                        let limit = (f.cells as u64).saturating_add(flops).saturating_mul(2);
                        if c > limit {
                            p.push(format!("cells={c} is implausibly large"));
                        }
                    }
                    Some(_) => p.push("cells != comb + flops".to_string()),
                    None => {}
                },
                (Err(e), _) | (_, Err(e)) => p.push(e),
            }
            if !m.contains_key("kinds") {
                p.push("missing key kinds".to_string());
            }
        }
        "yosys_stat_cmos" => {
            eq(&m, "flops", flops, &mut p);
            let t = num(&m, "transistors").unwrap_or_default();
            if t == 0 {
                p.push("transistors missing or zero".to_string());
            }
            eq_derived(&m, "ge_cmos", ge_cmos(t, flops), &mut p);
            eq_derived(&m, "um2_cmos", um2_cmos(t, flops), &mut p);
            match (num(&m, "cells"), num(&m, "comb")) {
                (Ok(c), Ok(k)) => match sum(k, flops, "comb + flops", &mut p) {
                    Some(total) if total == c => {}
                    Some(_) => p.push("cells != comb + flops".to_string()),
                    None => {}
                },
                (Err(e), _) | (_, Err(e)) => p.push(e),
            }
            match generic_comb {
                Some(g) => eq_derived(&m, "ge_spec6", ge_spec6(flops, g), &mut p),
                None => p.push("ge_spec6 cannot be checked without the generic stat".to_string()),
            }
        }
        "yosys_equiv_generic" | "yosys_equiv_cmos" => {
            eq(&m, "unproven", 0, &mut p);
            // Ports plus flop outputs are always matched; named internal wires add to it.
            match num(&m, "matched") {
                Ok(n) if n >= (f.output_bits + f.flops) as u64 => {}
                Ok(n) => p.push(format!(
                    "matched={n} is fewer than outputs + flops = {}",
                    f.output_bits + f.flops
                )),
                Err(e) => p.push(e),
            }
        }
        "yosys_equiv_controls" => {
            eq(&m, "rejected", CONTROLS.len() as u64, &mut p);
            eq(&m, "of", CONTROLS.len() as u64, &mut p);
            if m.get("controls").map(String::as_str) != Some(&CONTROLS.join(",")) {
                p.push("controls are not the expected list".to_string());
            }
        }
        "buf_survival" => {
            let c = f.bufs;
            eq(&m, "hnl_buf", c.total as u64, &mut p);
            eq(&m, "lane_id", c.lane_id as u64, &mut p);
            eq(&m, "x", c.x as u64, &mut p);
            eq(&m, "port", c.port as u64, &mut p);
            eq(&m, "lane", c.lane as u64, &mut p);
            eq(&m, "dead_cells", f.dead_cells as u64, &mut p);
            for k in ["buf_cells_proc", "buf_cells_synth", "const_pins_synth"] {
                eq(&m, k, 0, &mut p);
            }
            if num(&m, "alias_assigns_synth").is_err() {
                p.push("missing key alias_assigns_synth".to_string());
            }
        }
        other => p.push(format!("unknown vote {other}")),
    }
    p.into_iter()
        .map(|e| format!("{}: {}: {e}", b.design.name, v.id))
        .collect()
}

/// Every way `rec` fails to match what the writer produces **now**.  An empty list is a pass.
/// No external tool is needed: this is the staleness guard CI runs.
pub fn problems(b: &Built, rec: &Record) -> Vec<String> {
    let name = b.design.name;
    let mut p = Vec::new();
    let mut want = |what: &str, got: &str, expected: &str| {
        if got != expected {
            p.push(format!(
                "{name}: {what} is {got}, the writer now produces {expected}"
            ));
        }
    };
    want("name", &rec.name, name);
    want("role", &rec.role, b.design.role);
    want(
        "hnlf_sha256",
        &rec.hnlf_sha256,
        b.hnlf_identity.trim_start_matches("hnlf-sha256:"),
    );
    want(
        "verilog header hnlf-sha256",
        &rec.header_hnlf_sha256,
        &header_hex(&b.verilog).unwrap_or_default(),
    );
    want(
        "verilog_sha256 (the Verilog bytes)",
        &rec.verilog_sha256,
        &sha256_hex(b.verilog.as_bytes()),
    );
    want(
        "allowed_sha256",
        &rec.allowed_sha256,
        &sha256_hex(allowed_text(&b.facts).as_bytes()),
    );
    let ids: Vec<&str> = rec.votes.iter().map(|v| v.id.as_str()).collect();
    if ids != VOTES {
        p.push(format!("{name}: votes are {ids:?}, expected {VOTES:?}"));
    }
    let generic_comb = rec
        .votes
        .iter()
        .find(|v| v.id == "yosys_stat_generic")
        .and_then(|v| tokens(&v.detail).ok())
        .and_then(|m| num(&m, "comb").ok());
    for v in &rec.votes {
        if v.outcome != "pass" {
            p.push(format!(
                "{name}: vote {} has outcome {:?}, not pass",
                v.id, v.outcome
            ));
        }
        if v.detail.is_empty() {
            p.push(format!("{name}: vote {} has no detail", v.id));
        }
        p.extend(vote_problems(b, v, generic_comb));
    }
    for tool in ["yosys", "verilator"] {
        if !rec.tools.iter().any(|(k, v)| k == tool && !v.is_empty()) {
            p.push(format!("{name}: tool version of {tool} is not recorded"));
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::build_all;

    /// A record that passes every check, with the numbers a run would give.
    pub(crate) fn sample(b: &Built) -> Record {
        let f = &b.facts;
        let flops = f.flops as u64;
        let (t, comb) = (9_000u64, 1_300u64);
        let detail = |id: &str| -> String {
            match id {
                "verilator_lint" => format!(
                    "warnings={} allowed_sha256={}",
                    f.unused.len(),
                    sha256_hex(allowed_text(f).as_bytes())
                ),
                "yosys_stat_generic" => format!("cells={} flops={flops} comb={comb} kinds=AND:1", comb + flops),
                "yosys_stat_cmos" => format!(
                    "cells={} flops={flops} comb={comb} transistors={t} ge_cmos={} um2_cmos={} ge_spec6={}",
                    comb + flops,
                    ge_cmos(t, flops).unwrap(),
                    um2_cmos(t, flops).unwrap(),
                    ge_spec6(flops, comb).unwrap()
                ),
                "yosys_equiv_generic" | "yosys_equiv_cmos" => {
                    format!("matched={} unproven=0", f.output_bits + f.flops)
                }
                "yosys_equiv_controls" => format!("rejected=2 of=2 controls={}", CONTROLS.join(",")),
                _ => format!(
                    "{} buf_cells_proc=0 buf_cells_synth=0 const_pins_synth=0 alias_assigns_synth=68",
                    crate::cli::census_tokens(b)
                ),
            }
        };
        Record {
            name: b.design.name.to_string(),
            role: b.design.role.to_string(),
            hnlf_sha256: b
                .hnlf_identity
                .trim_start_matches("hnlf-sha256:")
                .to_string(),
            header_hnlf_sha256: header_hex(&b.verilog).unwrap(),
            verilog_sha256: sha256_hex(b.verilog.as_bytes()),
            allowed_sha256: sha256_hex(allowed_text(f).as_bytes()),
            tools: vec![
                ("yosys".into(), "Yosys 1".into()),
                ("verilator".into(), "Verilator 1".into()),
            ],
            votes: VOTES
                .iter()
                .map(|id| Vote {
                    id: id.to_string(),
                    outcome: "pass".into(),
                    detail: detail(id),
                })
                .collect(),
        }
    }

    #[test]
    fn a_clean_sample_round_trips_and_has_no_problem() {
        for b in build_all().unwrap() {
            let r = sample(&b);
            assert_eq!(Record::parse(&r.render()).unwrap(), r);
            assert_eq!(problems(&b, &r), Vec::<String>::new());
        }
    }

    #[test]
    fn staleness_is_reported_for_every_hash_and_field() {
        let b = &build_all().unwrap()[0];
        let good = sample(b);
        type Edit = fn(&mut Record);
        let cases: [(&str, Edit); 6] = [
            ("verilog", |r| r.verilog_sha256 = "00".into()),
            ("hnlf", |r| r.hnlf_sha256 = "00".into()),
            ("header", |r| r.header_hnlf_sha256 = "00".into()),
            ("allowed", |r| r.allowed_sha256 = "00".into()),
            ("name", |r| r.name = "other".into()),
            ("role", |r| r.role = "other".into()),
        ];
        for (what, edit) in cases {
            let mut r = good.clone();
            edit(&mut r);
            assert!(!problems(b, &r).is_empty(), "{what} must be caught");
        }
    }

    #[test]
    fn numbers_the_netlist_fixes_are_cross_checked() {
        let b = &build_all().unwrap()[0];
        let good = sample(b);
        // Each edit replaces one token of one vote; each must be reported.
        let edits: [(&str, &str, &str); 12] = [
            ("yosys_stat_generic", "flops=229", "flops=228"),
            ("yosys_stat_generic", "comb=1300", "comb=1301"),
            ("yosys_stat_cmos", "flops=229", "flops=228"),
            ("yosys_stat_cmos", "ge_cmos=", "ge_cmos=1"),
            ("yosys_stat_cmos", "um2_cmos=", "um2_cmos=1"),
            ("yosys_stat_cmos", "ge_spec6=", "ge_spec6=1"),
            ("yosys_equiv_cmos", "unproven=0", "unproven=1"),
            ("yosys_equiv_generic", "matched=253", "matched=252"),
            ("yosys_equiv_controls", "rejected=2", "rejected=1"),
            ("buf_survival", "hnl_buf=64", "hnl_buf=63"),
            ("buf_survival", "buf_cells_synth=0", "buf_cells_synth=1"),
            ("verilator_lint", "warnings=", "warnings=1"),
        ];
        for (id, from, to) in edits {
            let mut r = good.clone();
            let v = r.votes.iter_mut().find(|v| v.id == id).unwrap();
            assert!(v.detail.contains(from), "{id}: {from} not in {}", v.detail);
            v.detail = v.detail.replacen(from, to, 1);
            assert!(!problems(b, &r).is_empty(), "{id}: {to} must be caught");
        }
    }

    #[test]
    fn vote_set_outcome_detail_and_tools_are_checked() {
        let b = &build_all().unwrap()[0];
        let good = sample(b);
        let mut r = good.clone();
        r.votes.pop();
        assert!(problems(b, &r).iter().any(|m| m.contains("votes are")));
        let mut r = good.clone();
        r.votes[0].outcome = "fail".into();
        assert!(problems(b, &r).iter().any(|m| m.contains("not pass")));
        let mut r = good.clone();
        r.votes[0].detail.clear();
        assert!(problems(b, &r).iter().any(|m| m.contains("no detail")));
        let mut r = good.clone();
        r.votes[0].detail = "garbage".into();
        assert!(problems(b, &r).iter().any(|m| m.contains("without '='")));
        let mut r = good.clone();
        r.votes[0].detail = "a=1 a=2".into();
        assert!(problems(b, &r).iter().any(|m| m.contains("repeated")));
        let mut r = good.clone();
        r.votes[1].detail = "flops=x cells=1 comb=1 kinds=A:1".into();
        assert!(problems(b, &r).iter().any(|m| m.contains("not a number")));
        let mut r = good.clone();
        r.votes[2].detail = "flops=229".into();
        assert!(problems(b, &r).iter().any(|m| m.contains("missing key")));
        let mut r = good.clone();
        r.tools.clear();
        assert!(problems(b, &r).iter().any(|m| m.contains("tool version")));
        // A stat vote cmos without the generic vote cannot cross-check ge_spec6.
        let mut r = good;
        r.votes.retain(|v| v.id != "yosys_stat_generic");
        assert!(problems(b, &r)
            .iter()
            .any(|m| m.contains("without the generic")));
    }

    #[test]
    fn parse_refuses_garbage() {
        assert!(Record::parse("nope").is_err());
        assert!(Record::parse("{\n}\n").is_err());
        let b = &build_all().unwrap()[0];
        let text = sample(b).render().replace(SCHEMA, "other 9");
        assert!(Record::parse(&text).unwrap_err().contains("schema"));
        let text = sample(b)
            .render()
            .replace("\"outcome\": \"pass\", ", "\"outcome\" \"pass\", ");
        assert!(Record::parse(&text).is_err());
        let text = sample(b).render().replace("\"detail\": ", "\"d\": ");
        assert!(Record::parse(&text).is_err());
        let text = sample(b)
            .render()
            .replace("\"yosys\": \"Yosys 1\"", "yosys");
        assert!(Record::parse(&text).is_err());
    }

    #[test]
    fn units_match_hand_figures() {
        // 9,838 transistors and 229 flops: 2,459.5 + 1,526.7 = 3,986 GE; x 3.75 = 14,948 um2.
        assert_eq!(ge_cmos(9838, 229), Some(3986));
        assert_eq!(um2_cmos(9838, 229), Some(14948));
        // 229 x 5.5 + 1,329 x 2 = 3,917.5
        assert_eq!(ge_spec6(229, 1329), Some(3918));
        assert_eq!(ge_spec6(1, 0), Some(6), "5.5 rounds up");
    }

    #[test]
    fn the_unit_formulas_report_overflow_instead_of_panicking() {
        assert_eq!(ge_cmos(u64::MAX, 229), None);
        assert_eq!(ge_cmos(0, u64::MAX), None);
        assert_eq!(ge_cmos(u64::MAX / 3, 0), None, "the +6 overflows");
        assert_eq!(um2_cmos(u64::MAX, 1), None);
        assert_eq!(um2_cmos(u64::MAX / 3, 0), None, "the x5 overflows");
        assert_eq!(um2_cmos(0, u64::MAX), None);
        assert_eq!(ge_spec6(u64::MAX, 0), None);
        assert_eq!(ge_spec6(0, u64::MAX), None);
        assert_eq!(
            ge_spec6(u64::MAX / 11, u64::MAX / 4),
            None,
            "the sum overflows"
        );
    }

    #[test]
    fn a_tampered_receipt_with_huge_counts_is_a_problem_not_a_panic() {
        let b = &build_all().unwrap()[0];
        let good = sample(b);
        let huge = u64::MAX.to_string();
        // Each edit puts an astronomical number where Rust adds or multiplies it.
        let edits: [(&str, &str, String); 5] = [
            ("yosys_stat_generic", "comb=1300", format!("comb={huge}")),
            ("yosys_stat_cmos", "comb=1300", format!("comb={huge}")),
            (
                "yosys_stat_cmos",
                "transistors=9000",
                format!("transistors={huge}"),
            ),
            (
                "yosys_stat_cmos",
                "transistors=9000",
                "transistors=9223372036854775808".to_string(),
            ),
            (
                "yosys_stat_generic",
                "comb=1300",
                "comb=18446744073709551600".to_string(),
            ),
        ];
        for (id, from, to) in edits {
            let mut r = good.clone();
            let v = r.votes.iter_mut().find(|v| v.id == id).unwrap();
            assert!(v.detail.contains(from), "{id}: {from} not in {}", v.detail);
            v.detail = v.detail.replacen(from, &to, 1);
            let bad = problems(b, &r);
            assert!(!bad.is_empty(), "{id}: {to} must be caught");
        }
        // The generic comb that overflows the cross-vote ge_spec6 sum is caught too.
        let mut r = good;
        r.votes
            .iter_mut()
            .find(|v| v.id == "yosys_stat_generic")
            .unwrap()
            .detail = format!("cells=1 flops=229 comb={huge} kinds=AND:1");
        assert!(!problems(b, &r).is_empty());
    }

    #[test]
    fn clean_makes_a_line_safe() {
        assert_eq!(clean("a\"b\\c\nd\u{e9}"), "a'b/c d");
        assert_eq!(clean(&"x".repeat(900)).len(), 600);
        assert_eq!(
            header_hex("a\n// source hnlf-sha256:abc\n"),
            Some("abc".into())
        );
        assert_eq!(header_hex("a\nb\n"), None);
    }
}
