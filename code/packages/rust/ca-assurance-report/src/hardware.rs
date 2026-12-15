//! # Hardware claim rows (VER18 section 8.8, issue #20808)
//!
//! The assurance gate was built around Warrant packages: its claims come from a Warrant spec and
//! the `evidence/*-manifest.json` files a test run writes. The hardware proofs of `hw-proof`
//! (VER18) are a second kind of evidence. They leave a *receipt* (one line per obligation:
//! an enumeration, a SAT miter with a DRAT certificate, one half of an induction), and a chip
//! client turns the receipt into one **claim row** per line: `evidence/hw-claims.json`.
//!
//! This module is the reading side. It takes that file and answers three questions, failing
//! closed on every doubt:
//!
//! 1. Does every row **say only what its method can reach**? The ladder of VER31 section 4 is
//!    `tested < bounded(N) < exhaustive < checked < proved`, and the mapping from a method to a
//!    rung is fixed by VER18 section 2.4:
//!
//!    ```text
//!      method                          what it leaves                       rung
//!      -----------------------------   ----------------------------------   ------------
//!      enumerated, domain full         every input pattern was evaluated    exhaustive
//!      enumerated, restricted domain   a subset of the patterns             tested
//!      sat-drat                        UNSAT miter, DRAT accepted by        checked
//!                                      our own `drat-check`
//!      induction(k)                    base and step of an invariant        checked
//!      bmc(N)  (a sat-drat use)        nothing past N clocks                bounded(N)
//!    ```
//!
//!    A SAT result checked by *our own* DRAT checker is `checked`, never `proved`: the checker
//!    and the CNF encoder are tools we wrote, and the catalogue ids `tcb.drat.checker-correct`
//!    and `tcb.bitblast.encoding-correct` stay open. The word `proved` is not representable
//!    here: no rung variant is stronger than [`Rung::Checked`], and a manifest that spells the
//!    word in a rung, label, method or kind is refused.
//! 2. Does every **assumption id** a row lists exist? An id is accepted if it is in the signed
//!    VER13 catalogue (`catalogue-v1.json`) or in an *unsigned proposal*
//!    ([`PROPOSAL_PATH`]). A proposal id is never discharged: it is reported as an open,
//!    unsigned assumption, so the report cannot show a row as resting on less than it does.
//!    Signing an id (adding it to the catalogue and the bucket file) is an owner action.
//! 3. Is the **rung the manifest states the rung this module computes**? The emitter computes a
//!    rung from the receipt; this module recomputes it from the row's own fields (method,
//!    domain, proof block, cited rows) with separate code, and refuses a manifest where the two
//!    differ. That is what makes a hand-edited rung or method detectable.
//!
//! A row that cites other rows (a step claim under an invariant, a refinement) is ranked no
//! higher than its weakest cited row, as VER18 section 8.8 requires.
//!
//! ## What this module does not do, and what its answer therefore depends on
//!
//! It does not re-run any proof. It reads what the emitter wrote, holds it to the ladder, and
//! holds it to the receipt files ([`crate::hardware_receipts`]). A receipt file is only text:
//! what makes it true is the chip client regenerating it byte for byte, re-solving every SAT
//! instance and re-checking every DRAT proof (`ingot4-proofs check` for `receipts/blocks.txt`,
//! `check-cpu` for `receipts/cpu.txt`).
//!
//! ```text
//!   check, check-cpu          re-prove; receipts/{blocks,cpu}.txt equal byte for byte
//!        |
//!        v   the same two files, named by the caller, never by the manifest
//!   --check-hw-claims ... --receipts receipts/blocks.txt,receipts/cpu.txt
//!                             manifest == those receipts, row for row; ladder; assumptions
//! ```
//!
//! So the guarantee of [`check_hw_claims_at`] is conditional: **the receipt files it is given
//! are exactly the files `check` and `check-cpu` regenerated, in the same run, on the same
//! checkout.** That is why the receipt set is *pinned by the caller*. A manifest that could name
//! its own receipt files could point at a sibling file no proof run ever regenerates, or list
//! fewer files and drop rows; both are refused, because the manifest's list must equal the
//! pinned one and every row of every pinned receipt must appear. A release gate must run, in
//! order: `check`, `check-cpu`, `check-evidence`, then this reader with `--repo-root`,
//! `--package-dir` and `--receipts` set to the two files above (the chip client's `BUILD` does).
//! Running this reader alone proves nothing about the hardware.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use crate::catalogue::{is_hex64, is_id, Catalogue, CatalogueSet, STACK_LAYERS};
use crate::hardware_receipts::{manifest_brick_cites, CiteLabel};
use crate::json::JsonValue;

/// The schema name a hardware claim manifest declares.
pub const HW_SCHEMA: &str = "hw-claims-v1";
/// The schema name of an unsigned id proposal.
pub const PROPOSAL_SCHEMA: &str = "ver13-proposed-ids-v1";
/// Where the unsigned proposal for the hardware ids lives, relative to the repository root.
pub const PROPOSAL_PATH: &str = "code/assumptions/ingot4-ids.proposed.json";
/// The largest manifest or proposal file read (the real manifest is under 100 KiB).
pub const MAX_HW_BYTES: u64 = 1 << 20;
/// The largest receipt file read (the real ones are under 200 KiB).
pub const MAX_RECEIPT_BYTES: u64 = 4 << 20;
/// The tool-trust ids every certificate-backed row rests on. The release gate adds the same ids
/// itself (`ALWAYS_ASSUMED` in `release_gate.py`); a row that omits them is refused so the
/// manifest is honest on its own.
pub const OPEN_TCB: [&str; 2] = ["tcb.bitblast.encoding-correct", "tcb.drat.checker-correct"];

/// A refusal, with a reason that names the row or field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HwError(pub String);

impl fmt::Display for HwError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Shorthand: refuse with a message.
fn bad<T>(msg: impl Into<String>) -> Result<T, HwError> {
    Err(HwError(msg.into()))
}

/// The rung of a row on the VER31 ladder, as far as hardware evidence can climb.
///
/// The derived order is the ladder: `Tested < Bounded(a) < Bounded(b) (a < b) < Exhaustive <
/// Checked`. There is deliberately no `Proved`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rung {
    /// Sampled inputs, or a restricted enumeration.
    Tested,
    /// A bounded model check to N clocks.
    Bounded(u32),
    /// The whole finite domain was evaluated.
    Exhaustive,
    /// A DRAT certificate accepted by our own checker.
    Checked,
}

impl fmt::Display for Rung {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rung::Tested => f.write_str("tested"),
            Rung::Bounded(n) => write!(f, "bounded({n})"),
            Rung::Exhaustive => f.write_str("exhaustive"),
            Rung::Checked => f.write_str("checked"),
        }
    }
}

/// How a row's obligation was discharged (VER18 section 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Every input pattern evaluated.
    Enumerated,
    /// A SAT miter, UNSAT, DRAT accepted.
    SatDrat,
    /// One obligation (base or step) of a k-induction.
    Induction(u32),
}

impl Method {
    /// Parse the manifest spelling: `enumerated`, `sat-drat`, `induction(k)`.
    fn parse(s: &str) -> Result<Method, HwError> {
        match s {
            "enumerated" => Ok(Method::Enumerated),
            "sat-drat" => Ok(Method::SatDrat),
            _ => {
                let k = s
                    .strip_prefix("induction(")
                    .and_then(|t| t.strip_suffix(')'))
                    .and_then(pos_int);
                match k {
                    Some(k) => Ok(Method::Induction(k)),
                    None => bad(format!("unknown method {s:?}")),
                }
            }
        }
    }

    /// The manifest spelling.
    pub fn spelling(self) -> String {
        match self {
            Method::Enumerated => "enumerated".to_string(),
            Method::SatDrat => "sat-drat".to_string(),
            Method::Induction(k) => format!("induction({k})"),
        }
    }
}

/// A positive integer written the one way: ASCII digits, no sign, no leading zero, fits `u32`.
/// So `bounded(0)`, `bounded(007)` and `induction(01)` are not spellings of anything.
pub(crate) fn pos_int(t: &str) -> Option<u32> {
    if t.is_empty() || t.starts_with('0') || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse().ok()
}

/// One row, read and held to the ladder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HwClaim {
    /// The evidence id, `gate/<chip>/...`.
    pub id: String,
    /// The module the row is about.
    pub symbol: String,
    /// The method that reached the rung.
    pub method: Method,
    /// The rung this module computed (equal to the one the manifest states).
    pub rung: Rung,
    /// The rows this row rests on, sorted.
    pub cites: Vec<String>,
    /// Every assumption id the row lists, sorted. All are open: a row carries no discharge.
    pub assumptions: Vec<String>,
    /// The subset of `assumptions` that is only an unsigned proposal.
    pub unsigned: Vec<String>,
}

/// The checked manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HwReport {
    /// The chip name.
    pub chip: String,
    /// The rows, in manifest order.
    pub claims: Vec<HwClaim>,
    /// The chip's citations of bricks (ING05 2.5), in manifest order; empty for a chip that
    /// cites none (the Ingot-4 manifests).
    pub brick_cites: Vec<HwBrickCite>,
}

/// One citation of a brick claim, as the report shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HwBrickCite {
    /// Brick name.
    pub name: String,
    /// `N` of `v<N>`.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// **pinned** or **re-run** (VER18 8.8, K1b).
    pub label: crate::hardware_receipts::CiteLabel,
    /// The obligations relied on.
    pub relies: Vec<String>,
    /// How many rows the claim lists (`relies.len()` of them are relied on).
    pub requires: usize,
    /// No higher than the weakest relied row (VER18 8.8).
    pub rung: Rung,
}

impl HwReport {
    /// How many rows sit at each rung, ordered up the ladder.
    pub fn rung_counts(&self) -> BTreeMap<Rung, usize> {
        let mut m = BTreeMap::new();
        for c in &self.claims {
            *m.entry(c.rung).or_insert(0) += 1;
        }
        m
    }

    /// Every unsigned proposal id any row lists, sorted and unique.
    pub fn unsigned_ids(&self) -> BTreeSet<&str> {
        self.claims
            .iter()
            .flat_map(|c| c.unsigned.iter().map(String::as_str))
            .collect()
    }

    /// The report as text: one line per row, then the totals. Deterministic.
    ///
    /// ```text
    ///   gate/ingot4/alu/miter | sat-drat | checked | cites 0 | open 8 (unsigned 2)
    /// ```
    pub fn render(&self) -> String {
        let mut out = format!(
            "hardware claims of chip {}: {} rows\n",
            self.chip,
            self.claims.len()
        );
        for c in &self.claims {
            out.push_str(&format!(
                "{} | {} | {} | cites {} | open {} (unsigned {})\n",
                c.id,
                c.method.spelling(),
                c.rung,
                c.cites.len(),
                c.assumptions.len(),
                c.unsigned.len()
            ));
        }
        for b in &self.brick_cites {
            out.push_str(&format!(
                "brick-cite {} v{} params {} | label {} (claimed) | {} | relies {}/{}\n",
                b.name,
                b.version,
                b.params,
                b.label.spelling(),
                b.rung,
                b.relies.len(),
                b.requires
            ));
        }
        if !self.brick_cites.is_empty() {
            let count = |l| self.brick_cites.iter().filter(|b| b.label == l).count();
            out.push_str(&format!(
                "brick citations: pinned {}, re-run {}\n",
                count(CiteLabel::Pinned),
                count(CiteLabel::ReRun)
            ));
        }
        let rungs: Vec<String> = self
            .rung_counts()
            .iter()
            .map(|(r, n)| format!("{r} {n}"))
            .collect();
        out.push_str(&format!("rungs: {}\n", rungs.join(", ")));
        let unsigned: Vec<&str> = self.unsigned_ids().into_iter().collect();
        out.push_str(&format!(
            "unsigned proposal ids in use: {} ({})\n",
            unsigned.len(),
            unsigned.join(", ")
        ));
        out.push_str("no row is above checked: the tool-trust ids stay open\n");
        out
    }
}

// ---------------------------------------------------------------------------
// The unsigned proposal
// ---------------------------------------------------------------------------

/// What the proposal says about one id. It never says "discharged".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedId {
    /// The VER31 bucket the proposal asks for (`a`, `b` or `c`).
    pub bucket: String,
    /// Whether the proposal asks for a floor entry.
    pub floor: bool,
}

/// The ids of an unsigned proposal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proposal {
    /// Proposed id to what is proposed for it.
    pub ids: BTreeMap<String, ProposedId>,
}

/// Read an object member that must be a string.
fn str_of<'a>(o: &'a JsonValue, key: &str, what: &str) -> Result<&'a str, HwError> {
    match o.get(key).and_then(JsonValue::as_str) {
        Some(s) => Ok(s),
        None => bad(format!("{what}: `{key}` must be a string")),
    }
}

/// Whether `o` is an object with no member outside `allowed`.
pub(crate) fn only_keys_ok(o: &JsonValue, allowed: &[&str]) -> bool {
    only_keys(o, allowed, "").is_ok()
}

/// Refuse any member of `o` outside `allowed` (fail closed: a stray field is never ignored).
fn only_keys(o: &JsonValue, allowed: &[&str], what: &str) -> Result<(), HwError> {
    let Some(map) = o.as_object() else {
        return bad(format!("{what} must be an object"));
    };
    match map.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => bad(format!("{what}: unknown field {k:?}")),
        None => Ok(()),
    }
}

/// Parse the unsigned proposal and hold it to its rules:
///
/// * the schema is [`PROPOSAL_SCHEMA`] and `decided_by` starts with `PROPOSED` (the file says it
///   is unsigned);
/// * an id is a VER13 id, listed once, and **not already in the catalogue** (a signed id must
///   leave the proposal);
/// * `status` is `assumed` or `floor`; the proposal can never say `discharged`;
/// * `bucket` is `a`, `b` or `c`; `layer` is a stack layer.
pub fn parse_proposal(text: &str, catalogue: &Catalogue) -> Result<Proposal, HwError> {
    let doc = JsonValue::parse(text).map_err(|e| HwError(format!("proposal: {e}")))?;
    only_keys(
        &doc,
        &["schema", "decided_by", "note", "assumptions"],
        "proposal",
    )?;
    if str_of(&doc, "schema", "proposal")? != PROPOSAL_SCHEMA {
        return bad(format!("proposal: schema must be {PROPOSAL_SCHEMA}"));
    }
    if !str_of(&doc, "decided_by", "proposal")?.starts_with("PROPOSED") {
        return bad("proposal: decided_by must say PROPOSED (an unsigned file)");
    }
    let Some(items) = doc.get("assumptions").and_then(JsonValue::as_array) else {
        return bad("proposal: `assumptions` must be an array");
    };
    let mut ids = BTreeMap::new();
    for item in items {
        only_keys(
            item,
            &[
                "id",
                "layer",
                "kind",
                "status",
                "bucket",
                "floor",
                "title",
                "statement",
                "depends_on",
                "discharge_plan",
                "used_by",
            ],
            "proposal entry",
        )?;
        let id = str_of(item, "id", "proposal entry")?;
        if !is_id(id) {
            return bad(format!("proposal: {id:?} is not a VER13 id"));
        }
        if catalogue.get(id).is_some() {
            return bad(format!(
                "proposal: {id} is already in the signed catalogue; remove it from the proposal"
            ));
        }
        let status = str_of(item, "status", id)?;
        if !matches!(status, "assumed" | "floor") {
            return bad(format!(
                "proposal: {id} has status {status:?}; a proposal can only be assumed or floor"
            ));
        }
        let bucket = str_of(item, "bucket", id)?;
        if !matches!(bucket, "a" | "b" | "c") {
            return bad(format!("proposal: {id} has bucket {bucket:?}"));
        }
        let layer = str_of(item, "layer", id)?;
        if !STACK_LAYERS.contains(&layer) {
            return bad(format!("proposal: {id} has layer {layer:?}"));
        }
        let Some(floor) = item.get("floor").and_then(JsonValue::as_bool) else {
            return bad(format!("proposal: {id}: `floor` must be a boolean"));
        };
        if ids
            .insert(
                id.to_string(),
                ProposedId {
                    bucket: bucket.to_string(),
                    floor,
                },
            )
            .is_some()
        {
            return bad(format!("proposal: {id} is listed twice"));
        }
    }
    Ok(Proposal { ids })
}

// ---------------------------------------------------------------------------
// The manifest
// ---------------------------------------------------------------------------

/// The `kind` values a row may carry (the receipt's `kind`, or `block` for a slice-1 row).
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

/// The kinds that must cite the rows they rest on (VER18 section 8.8).
const CITING_KINDS: [&str; 2] = ["step-equiv", "refine"];

/// A token as it appears in an id or a symbol: `[A-Za-z0-9_./:+-]`, 1 to 256 bytes.
fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b':' | b'+' | b'-')
        })
}

/// A list of strings, each a token.
fn token_list(v: &JsonValue, what: &str) -> Result<Vec<String>, HwError> {
    let Some(items) = v.as_array() else {
        return bad(format!("{what} must be an array"));
    };
    items
        .iter()
        .map(|i| match i.as_str() {
            Some(s) if is_token(s) => Ok(s.to_string()),
            _ => bad(format!("{what} must hold only plain tokens")),
        })
        .collect()
}

/// The parts of a row read before the cross-row checks.
struct Raw {
    claim: HwClaim,
    kind: String,
    stated: String,
}

/// Read one row of the manifest and check everything that needs only that row.
fn read_row(row: &JsonValue, catalogue: &Catalogue, proposal: &Proposal) -> Result<Raw, HwError> {
    only_keys(
        row,
        &[
            "id",
            "symbol",
            "receipt",
            "kind",
            "method",
            "domain",
            "rung",
            "cites",
            "assumptions",
            "exhaustive",
            "proof",
            "evidence",
        ],
        "a claim row",
    )?;
    let id = str_of(row, "id", "a claim row")?;
    if !is_token(id) {
        return bad(format!("claim id {id:?} is not a plain token"));
    }
    let symbol = str_of(row, "symbol", id)?;
    if !is_token(symbol) {
        return bad(format!("{id}: symbol {symbol:?} is not a plain token"));
    }
    let receipt = str_of(row, "receipt", id)?;
    if !is_token(receipt) {
        return bad(format!("{id}: receipt {receipt:?} is not a plain token"));
    }
    let kind = str_of(row, "kind", id)?;
    let method_text = str_of(row, "method", id)?;
    let stated = str_of(row, "rung", id)?;
    // The word the whole design exists not to print. Refused first, wherever a status word lives.
    for (field, value) in [("rung", stated), ("method", method_text), ("kind", kind)] {
        if value.to_ascii_lowercase().contains("proved") {
            return bad(format!(
                "{id}: {field} says {value:?}; nothing here can be proved, the ceiling is checked"
            ));
        }
    }
    if !KINDS.contains(&kind) {
        return bad(format!("{id}: unknown kind {kind:?}"));
    }
    let method = Method::parse(method_text).map_err(|e| HwError(format!("{id}: {}", e.0)))?;
    if !kind_allows(kind, method) {
        return bad(format!(
            "{id}: a {kind} row cannot use the method {method_text}"
        ));
    }
    let domain = str_of(row, "domain", id)?;

    let evidence = token_list(row.get("evidence").unwrap_or(&JsonValue::Null), "evidence")?;
    if evidence != [id.to_string()] {
        return bad(format!("{id}: evidence must be exactly [the row's own id]"));
    }
    let cites = token_list(row.get("cites").unwrap_or(&JsonValue::Null), "cites")?;
    if cites.windows(2).any(|w| w[0] >= w[1]) {
        return bad(format!("{id}: cites must be sorted and without repeats"));
    }
    let assumptions = token_list(
        row.get("assumptions").unwrap_or(&JsonValue::Null),
        "assumptions",
    )?;
    if assumptions.windows(2).any(|w| w[0] >= w[1]) {
        return bad(format!(
            "{id}: assumptions must be sorted and without repeats"
        ));
    }
    let mut unsigned = Vec::new();
    for a in &assumptions {
        if catalogue.get(a).is_some() {
            continue;
        }
        if proposal.ids.contains_key(a) {
            unsigned.push(a.clone());
        } else {
            return bad(format!(
                "{id}: assumption {a} is in neither the signed catalogue nor the unsigned proposal"
            ));
        }
    }

    let own = own_rung(row, id, kind, method, domain, &assumptions)?;
    let citing = CITING_KINDS.contains(&kind);
    if citing == cites.is_empty() {
        return bad(format!(
            "{id}: a {kind} row {} cite the rows it rests on",
            if citing { "must" } else { "must not" }
        ));
    }
    // The least a row of this kind, method and module rests on (VER18 section 9.3). A row may
    // list more, never fewer: dropping an id would make the row look less conditional.
    if let Some(missing) = minimum_assumptions(kind, method, symbol)
        .into_iter()
        .find(|m| !assumptions.iter().any(|a| a == m))
    {
        return bad(format!(
            "{id}: a {kind} row of {symbol} must list the assumption {missing}"
        ));
    }
    Ok(Raw {
        claim: HwClaim {
            id: id.to_string(),
            symbol: symbol.to_string(),
            method,
            rung: own,
            cites,
            assumptions,
            unsigned,
        },
        kind: kind.to_string(),
        stated: stated.to_string(),
    })
}

/// The rung a row reaches on its own method, from its own fields (VER18 section 2.4).
fn own_rung(
    row: &JsonValue,
    id: &str,
    kind: &str,
    method: Method,
    domain: &str,
    assumptions: &[String],
) -> Result<Rung, HwError> {
    let exhaustive = row.get("exhaustive").unwrap_or(&JsonValue::Null);
    let proof = row.get("proof").unwrap_or(&JsonValue::Null);
    match method {
        Method::Enumerated => {
            if *proof != JsonValue::Null {
                return bad(format!("{id}: an enumeration carries no proof block"));
            }
            only_keys(exhaustive, &["cases", "status", "domain"], id)?;
            if exhaustive
                .get("cases")
                .and_then(JsonValue::as_i64)
                .is_none_or(|n| n < 1)
            {
                return bad(format!("{id}: exhaustive.cases must be a positive integer"));
            }
            if str_of(exhaustive, "status", id)? != "pass" {
                return bad(format!("{id}: exhaustive.status must be pass"));
            }
            // `full` is claimed only when stated twice, in the row and in its exhaustive block,
            // and a restricted domain says no `domain` at all there (VER18 section 2.4): the gate
            // never infers `full` from a case count.
            let stated_full = exhaustive.get("domain").and_then(JsonValue::as_str);
            match (domain, stated_full) {
                ("full", Some("full")) => Ok(Rung::Exhaustive),
                (d, None) if d.starts_with("restricted:") && is_token(d) => Ok(Rung::Tested),
                _ => bad(format!(
                    "{id}: domain {domain:?} and exhaustive.domain {stated_full:?} disagree"
                )),
            }
        }
        Method::SatDrat | Method::Induction(_) => {
            if *exhaustive != JsonValue::Null {
                return bad(format!("{id}: a SAT row carries no exhaustive block"));
            }
            if domain != "-" {
                return bad(format!("{id}: a SAT row has no domain"));
            }
            only_keys(proof, &["label", "certificate", "certificate_kind"], id)?;
            let cert = str_of(proof, "certificate", id)?;
            if !cert.strip_prefix("cnf:sha256:").is_some_and(is_hex64) {
                return bad(format!(
                    "{id}: certificate must be cnf:sha256:<64 hex>, the digest of the obligation's CNF"
                ));
            }
            if !matches!(
                str_of(proof, "certificate_kind", id)?,
                "miter" | "trivial-miter"
            ) {
                return bad(format!(
                    "{id}: certificate_kind must be miter or trivial-miter"
                ));
            }
            // The two tool-trust ids are what keep a SAT row at `checked`.
            if let Some(missing) = OPEN_TCB
                .iter()
                .find(|t| !assumptions.iter().any(|a| a == *t))
            {
                return bad(format!(
                    "{id}: a certificate-backed row must list {missing}"
                ));
            }
            let label = str_of(proof, "label", id)?;
            // `bounded(N)` is what a `bmc(N)` claim reaches and nothing else may carry it; a
            // `bmc` row may not be called `checked`, which would claim the unbounded result.
            let rung = match label
                .strip_prefix("bounded(")
                .and_then(|t| t.strip_suffix(')'))
            {
                _ if label == "checked" => Rung::Checked,
                Some(t) => match pos_int(t) {
                    Some(n) => Rung::Bounded(n),
                    None => {
                        return bad(format!(
                            "{id}: proof label {label:?} is not checked or bounded(N)"
                        ))
                    }
                },
                None => {
                    return bad(format!(
                        "{id}: proof label {label:?} is not checked or bounded(N)"
                    ))
                }
            };
            if (kind == "bmc") != matches!(rung, Rung::Bounded(_)) {
                return bad(format!(
                    "{id}: a bmc row must carry a bounded(N) label and no other row may"
                ));
            }
            Ok(rung)
        }
    }
}

/// Which methods a kind of row may use (VER18 sections 2.3 and 8.2): a `block` or a
/// `step-equiv` row is an enumeration or a miter, an invariant row is an induction, every other
/// kind (reset, refine, bmc) is a miter.
fn kind_allows(kind: &str, method: Method) -> bool {
    match kind {
        "block" | "step-equiv" => matches!(method, Method::Enumerated | Method::SatDrat),
        "invariant-base" | "invariant-step" => matches!(method, Method::Induction(_)),
        _ => matches!(method, Method::SatDrat),
    }
}

// The VER18 section 9.3 groups. They are written out here and, separately, in the chip client's
// emitter (`ingot4-proofs/src/evidence.rs`): the reader must not trust the code it checks.
const BASE_IDS: [&str; 2] = ["gate.model.is-netlist", "gate.primitives.correct"];
const SAT_IDS: [&str; 4] = [
    "tcb.bitblast.encoding-correct",
    "tcb.drat.checker-correct",
    "tcb.hnl.from-netlist-correct",
    "tcb.hw-proof.control-faithful",
];
const SEQUENTIAL_IDS: [&str; 3] = [
    "gate.reset.async-controls-state-independent",
    "gate.sequential.ideal-dff",
    "gate.single-clock-domain",
];
const RESET_IDS: [&str; 1] = ["gate.reset.single-clock"];
const REFINE_IDS: [&str; 6] = [
    "gate.clocking.bounded-cycles-per-instruction",
    "gate.isa-equivalence",
    "gate.isa-model.matches-oracles",
    "gate.isa-model.rust-not-warrant",
    "gate.memory.abstraction",
    "gate.rom.latency-zero",
];
/// The modules with no state. Every other module is treated as sequential, which can only add
/// assumptions. Kept here, once, for this crate; the emitter keeps its own copy.
const COMBINATIONAL_SYMBOLS: [&str; 3] = ["ingot4_alu", "ingot4_decoder", "ingot4_jcn_taken"];

/// The assumption ids a row must list at least (VER18 section 9.3).
pub(crate) fn minimum_assumptions(kind: &str, method: Method, symbol: &str) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = BASE_IDS.to_vec();
    if method != Method::Enumerated {
        v.extend(SAT_IDS);
    }
    if !COMBINATIONAL_SYMBOLS.contains(&symbol) {
        v.extend(SEQUENTIAL_IDS);
    }
    match kind {
        "reset" | "reset-second-form" => v.extend(RESET_IDS),
        "refine" => {
            v.extend(RESET_IDS);
            v.extend(REFINE_IDS);
        }
        _ => {}
    }
    v
}

/// The citation closure of one citing row (VER18 section 8.8): it must cite exactly the rows it
/// rests on, all of one claim: every cited invariant base with its matching step (same id up to
/// `/base` or `/step`), and one reset row (`reset` for a `step-equiv`, `reset-second-form` for a
/// `refine`); all of the citing row's module and chip. Anything else cited is refused.
fn check_closure(row: &Raw, raws: &[Raw], index: &BTreeMap<&str, usize>) -> Result<(), HwError> {
    let id = row.claim.id.as_str();
    let want_reset = if row.kind == "refine" {
        "reset-second-form"
    } else {
        "reset"
    };
    let chip = |s: &str| s.splitn(3, '/').take(2).collect::<Vec<_>>().join("/");
    let (mut bases, mut steps, mut resets) = (BTreeSet::new(), BTreeSet::new(), 0);
    for c in &row.claim.cites {
        // `index` resolved every citation before this runs.
        let cited = &raws[index[c.as_str()]];
        if cited.claim.symbol != row.claim.symbol || chip(c) != chip(id) {
            return bad(format!(
                "{id} cites {c}, which is about another module or chip"
            ));
        }
        let stem = c.rsplit_once('/').map_or("", |(a, _)| a).to_string();
        match cited.kind.as_str() {
            "invariant-base" => {
                bases.insert(stem);
            }
            "invariant-step" => {
                steps.insert(stem);
            }
            k if k == want_reset => resets += 1,
            k => {
                return bad(format!(
                    "{id} cites {c}, a {k} row, which a {} row does not rest on",
                    row.kind
                ))
            }
        }
    }
    if bases.is_empty() || bases != steps || resets != 1 {
        return bad(format!(
            "{id}: a {} row must cite each invariant base with its step and exactly one {want_reset} row",
            row.kind
        ));
    }
    Ok(())
}

/// Check a hardware claim manifest against the catalogue and the unsigned proposal.
///
/// Returns the rows with their computed rungs, or the first refusal. Checks, in order: the
/// schema and top-level fields; per row (see [`read_row`]); unique ids; every citation resolves
/// to a row that cites nothing; a citing row ranks no higher than its weakest cited row; the
/// rung the manifest states equals the computed one.
pub fn check_hw_claims(
    manifest: &str,
    catalogue: &Catalogue,
    proposal: &Proposal,
) -> Result<HwReport, HwError> {
    let doc = JsonValue::parse(manifest).map_err(|e| HwError(format!("manifest: {e}")))?;
    only_keys(
        &doc,
        &["schema", "chip", "receipts", "claims", "brick_cites"],
        "the manifest",
    )?;
    if str_of(&doc, "schema", "the manifest")? != HW_SCHEMA {
        return bad(format!("the manifest schema must be {HW_SCHEMA}"));
    }
    let chip = str_of(&doc, "chip", "the manifest")?;
    if !is_token(chip) {
        return bad("the chip name is not a plain token");
    }
    let Some(receipts) = doc.get("receipts").and_then(JsonValue::as_array) else {
        return bad("`receipts` must be an array");
    };
    for r in receipts {
        only_keys(r, &["file", "sha256"], "a receipt entry")?;
        if !is_token(str_of(r, "file", "a receipt entry")?)
            || !is_hex64(str_of(r, "sha256", "a receipt entry")?)
        {
            return bad("a receipt entry needs a plain file token and a 64-hex sha256");
        }
    }
    let Some(rows) = doc.get("claims").and_then(JsonValue::as_array) else {
        return bad("`claims` must be an array");
    };
    if rows.is_empty() {
        return bad("the manifest holds no claims");
    }
    let mut raws = Vec::with_capacity(rows.len());
    for row in rows {
        raws.push(read_row(row, catalogue, proposal)?);
    }
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();
    for (k, r) in raws.iter().enumerate() {
        if index.insert(r.claim.id.as_str(), k).is_some() {
            return bad(format!("claim id {} is used twice", r.claim.id));
        }
    }
    // Citations: each resolves, and a cited row cites nothing, so one level of `min` is the
    // whole fixed point (the same shape as `hw_proof::rungs`).
    for r in &raws {
        for c in &r.claim.cites {
            if !index.contains_key(c.as_str()) {
                return bad(format!("{} cites {c}, which is not a row", r.claim.id));
            }
        }
    }
    for r in raws.iter().filter(|r| !r.claim.cites.is_empty()) {
        check_closure(r, &raws, &index)?;
    }
    let alone: Vec<Rung> = raws.iter().map(|r| r.claim.rung).collect();
    let mut ranked = Vec::with_capacity(raws.len());
    for r in &raws {
        let mut rung = r.claim.rung;
        for c in &r.claim.cites {
            // The loop above resolved every citation, so the lookup cannot miss.
            let j = index[c.as_str()];
            if !raws[j].claim.cites.is_empty() {
                return bad(format!(
                    "{} cites {c}, which itself cites; a citation chain is not allowed",
                    r.claim.id
                ));
            }
            rung = rung.min(alone[j]);
        }
        if r.stated != rung.to_string() {
            return bad(format!(
                "{}: the manifest says rung {:?} but the row reaches {rung}",
                r.claim.id, r.stated
            ));
        }
        ranked.push(rung);
    }
    // The citations of bricks: each relied row is a row of this manifest, and the citation is
    // ranked no higher than the weakest row it relies on.
    let mut brick_cites = Vec::new();
    for m in manifest_brick_cites(&doc)? {
        let mut rung: Option<Rung> = None;
        for id in &m.relies {
            let Some(&j) = index.get(id.as_str()) else {
                return bad(format!(
                    "brick citation of {} relies on {id}, which is not a row of the manifest",
                    m.name
                ));
            };
            rung = Some(rung.map_or(ranked[j], |r| r.min(ranked[j])));
        }
        let Some(rung) = rung else {
            return bad(format!("brick citation of {} relies on nothing", m.name));
        };
        brick_cites.push(HwBrickCite {
            name: m.name,
            version: m.version,
            params: m.params,
            label: m.label,
            relies: m.relies,
            requires: m.requires,
            rung,
        });
    }
    let claims = raws
        .into_iter()
        .zip(ranked)
        .map(|(r, rung)| HwClaim { rung, ..r.claim })
        .collect();
    Ok(HwReport {
        chip: chip.to_string(),
        claims,
        brick_cites,
    })
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

/// Open a file without following a final symlink or, on Windows, traversing a reparse point.
///
/// On unix the open is read-only with `O_NOFOLLOW` (a symlink as the last component fails
/// with `ELOOP` instead of being followed) and `O_NONBLOCK` (a FIFO planted in place of the
/// file cannot hang the open). The standard library already adds `O_CLOEXEC` to every open,
/// so only these two flags are passed as custom flags. `libc` supplies the platform values
/// of the constants; it is on the repository's approved dependency list.
#[cfg(unix)]
fn open_regular_candidate(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open_regular_candidate(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

fn is_link_or_reparse(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Resolve an input beneath a caller-pinned directory in the stable checkout. Verify each
/// descendant directory by its own metadata before reaching the leaf.
fn checked_input_path(directory: &Path, relative: &Path) -> Result<std::path::PathBuf, HwError> {
    let mut path = directory.to_path_buf();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        let std::path::Component::Normal(part) = component else {
            return bad(format!(
                "{} is not a plain relative input",
                relative.display()
            ));
        };
        path.push(part);
        if components.peek().is_some() {
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|e| HwError(format!("{}: {e}", path.display())))?;
            if !meta.is_dir() || is_link_or_reparse(&meta) {
                return bad(format!(
                    "{} is not a regular directory (a symlink or reparse point is refused)",
                    path.display()
                ));
            }
        }
    }
    Ok(path)
}

/// Read a regular file of at most `cap` bytes. The caller must control the file's ancestor
/// directories for the duration of the check. On Unix and Windows the open itself also refuses
/// to follow a replacement link at the last path component.
pub fn read_regular(path: &Path, cap: u64) -> Result<Vec<u8>, HwError> {
    use std::io::Read as _;
    let shown = path.display();
    let meta = std::fs::symlink_metadata(path).map_err(|e| HwError(format!("{shown}: {e}")))?;
    if !meta.file_type().is_file() || is_link_or_reparse(&meta) {
        return bad(format!(
            "{shown} is not a regular file (a symlink or special file is refused)"
        ));
    }
    let file = open_regular_candidate(path).map_err(|e| HwError(format!("{shown}: {e}")))?;
    let opened = file
        .metadata()
        .map_err(|e| HwError(format!("{shown}: {e}")))?;
    if !opened.is_file() || is_link_or_reparse(&opened) {
        return bad(format!("{shown} is not a regular file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if (opened.dev(), opened.ino()) != (meta.dev(), meta.ino()) {
            return bad(format!("{shown} changed while it was opened"));
        }
    }
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| HwError(format!("{shown}: {e}")))?;
    if bytes.len() as u64 > cap {
        return bad(format!("{shown} is larger than the {cap}-byte limit"));
    }
    Ok(bytes)
}

/// Read a UTF-8 file of at most [`MAX_HW_BYTES`], through [`read_regular`].
fn read_text(path: &Path) -> Result<String, HwError> {
    let bytes = read_regular(path, MAX_HW_BYTES)?;
    String::from_utf8(bytes).map_err(|_| HwError(format!("{} is not UTF-8", path.display())))
}

/// Read the trust files of the repository at `root`: the signed catalogue with its evidence-kinds
/// and non-claims files, and the unsigned proposal.
///
/// The relative paths are checked below the caller's trusted root. Each file is then read
/// once through [`read_regular`] and parsed from those bounded bytes.
fn load_trust_files(root: &Path) -> Result<(CatalogueSet, Proposal), HwError> {
    use crate::catalogue as c;
    let read = |rel: &str, cap: u64| read_regular(&checked_input_path(root, Path::new(rel))?, cap);
    let set = CatalogueSet::from_bytes(
        &read(c::CATALOGUE_PATH, c::MAX_CATALOGUE_BYTES)?,
        &read(c::EVIDENCE_KINDS_PATH, c::MAX_EVIDENCE_KINDS_BYTES)?,
        &read(c::NON_CLAIMS_PATH, c::MAX_NON_CLAIMS_BYTES)?,
    )
    .map_err(|e| HwError(e.0))?;
    let proposal_path = checked_input_path(root, Path::new(PROPOSAL_PATH))?;
    let proposal = parse_proposal(&read_text(&proposal_path)?, &set.catalogue)?;
    Ok((set, proposal))
}

/// Refuse a trust file shadowed below the root: the signed catalogue, the unsigned proposal and
/// the assumptions directory must be the repository's own (at `root`), never one found in the
/// package or between the manifest and the root, where a package could plant a copy it controls.
///
/// The walk starts at the manifest's directory and takes every ancestor up to, and not
/// including, `root`. The caller has already established that the package is a **strict**
/// descendant of the root and that the manifest lies inside the package, so the package directory
/// itself is always one of the directories looked at.
fn refuse_shadow(root: &Path, manifest: &Path) -> Result<(), HwError> {
    let Some(dir) = manifest.parent() else {
        return Ok(());
    };
    for d in dir.ancestors().take_while(|d| *d != root) {
        for rel in [
            "code/assumptions",
            crate::catalogue::CATALOGUE_PATH,
            PROPOSAL_PATH,
        ] {
            if std::fs::symlink_metadata(d.join(rel)).is_ok() {
                return bad(format!(
                    "{} sits below the manifest's package; the trust files come from the repository root only",
                    d.join(rel).display()
                ));
            }
        }
    }
    Ok(())
}

/// Check the manifest file `manifest` against the repository at `root` and the pinned receipts.
///
/// Nothing here is discovered, and nothing is chosen by the manifest:
///
/// * `root` is the trust root, given by the caller (`--repo-root`). The package must be a
///   **strict** descendant of it (a root equal to the package would let the package supply its
///   own catalogue), the manifest must lie inside the package, and no catalogue, proposal or
///   assumptions directory may sit in the package or between it and the root
///   ([`refuse_shadow`]).
/// * The signed catalogue and the unsigned proposal are read from `root` only
///   ([`load_trust_files`]).
/// * `package` is the directory the receipt names are relative to.
/// * `receipts` is the **pinned receipt set** (`--receipts`), in manifest order: the files the
///   caller has itself re-verified. Only these files are read (plain files, size-capped, no
///   symlink). The manifest's own `receipts` list must name exactly these, in this order; their
///   SHA-256 is checked; and the manifest's rows must be every row of every pinned receipt,
///   re-derived from the receipt line ([`crate::hardware_receipts`]).
///
/// ## What the result rests on
///
/// This function re-runs no proof. It shows that the manifest says exactly what the pinned
/// receipt files say. That those files are **true** is established only by the chip client
/// regenerating them byte for byte (`ingot4-proofs check` for `receipts/blocks.txt`, `check-cpu`
/// for `receipts/cpu.txt`), which re-solves every SAT instance and re-checks every DRAT proof.
/// So a caller (the BUILD file, the release gate) MUST, in the same run and on the same checkout,
/// run those two verbs first and pass exactly the files they verify as `receipts`. The caller
/// must keep the checkout and its directory entries stable throughout the run. A receipt
/// file that no proof run regenerates is only text; that is why the set is pinned by the caller
/// and a manifest that points anywhere else, or at fewer files, is refused.
pub fn check_hw_claims_at(
    root: &Path,
    package: &Path,
    manifest: &Path,
    receipts: &[&str],
) -> Result<HwReport, HwError> {
    if receipts.is_empty() {
        return bad("no receipt files are pinned; the caller must name the receipts it verified");
    }
    for (k, name) in receipts.iter().enumerate() {
        if !crate::hardware_receipts::receipt_name_ok(name) || receipts[..k].contains(name) {
            return bad(format!(
                "pinned receipt file {name:?} is not a plain, unique relative name"
            ));
        }
    }
    let canon = |p: &Path| {
        p.canonicalize()
            .map_err(|e| HwError(format!("{}: {e}", p.display())))
    };
    let absolute =
        |p: &Path| std::path::absolute(p).map_err(|e| HwError(format!("{}: {e}", p.display())));
    let manifest_input = absolute(manifest)?;
    let package_input = absolute(package)?;
    let manifest_relative = manifest_input
        .strip_prefix(&package_input)
        .map_err(|_| HwError("the manifest must lie inside its package".into()))?;
    let (root, package, manifest_path) = (canon(root)?, canon(package)?, canon(manifest)?);
    if root == package {
        return bad(
            "the repository root and the package directory are the same directory; the trust files must come from above the package",
        );
    }
    if !package.starts_with(&root) || !manifest_path.starts_with(&package) {
        return bad(
            "the manifest must lie inside its package, and the package inside the repository root",
        );
    }
    refuse_shadow(&root, &manifest_path)?;
    let (set, proposal) = load_trust_files(&root)?;
    // Read the path as given, not its canonical form: a symlinked manifest must be refused,
    // not followed.
    let text = read_text(&checked_input_path(&package, manifest_relative)?)?;
    let report = check_hw_claims(&text, &set.catalogue, &proposal)?;
    // The pinned receipts, and only those: read here, parsed by an independent reader. The
    // manifest's own list is compared with this one in `cross_check`; it never chooses a file.
    let mut pinned = Vec::with_capacity(receipts.len());
    for file in receipts {
        let path = package.join(file);
        // A receipt reached through a symlinked directory could live outside the package.
        let inside = path.canonicalize().is_ok_and(|c| c.starts_with(&package));
        if !inside {
            return bad(format!(
                "receipt file {file} does not resolve inside the package"
            ));
        }
        let path = checked_input_path(&package, Path::new(file))?;
        let bytes = read_regular(&path, MAX_RECEIPT_BYTES)?;
        let body = String::from_utf8(bytes).map_err(|_| HwError(format!("{file} is not UTF-8")))?;
        pinned.push((file.to_string(), body));
    }
    crate::hardware_receipts::cross_check(&text, &pinned)?;
    Ok(report)
}
