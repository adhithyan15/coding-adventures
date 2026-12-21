//! # The evidence emitter: receipts in, assurance claim rows out (VER18 section 8.8, #20808)
//!
//! `gen` and `check` (`cli.rs`) prove things and write **receipts**: one line per obligation.
//! The release gate does not read receipts. It reads *claims*: an id, the method that reached
//! it, the rung, the assumptions the claim still rests on. This module is the translation,
//! and the translation is a pure function of the receipt text:
//!
//! ```text
//!   receipts/blocks.txt  --+
//!                          +--> parse --> rung + method + assumptions --> evidence/hw-claims.json
//!   receipts/top.txt    ---+
//!
//!   ca-assurance-report --check-hw-claims evidence/hw-claims.json \
//!       --repo-root <root> --package-dir . --receipts receipts/blocks.txt,receipts/top.txt
//!                                                                    (the reading side)
//! ```
//!
//! ## Why generated, and why from the receipts
//!
//! A hand-copied claim table drifts: somebody re-proves a block, the receipt changes, and the
//! table still says what it said. Here the manifest records the SHA-256 of each receipt it was
//! made from and every row is derived from a receipt line, so `check-evidence` (regenerate in
//! memory, compare byte for byte, the same rule as `check`) fails the moment the two disagree.
//! It does not re-solve anything: the receipts are themselves checked by `check` and
//! `check-top` in the same BUILD.
//!
//! ## What the manifest is worth, and the order that makes it worth that
//!
//! Neither this module nor the reader proves anything. The chain has three links, and each one
//! only holds for the two files named in [`RECEIPTS`]:
//!
//! ```text
//!   check, check-top     the two receipts are what a fresh proof run writes, byte for byte
//!   check-evidence       the manifest is the translation of those two receipts
//!   --check-hw-claims    the manifest equals those two receipts row for row (the reader is given
//!                        the same two names with --receipts; the manifest cannot name others)
//! ```
//!
//! Run out of order, or on other files, the last link says nothing about the hardware: a receipt
//! that `check` did not regenerate in the same run is only text. A release gate must therefore
//! run all four, in this order, on one checkout (the `BUILD` file does; the README has the lines).
//!
//! ## What a row says
//!
//! ```text
//!   method        enumerated           domain full        -> rung exhaustive
//!                 enumerated           domain restricted  -> rung tested
//!                 sat-drat             (miter, reset, refine)  -> rung checked
//!                 induction(1)         (invariant base/step)   -> rung checked
//!   cites         the rows a step claim or a refinement rests on; the row ranks
//!                 no higher than its weakest cited row (8.8)
//!   assumptions   catalogue ids from VER18 section 9.3, every one of them open
//! ```
//!
//! The label of a SAT row is `checked`, the word of VER18 section 2.4. The strongest word of the
//! ladder is never written: a DRAT certificate accepted by our own checker, over a CNF our own encoder
//! produced, is a `checked` result, and the two tool-trust ids stay open.
//!
//! ## What the manifest does not contain
//!
//! VER18 section 8.8 sketched a `certificate` of the form `drat:sha256:<digest of the DRAT>`.
//! That digest depends on `cdcl-sat`'s source (section 8.1), so a committed file holding it
//! would go red whenever the solver is edited. The certificate field here is the digest of the
//! obligation's **CNF** (`cnf:sha256:<hex>`), which the receipt already commits and which does
//! not depend on the solver. That a DRAT proof of that CNF was accepted is what `check`
//! establishes on every build; the manifest only says which obligation it was about.

use coding_adventures_sha256::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// The manifest schema name (read by `ca-assurance-report`).
pub const SCHEMA: &str = "hw-claims-v1";
/// The manifest, relative to the program directory.
pub const DEFAULT_MANIFEST: &str = "evidence/hw-claims.json";
/// The receipts the manifest is made from, in manifest order.
pub const RECEIPTS: [&str; 2] = ["receipts/blocks.txt", "receipts/top.txt"];

/// The ids of VER18 section 9, grouped the way section 9.3 groups them. Each row's list is a
/// union of groups; nothing is typed per row.
mod ids {
    /// Every row: the object the claim is about is the netlist, and the cell semantics are the
    /// Boolean functions.
    pub const BASE: [&str; 2] = ["gate.model.is-netlist", "gate.primitives.correct"];
    /// A SAT or induction row: the encoder, the checker, `from_netlist`, and the control.
    pub const SAT: [&str; 4] = [
        "tcb.bitblast.encoding-correct",
        "tcb.drat.checker-correct",
        "tcb.hnl.from-netlist-correct",
        "tcb.hw-proof.control-faithful",
    ];
    /// A sequential block: the cut model of flip-flops.
    pub const SEQUENTIAL: [&str; 3] = [
        "gate.reset.async-controls-state-independent",
        "gate.sequential.ideal-dff",
        "gate.single-clock-domain",
    ];
    /// A reset claim, and the environment of a refinement.
    pub const RESET: [&str; 1] = ["gate.reset.single-clock"];
    /// A refinement to the ISA model.
    pub const REFINE: [&str; 6] = [
        "gate.clocking.bounded-cycles-per-instruction",
        "gate.isa-equivalence",
        "gate.isa-model.matches-oracles",
        "gate.isa-model.rust-not-warrant",
        "gate.memory.abstraction",
        "gate.rom.latency-zero",
    ];
}

/// The modules with no state that the **reader** (`ca-assurance-report`) knows by name. It lists
/// only the Ingot-4 blocks, so for a G1 row the reader requires the sequential assumption ids
/// whatever the module is, and a row that omitted them would be refused. This program therefore
/// treats every G1 module as sequential: the combinational G1 blocks (the lane ALU, the decoder,
/// the lead decode, the reset-image pins) list three assumption ids they do not rest on
/// (`gate.reset.async-controls-state-independent`, `gate.sequential.ideal-dff`,
/// `gate.single-clock-domain`), which only makes a row look **more** conditional than it is,
/// the safe direction (VER18 9.3: a row may list more, never fewer).
const COMBINATIONAL: [&str; 0] = [];

/// A rung, as far as a receipt can reach. The derived order is the VER31 ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rung {
    /// A restricted enumeration.
    Tested,
    /// A bounded model check to N clocks.
    Bounded(u32),
    /// A full enumeration.
    Exhaustive,
    /// A DRAT certificate accepted by `drat-check`.
    Checked,
}

impl Rung {
    /// The spelling in the manifest.
    pub fn spelling(self) -> String {
        match self {
            Rung::Tested => "tested".to_string(),
            Rung::Bounded(n) => format!("bounded({n})"),
            Rung::Exhaustive => "exhaustive".to_string(),
            Rung::Checked => "checked".to_string(),
        }
    }
}

/// One receipt line, read back. Only the fields a claim row needs are kept; every field is
/// still validated, so a line that is not a receipt line is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptRow {
    /// `gate/<chip>/...`.
    pub id: String,
    /// The module the row is about.
    pub module: String,
    /// `enumerated`, `sat-drat` or `induction`.
    pub method: String,
    /// The induction depth.
    pub k: Option<u32>,
    /// `-`, `full` or `restricted:<ids>`.
    pub domain: String,
    /// The enumerated pattern count.
    pub cases: Option<u64>,
    /// The CNF digest of a SAT row.
    pub cnf: Option<String>,
    /// `no`, or the reason the miter collapsed; `-` for an enumeration.
    pub collapsed: String,
    /// The slice 2 kind, if any.
    pub kind: Option<String>,
    /// `bmc(N)`'s N.
    pub bounded: Option<u32>,
    /// The ids of the rows this row rests on.
    pub cites: Vec<String>,
    /// The invariant claim id, if any.
    pub inv: Option<String>,
    /// The reset claim id, if any.
    pub reset: Option<String>,
}

/// The fields of a claim line, in file order, between the id and the optional trailer.
const FIELDS: [&str; 25] = [
    "netlist",
    "module",
    "module-sha",
    "method",
    "k",
    "domain",
    "cases",
    "and",
    "vars",
    "clauses",
    "cnf",
    "spec",
    "abs",
    "iface",
    "inv",
    "reset",
    "env",
    "verdict",
    "collapsed",
    "control",
    "control-index",
    "conj-controls",
    "witness",
    "diff-start",
    "label",
];

/// A token of a receipt line: printable ASCII with no space, no `"` and no `\`, so every value
/// can be written into JSON as it is.
fn token_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 4096
        && s.bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

/// A value that is copied into the manifest: `[A-Za-z0-9_./:+-]`, 1 to 256 bytes. This is
/// the reader's rule (`ca-assurance-report`), so a row the emitter writes is one the reader can
/// accept, and a stray byte is refused here instead of reaching the JSON.
fn plain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b':' | b'+' | b'-')
        })
}

/// The kinds of row the trailer may name (VER18 section 8.2); a row without a trailer is a
/// `block`.
const KINDS: [&str; 8] = [
    "block",
    "reset",
    "reset-second-form",
    "invariant-base",
    "invariant-step",
    "bmc",
    "step-equiv",
    "refine",
];

/// Whether `method` may carry a row of `kind`: a block or step-equiv row is an enumeration or a
/// miter, an invariant row is an induction, every other kind is a miter.
fn kind_allows(kind: &str, method: &str) -> bool {
    match kind {
        "block" | "step-equiv" => matches!(method, "enumerated" | "sat-drat"),
        "invariant-base" | "invariant-step" => method == "induction",
        _ => method == "sat-drat",
    }
}

/// 64 lowercase hex digits.
fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `-` is "absent"; anything else is the value.
fn opt(s: &str) -> Option<String> {
    (s != "-").then(|| s.to_string())
}

/// A number field, or `-`: ASCII digits only, no sign and no leading zero (`007` and `+3` are
/// refused, so one number has one spelling).
fn num<T: std::str::FromStr>(what: &str, s: &str) -> Result<Option<T>, String> {
    if s == "-" {
        return Ok(None);
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) || s.is_empty() || (s.len() > 1 && s.starts_with('0'))
    {
        return Err(format!("{what} must be a plain number or -, not {s:?}"));
    }
    s.parse::<T>()
        .map(Some)
        .map_err(|_| format!("{what} must be a number or -, not {s:?}"))
}

/// Read one `claim` line. Fail closed: the fields must be exactly the ones of VER18 section
/// 8.2, in order, with the optional trailer `kind`, `bounded`, `cites` all present or all absent.
pub fn parse_row(line: &str) -> Result<ReceiptRow, String> {
    let words: Vec<&str> = line.split(' ').collect();
    if let Some(w) = words.iter().find(|w| !token_ok(w)) {
        return Err(format!(
            "a receipt line has a bad token {:?}",
            w.escape_debug().to_string()
        ));
    }
    if words.first() != Some(&"claim") || words.len() < 2 {
        return Err("a receipt row must start with `claim <id>`".to_string());
    }
    let id = words[1].to_string();
    let rest = &words[2..];
    let head = FIELDS.len() * 2;
    let trailer = match rest.len() {
        n if n == head => false,
        n if n == head + 6 => true,
        n => {
            return Err(format!(
                "{id}: {n} words after the id, not {head} or {}",
                head + 6
            ))
        }
    };
    let mut got: BTreeMap<&str, &str> = BTreeMap::new();
    for (pair, name) in rest
        .chunks(2)
        .zip(FIELDS.iter().chain(["kind", "bounded", "cites"].iter()))
    {
        if pair[0] != *name {
            return Err(format!("{id}: expected field {name}, found {}", pair[0]));
        }
        got.insert(name, pair[1]);
    }
    let f = |k: &str| got[k];
    let method = f("method").to_string();
    if !matches!(method.as_str(), "enumerated" | "sat-drat" | "induction") {
        return Err(format!("{id}: unknown method {method:?}"));
    }
    let kind_name = if trailer { f("kind") } else { "block" };
    if !kind_allows(kind_name, &method) {
        return Err(format!(
            "{id}: a {kind_name} row cannot use the method {method}"
        ));
    }
    let verdict = f("verdict");
    let verdict_ok = match method.as_str() {
        "enumerated" => verdict == "enumerated-equal",
        _ => verdict == "unsat",
    };
    if !verdict_ok {
        return Err(format!(
            "{id}: verdict {verdict:?} does not fit method {method}"
        ));
    }
    let cnf = opt(f("cnf"));
    if let Some(c) = &cnf {
        if !is_hex64(c) {
            return Err(format!("{id}: cnf is not 64 hex digits"));
        }
    }
    if (method == "enumerated") == cnf.is_some() {
        return Err(format!(
            "{id}: an enumeration has no cnf and a SAT row has one"
        ));
    }
    let domain = f("domain").to_string();
    if !(domain == "-" || domain == "full" || domain.starts_with("restricted:")) {
        return Err(format!(
            "{id}: domain {domain:?} is not -, full or restricted:..."
        ));
    }
    let k = num::<u32>("k", f("k")).map_err(|e| format!("{id}: {e}"))?;
    let cases = num::<u64>("cases", f("cases")).map_err(|e| format!("{id}: {e}"))?;
    if method == "enumerated" && cases.is_none_or(|n| n == 0) {
        return Err(format!("{id}: an enumeration needs a positive case count"));
    }
    let id_ok = plain(&id);
    if !id_ok || !plain(f("module")) || (domain != "-" && !plain(&domain)) {
        return Err(format!(
            "{id}: the id, module or domain is not a plain token ([A-Za-z0-9_./:+-], at most 256 bytes)"
        ));
    }
    if f("collapsed") != "-" && !plain(f("collapsed")) {
        return Err(format!("{id}: collapsed is not a plain token"));
    }
    for name in ["inv", "reset"] {
        if f(name) != "-" && !plain(f(name)) {
            return Err(format!("{id}: {name} is not a plain token"));
        }
    }
    let (kind, bounded, cites) = if trailer {
        let cites = match f("cites") {
            "-" => Vec::new(),
            list => list.split(',').map(str::to_string).collect(),
        };
        let kind = f("kind");
        if !KINDS.contains(&kind) {
            return Err(format!("{id}: unknown kind {kind:?}"));
        }
        if let Some(c) = cites.iter().find(|c: &&String| !plain(c)) {
            return Err(format!("{id}: cite {c:?} is not a plain token"));
        }
        let bounded = num::<u32>("bounded", f("bounded")).map_err(|e| format!("{id}: {e}"))?;
        // `bounded` is the bmc row's N, at least 1, and only a bmc row has one.
        if (kind == "bmc") != bounded.is_some_and(|n| n >= 1)
            || (kind != "bmc" && bounded.is_some())
        {
            return Err(format!(
                "{id}: kind bmc needs bounded N >= 1, and no other kind may carry bounded"
            ));
        }
        (Some(kind.to_string()), bounded, cites)
    } else {
        (None, None, Vec::new())
    };
    Ok(ReceiptRow {
        id,
        module: f("module").to_string(),
        method,
        k,
        domain,
        cases,
        cnf,
        collapsed: f("collapsed").to_string(),
        kind,
        bounded,
        cites,
        inv: opt(f("inv")),
        reset: opt(f("reset")),
    })
}

/// Read a whole receipt: `hw-proof 1`, `chip <c>`, `budget ...`, `enum-bits <n>`, the claim
/// lines, `end`, and nothing after it. Returns the chip and the rows.
pub fn parse_receipt(text: &str) -> Result<(String, Vec<ReceiptRow>), String> {
    let Some(body) = text.strip_suffix('\n') else {
        return Err("a receipt ends with a newline".to_string());
    };
    let lines: Vec<&str> = body.split('\n').collect();
    if lines.len() < 5 || lines[0] != "hw-proof 1" || lines[lines.len() - 1] != "end" {
        return Err("not a hw-proof 1 receipt (header or `end` missing)".to_string());
    }
    let chip = lines[1]
        .strip_prefix("chip ")
        .filter(|c| token_ok(c))
        .ok_or("the second line must be `chip <name>`")?;
    if !lines[2].starts_with("budget ") || !lines[3].starts_with("enum-bits ") {
        return Err("the budget and enum-bits lines are missing".to_string());
    }
    let rows = lines[4..lines.len() - 1]
        .iter()
        .map(|l| parse_row(l))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((chip.to_string(), rows))
}

/// The rung of a row on its own method (VER18 2.4), before citations.
fn own_rung(r: &ReceiptRow) -> Rung {
    match (r.method.as_str(), r.domain.as_str()) {
        ("enumerated", "full") => Rung::Exhaustive,
        ("enumerated", _) => Rung::Tested,
        _ => r.bounded.map_or(Rung::Checked, Rung::Bounded),
    }
}

/// The kind a row has: the trailer's, or `block` for a row without one.
fn kind_of(r: &ReceiptRow) -> &str {
    r.kind.as_deref().unwrap_or("block")
}

/// The citation closure of one row. Only a `step-equiv` and a `refine` row cite; they cite
/// exactly the rows they rest on, all about the citing row's own module and chip: each
/// invariant base together with its step (the same id up to `/base` and `/step`), and one reset
/// row (`reset` for a step-equiv, `reset-second-form` for a refine). A row of any other kind
/// cites nothing. This is the same rule the reader holds a manifest to, written again here.
fn closure(
    r: &ReceiptRow,
    rows: &[ReceiptRow],
    index: &BTreeMap<&str, usize>,
) -> Result<(), String> {
    let kind = kind_of(r);
    let citing = matches!(kind, "step-equiv" | "refine");
    if citing == r.cites.is_empty() {
        return Err(format!(
            "{}: a {kind} row {} cite the rows it rests on",
            r.id,
            if citing { "must" } else { "must not" }
        ));
    }
    if !citing {
        return Ok(());
    }
    let want_reset = if kind == "refine" {
        "reset-second-form"
    } else {
        "reset"
    };
    let chip = |s: &str| s.splitn(3, '/').take(2).collect::<Vec<_>>().join("/");
    let (mut bases, mut steps, mut resets) = (BTreeSet::new(), BTreeSet::new(), 0);
    for c in &r.cites {
        let &j = index
            .get(c.as_str())
            .ok_or_else(|| format!("{} cites {c}, which is not a row", r.id))?;
        let cited = &rows[j];
        if cited.module != r.module || chip(c) != chip(&r.id) {
            return Err(format!(
                "{} cites {c}, which is about another module or chip",
                r.id
            ));
        }
        let stem = c.rsplit_once('/').map_or("", |(a, _)| a).to_string();
        match kind_of(cited) {
            "invariant-base" => {
                bases.insert(stem);
            }
            "invariant-step" => {
                steps.insert(stem);
            }
            k if k == want_reset => resets += 1,
            k => {
                return Err(format!(
                    "{} cites {c}, a {k} row, which a {kind} row does not rest on",
                    r.id
                ))
            }
        }
    }
    if bases.is_empty() || bases != steps || resets != 1 {
        return Err(format!(
            "{}: a {kind} row must cite each invariant base with its step and exactly one {want_reset} row",
            r.id
        ));
    }
    Ok(())
}

/// The rung of every row, citations resolved: a row that cites ranks no higher than its weakest
/// cited row, a cited row must exist and must cite nothing itself, a row that names an `inv`
/// or a `reset` but cites nothing is `tested` (it rests on rows it cannot see), and ids are
/// unique. Any violation is an error here, not a quiet downgrade: a receipt that breaks these
/// rules is not one `gen` wrote.
pub fn rungs(rows: &[ReceiptRow]) -> Result<Vec<Rung>, String> {
    let mut index = BTreeMap::new();
    for (k, r) in rows.iter().enumerate() {
        if index.insert(r.id.as_str(), k).is_some() {
            return Err(format!("row id {} is used twice", r.id));
        }
    }
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        closure(r, rows, &index)?;
        let mut rung = own_rung(r);
        if (r.inv.is_some() || r.reset.is_some()) && r.cites.is_empty() {
            return Err(format!(
                "{} names an inv or a reset but cites nothing",
                r.id
            ));
        }
        for c in &r.cites {
            let &j = index
                .get(c.as_str())
                .ok_or_else(|| format!("{} cites {c}, which is not a row", r.id))?;
            if !rows[j].cites.is_empty() {
                return Err(format!("{} cites {c}, which itself cites", r.id));
            }
            rung = rung.min(own_rung(&rows[j]));
        }
        out.push(rung);
    }
    Ok(out)
}

/// The catalogue ids a row rests on (VER18 section 9.3), sorted and unique.
pub fn assumptions(r: &ReceiptRow) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = ids::BASE.to_vec();
    let sequential = !COMBINATIONAL.contains(&r.module.as_str());
    if r.method != "enumerated" {
        v.extend(ids::SAT);
    }
    if sequential {
        v.extend(ids::SEQUENTIAL);
    }
    match r.kind.as_deref() {
        Some("reset" | "reset-second-form") => v.extend(ids::RESET),
        Some("refine") => {
            v.extend(ids::RESET);
            v.extend(ids::REFINE);
        }
        _ => {}
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// The method as the issue spells it: `induction(k)` carries its depth.
fn method_spelling(r: &ReceiptRow) -> Result<String, String> {
    match r.method.as_str() {
        "induction" => {
            r.k.filter(|k| *k >= 1)
                .map(|k| format!("induction({k})"))
                .ok_or_else(|| format!("{}: an induction row needs k >= 1", r.id))
        }
        m => Ok(m.to_string()),
    }
}

/// `["a","b"]` on one line, or `[]`.
fn json_list<S: AsRef<str>>(items: &[S]) -> String {
    let inner: Vec<String> = items
        .iter()
        .map(|s| format!("\"{}\"", s.as_ref()))
        .collect();
    format!("[{}]", inner.join(", "))
}

/// Render the manifest from receipts given as `(path, text)` pairs, in the order given.
///
/// Deterministic: no map is iterated in hash order, no clock or random value is read. Every
/// string written is a validated token, so nothing needs escaping.
pub fn manifest_text(receipts: &[(&str, &str)]) -> Result<String, String> {
    if receipts.is_empty() {
        return Err("no receipts".to_string());
    }
    let mut chip: Option<String> = None;
    let mut out = String::new();
    let mut files = Vec::new();
    let mut claims: Vec<String> = Vec::new();
    for (path, text) in receipts {
        if !token_ok(path) {
            return Err(format!("the receipt path {path:?} is not a plain token"));
        }
        let (c, rows) = parse_receipt(text).map_err(|e| format!("{path}: {e}"))?;
        if *chip.get_or_insert_with(|| c.clone()) != c {
            return Err(format!("{path}: the receipts are for different chips"));
        }
        let ranks = rungs(&rows).map_err(|e| format!("{path}: {e}"))?;
        files.push(format!(
            "    {{\"file\": \"{path}\", \"sha256\": \"{}\"}}",
            sha256_hex(text.as_bytes())
        ));
        for (r, rung) in rows.iter().zip(ranks) {
            claims.push(claim_json(path, r, rung)?);
        }
    }
    let chip = chip.unwrap_or_default();
    writeln!(out, "{{").map_err(|e| e.to_string())?;
    writeln!(out, "  \"schema\": \"{SCHEMA}\",").map_err(|e| e.to_string())?;
    writeln!(out, "  \"chip\": \"{chip}\",").map_err(|e| e.to_string())?;
    writeln!(out, "  \"receipts\": [\n{}\n  ],", files.join(",\n")).map_err(|e| e.to_string())?;
    writeln!(out, "  \"claims\": [\n{}\n  ]\n}}", claims.join(",\n")).map_err(|e| e.to_string())?;
    Ok(out)
}

/// One claim row of the manifest.
fn claim_json(path: &str, r: &ReceiptRow, rung: Rung) -> Result<String, String> {
    let method = method_spelling(r)?;
    let mut cites = r.cites.clone();
    cites.sort();
    // The enumeration and the SAT row differ in what they leave behind. `parse_row` guarantees
    // that exactly the SAT rows carry a CNF digest and that an enumeration has a case count.
    let (exhaustive, proof) = match &r.cnf {
        None => {
            let cases = r.cases.unwrap_or_default();
            let domain = if r.domain == "full" {
                ", \"domain\": \"full\""
            } else {
                ""
            };
            (
                format!("{{\"cases\": {cases}, \"status\": \"pass\"{domain}}}"),
                "null".to_string(),
            )
        }
        Some(cnf) => {
            let label = r
                .bounded
                .map_or_else(|| "checked".to_string(), |n| format!("bounded({n})"));
            let kind = if r.collapsed == "no" {
                "miter"
            } else {
                "trivial-miter"
            };
            (
                "null".to_string(),
                format!(
                    "{{\"label\": \"{label}\", \"certificate\": \"cnf:sha256:{cnf}\", \"certificate_kind\": \"{kind}\"}}"
                ),
            )
        }
    };
    Ok(format!(
        "    {{\n      \"id\": \"{id}\",\n      \"symbol\": \"{symbol}\",\n      \"receipt\": \"{path}\",\n      \"kind\": \"{kind}\",\n      \"method\": \"{method}\",\n      \"domain\": \"{domain}\",\n      \"rung\": \"{rung}\",\n      \"cites\": {cites},\n      \"assumptions\": {assume},\n      \"exhaustive\": {exhaustive},\n      \"proof\": {proof},\n      \"evidence\": [\"{id}\"]\n    }}",
        id = r.id,
        symbol = r.module,
        kind = r.kind.as_deref().unwrap_or("block"),
        domain = r.domain,
        rung = rung.spelling(),
        cites = json_list(&cites),
        assume = json_list(&assumptions(r)),
    ))
}

/// Compare a committed manifest with a regenerated one, byte for byte. The message names the
/// first differing line, clipped, so a hostile file cannot shape it.
pub fn compare(committed: &str, regenerated: &str) -> Result<(), String> {
    if committed == regenerated {
        return Ok(());
    }
    let clip = |s: &str| -> String {
        s.chars()
            .take(80)
            .collect::<String>()
            .escape_debug()
            .to_string()
    };
    let a: Vec<&str> = committed.split('\n').collect();
    let b: Vec<&str> = regenerated.split('\n').collect();
    let first = (0..a.len().max(b.len()))
        .find(|&i| a.get(i) != b.get(i))
        .unwrap_or(0);
    Err(format!(
        "the evidence manifest is stale: line {} differs; committed {:?}, regenerated {:?}; run `ingotg1-proofs gen-evidence`",
        first + 1,
        clip(a.get(first).copied().unwrap_or("<end of file>")),
        clip(b.get(first).copied().unwrap_or("<end of file>"))
    ))
}

#[cfg(test)]
mod tests {
    use super::{plain, token_ok};

    /// `plain` is the reader's charset rule on its own: `token_ok` already keeps `"` and `\` out
    /// of every receipt word, so only a direct call can show that `plain` refuses them as well.
    #[test]
    fn plain_is_the_readers_charset_with_the_readers_cap() {
        assert!(plain("gate/ingotg1/alu:x+y-z_1.2"));
        for bad in ["", "a b", "a\"b", "a\\b", "a,b", "\u{e9}", "a\nb"] {
            assert!(!plain(bad), "{bad:?} was accepted");
        }
        assert!(plain(&"a".repeat(256)));
        assert!(!plain(&"a".repeat(257)));
        assert!(!token_ok("a\"b") && !token_ok("a\\b") && !token_ok("a b"));
        assert!(!token_ok("") && token_ok(&"a".repeat(4096)) && !token_ok(&"a".repeat(4097)));
    }
}
