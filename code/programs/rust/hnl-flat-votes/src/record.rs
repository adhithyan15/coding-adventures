//! # The results record
//!
//! One JSON file per design under `results/`, written in one fixed layout (one value per line, so no
//! JSON parser is needed) and binding every outcome to the **exact bytes** Yosys read:
//!
//! ```json
//! {
//!   "schema": "hnl-flat-votes 1",
//!   "name": "alu",
//!   "role": "...",
//!   "hnlf_sha256": "<hex of the flat netlist, as the proofs' receipts cite it>",
//!   "hier_verilog_sha256": "...",
//!   "flat_verilog_sha256": "...",
//!   "script_sha256": "...",
//!   "mutants": "crossed_net swapped_binding dropped_cell",
//!   "mut_crossed_net_verilog_sha256": "...",     (and _script_sha256, for every mutant)
//!   "equiv_cells": "109",
//!   "structural_check": "109 cells, 0 flops, ...",
//!   "tools": { "yosys": "Yosys 0.33 ..." },
//!   "votes": { "yosys_equiv": {"outcome": "pass", "detail": "..."},
//!              "yosys_mutants": {"outcome": "pass", "detail": "..."} }
//! }
//! ```
//!
//! `check` compares every field except the free text of `tools` and the `detail`s with what the
//! current sources regenerate, and requires every outcome to be `pass`.

use hnl_flat::identity;

use crate::plan::{flat_file, hier_file, script_file, Plan};

/// The `schema` value.
pub const SCHEMA: &str = "hnl-flat-votes 1";

/// One vote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vote {
    /// `yosys_equiv` or `yosys_mutants`.
    pub id: String,
    /// `pass` or `fail`.
    pub outcome: String,
    /// Free text.
    pub detail: String,
}

/// A record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The fields that bind the record to bytes, in file order.
    pub fields: Vec<(String, String)>,
    /// Tool versions.
    pub tools: Vec<(String, String)>,
    /// The votes.
    pub votes: Vec<Vote>,
}

/// Lower-case hex SHA-256 (the digest the HNLF identity uses).
pub fn sha256_hex(bytes: &[u8]) -> String {
    identity(bytes)
        .trim_start_matches("hnlf-sha256:")
        .to_string()
}

/// Printable ASCII, no `"` and no `\`, at most 400 bytes.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '"' => '\'',
            '\\' => '/',
            c if (' '..='~').contains(&c) => c,
            _ => ' ',
        })
        .take(400)
        .collect::<String>()
        .trim()
        .to_string()
}

/// The binding fields a plan fixes.
pub fn fields(p: &Plan) -> Vec<(String, String)> {
    let real = &p.variants[0];
    let mutants: Vec<&str> = p
        .variants
        .iter()
        .filter_map(|v| v.tag.strip_prefix("mut_"))
        .collect();
    let mut v = vec![
        ("schema".into(), SCHEMA.into()),
        ("name".into(), p.name.clone()),
        ("role".into(), p.role.clone()),
        (
            "hnlf_sha256".into(),
            p.identity.trim_start_matches("hnlf-sha256:").to_string(),
        ),
        (
            "hier_verilog_sha256".into(),
            sha256_hex(p.hier_v.as_bytes()),
        ),
        (
            "flat_verilog_sha256".into(),
            sha256_hex(real.flat_v.as_bytes()),
        ),
        ("script_sha256".into(), sha256_hex(real.script.as_bytes())),
        ("mutants".into(), mutants.join(" ")),
        ("equiv_cells".into(), p.n_equiv.to_string()),
        ("structural_check".into(), p.structural.clone()),
    ];
    // Every mutant is bound by the bytes Yosys read for it, so changing how mutants are made
    // forces a new vote.
    for var in p.variants.iter().skip(1) {
        v.push((
            format!("{}_verilog_sha256", var.tag),
            sha256_hex(var.flat_v.as_bytes()),
        ));
        v.push((
            format!("{}_script_sha256", var.tag),
            sha256_hex(var.script.as_bytes()),
        ));
    }
    v
}

impl Record {
    /// The fixed layout.
    pub fn render(&self) -> String {
        let mut s = String::from("{\n");
        for (k, v) in &self.fields {
            s.push_str(&format!("  \"{k}\": \"{}\",\n", clean(v)));
        }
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
        let (mut fields, mut tools, mut votes) = (Vec::new(), Vec::new(), Vec::new());
        let mut section = 0u8; // 0 fields, 1 tools, 2 votes
        for line in &lines[1..lines.len() - 1] {
            let t = line.trim().trim_end_matches(',');
            match t {
                "\"tools\": {" => section = 1,
                "\"votes\": {" => section = 2,
                "}" => section = 0,
                _ => {
                    let rest = t
                        .strip_prefix('"')
                        .ok_or_else(|| format!("bad line `{t}`"))?;
                    let (key, value) = rest
                        .split_once("\": ")
                        .ok_or_else(|| format!("bad line `{t}`"))?;
                    match section {
                        0 | 1 => {
                            let v = value
                                .strip_prefix('"')
                                .and_then(|v| v.strip_suffix('"'))
                                .ok_or_else(|| format!("bad value in `{t}`"))?;
                            let kv = (key.to_string(), v.to_string());
                            if section == 0 {
                                fields.push(kv);
                            } else {
                                tools.push(kv);
                            }
                        }
                        _ => {
                            let inner = value
                                .strip_prefix("{\"outcome\": \"")
                                .and_then(|v| v.strip_suffix("\"}"))
                                .ok_or_else(|| format!("bad vote in `{t}`"))?;
                            let (outcome, detail) = inner
                                .split_once("\", \"detail\": \"")
                                .ok_or_else(|| format!("bad vote in `{t}`"))?;
                            votes.push(Vote {
                                id: key.to_string(),
                                outcome: outcome.to_string(),
                                detail: detail.to_string(),
                            });
                        }
                    }
                }
            }
        }
        Ok(Record {
            fields,
            tools,
            votes,
        })
    }
}

/// What is wrong with a committed record, held against the plan the current sources give.
pub fn problems(rec: &Record, p: &Plan) -> Vec<String> {
    let mut out = Vec::new();
    let want = fields(p);
    for (k, v) in &want {
        match rec.fields.iter().find(|(rk, _)| rk == k) {
            Some((_, rv)) if rv == &clean(v) => {}
            Some((_, rv)) => out.push(format!(
                "{}: {k} is {rv} in the record but the sources now give {}",
                p.name,
                clean(v)
            )),
            None => out.push(format!("{}: the record has no {k}", p.name)),
        }
    }
    if rec.fields.len() != want.len() {
        out.push(format!(
            "{}: the record has {} fields, expected {}",
            p.name,
            rec.fields.len(),
            want.len()
        ));
    }
    let expected_votes: &[&str] = if p.variants.len() > 1 {
        &["yosys_equiv", "yosys_mutants"]
    } else {
        &["yosys_equiv"]
    };
    let ids: Vec<&str> = rec.votes.iter().map(|v| v.id.as_str()).collect();
    if ids != expected_votes {
        out.push(format!(
            "{}: the record has votes {ids:?}, expected {expected_votes:?}",
            p.name
        ));
    }
    for v in &rec.votes {
        if v.outcome != "pass" {
            out.push(format!(
                "{}: vote {} is {}: {}",
                p.name, v.id, v.outcome, v.detail
            ));
        }
    }
    if rec.tools.iter().all(|(k, _)| k != "yosys") {
        out.push(format!("{}: the record names no Yosys version", p.name));
    }
    out
}

/// Every file `gen` writes for a plan, by name.
pub fn files(p: &Plan) -> Vec<(String, String)> {
    let mut v = vec![
        (hier_file(&p.name), p.hier_v.clone()),
        (format!("{}.vars", p.name), crate::plan::vars(p)),
    ];
    for var in &p.variants {
        v.push((flat_file(&p.name, &var.tag), var.flat_v.clone()));
        v.push((script_file(&p.name, &var.tag), var.script.clone()));
    }
    v
}
