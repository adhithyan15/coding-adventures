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
//! What this module does **not** do: it does not re-run any proof. That is `ingot4-proofs
//! check`, which regenerates the receipts byte for byte. This module reads what the emitter
//! wrote and holds it to the ladder.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::catalogue::{is_hex64, is_id, Catalogue, CatalogueSet, STACK_LAYERS};
use crate::evidence::read_capped;
use crate::json::JsonValue;

/// The schema name a hardware claim manifest declares.
pub const HW_SCHEMA: &str = "hw-claims-v1";
/// The schema name of an unsigned id proposal.
pub const PROPOSAL_SCHEMA: &str = "ver13-proposed-ids-v1";
/// Where the unsigned proposal for the hardware ids lives, relative to the repository root.
pub const PROPOSAL_PATH: &str = "code/assumptions/ingot4-ids.proposed.json";
/// The largest manifest or proposal file read (the real manifest is under 100 KiB).
pub const MAX_HW_BYTES: u64 = 1 << 20;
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
                    .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|t| t.parse::<u32>().ok())
                    .filter(|k| *k >= 1);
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
        if value.contains("proved") {
            return bad(format!(
                "{id}: {field} says {value:?}; nothing here can be proved, the ceiling is checked"
            ));
        }
    }
    if !KINDS.contains(&kind) {
        return bad(format!("{id}: unknown kind {kind:?}"));
    }
    let method = Method::parse(method_text).map_err(|e| HwError(format!("{id}: {}", e.0)))?;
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

    let own = own_rung(row, id, method, domain, &assumptions)?;
    let citing = CITING_KINDS.contains(&kind);
    if citing == cites.is_empty() {
        return bad(format!(
            "{id}: a {kind} row {} cite the rows it rests on",
            if citing { "must" } else { "must not" }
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
        stated: stated.to_string(),
    })
}

/// The rung a row reaches on its own method, from its own fields (VER18 section 2.4).
fn own_rung(
    row: &JsonValue,
    id: &str,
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
            match label {
                "checked" => Ok(Rung::Checked),
                _ => match label
                    .strip_prefix("bounded(")
                    .and_then(|t| t.strip_suffix(')'))
                    .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|t| t.parse::<u32>().ok())
                {
                    Some(n) => Ok(Rung::Bounded(n)),
                    None => bad(format!(
                        "{id}: proof label {label:?} is not checked or bounded(N)"
                    )),
                },
            }
        }
    }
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
        &["schema", "chip", "receipts", "claims"],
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
    let alone: Vec<Rung> = raws.iter().map(|r| r.claim.rung).collect();
    let mut ranked = Vec::with_capacity(raws.len());
    for r in &raws {
        let mut rung = r.claim.rung;
        for c in &r.claim.cites {
            let Some(&j) = index.get(c.as_str()) else {
                return bad(format!("{} cites {c}, which is not a row", r.claim.id));
            };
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
    let claims = raws
        .into_iter()
        .zip(ranked)
        .map(|(r, rung)| HwClaim { rung, ..r.claim })
        .collect();
    Ok(HwReport {
        chip: chip.to_string(),
        claims,
    })
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

/// The repository root above `start`: the nearest ancestor holding the signed catalogue.
pub fn find_root(start: &Path) -> Result<PathBuf, HwError> {
    let start = start
        .canonicalize()
        .map_err(|e| HwError(format!("{}: {e}", start.display())))?;
    for dir in start.ancestors() {
        if dir.join(crate::catalogue::CATALOGUE_PATH).is_file() {
            return Ok(dir.to_path_buf());
        }
    }
    bad(format!(
        "{} not found above {}",
        crate::catalogue::CATALOGUE_PATH,
        start.display()
    ))
}

/// Read a UTF-8 file of at most [`MAX_HW_BYTES`].
fn read_text(path: &Path) -> Result<String, HwError> {
    let bytes = read_capped(path, MAX_HW_BYTES).map_err(|e| HwError(e.0))?;
    String::from_utf8(bytes).map_err(|_| HwError(format!("{} is not UTF-8", path.display())))
}

/// Check the manifest file `manifest`: find the repository above it ([`find_root`]) and run
/// [`check_hw_claims_at`] there.
pub fn check_hw_claims_file(manifest: &Path) -> Result<HwReport, HwError> {
    let dir = manifest.parent().filter(|p| !p.as_os_str().is_empty());
    let root = find_root(dir.unwrap_or(Path::new(".")))?;
    check_hw_claims_at(&root, manifest)
}

/// Check the manifest file `manifest` against the repository at `root`: load the signed
/// catalogue and the unsigned proposal from that one checkout, then run [`check_hw_claims`].
pub fn check_hw_claims_at(root: &Path, manifest: &Path) -> Result<HwReport, HwError> {
    let set = CatalogueSet::load_from_root(root).map_err(|e| HwError(e.0))?;
    let proposal = parse_proposal(&read_text(&root.join(PROPOSAL_PATH))?, &set.catalogue)?;
    check_hw_claims(&read_text(manifest)?, &set.catalogue, &proposal)
}
