//! # Receipts: the committed evidence (VER18 section 8)
//!
//! One file per chip, line-oriented, one **row per obligation**, never parsed as author text,
//! always regenerated:
//!
//! ```text
//!   hw-proof 1
//!   chip <chip>
//!   budget <class> conflicts <n> check-work <n>
//!   enum-bits <n>
//!   claim <id> netlist <hnlf-sha256> module <name> module-sha <hnlf-sha256> method <m> k <n|-> \
//!         domain <d> cases <n|-> and <a> vars <v> clauses <c> cnf <sha256|-> spec <sha256> abs <sha256|-> \
//!         iface <parts|-> inv <id|-> reset <id|-> env <id|-> verdict <v> collapsed <..|-> \
//!         control <sat|killed|-> control-index <n|-> conj-controls <k/n|-> witness <witnessed|none> \
//!         diff-start <loaded|reachable-only|-> label <label>          (one physical line)
//!   claim ...
//!   end
//! ```
//!
//! ## What is committed, and what is not (8.1)
//!
//! Committed and compared byte for byte are the **solver-independent** fields: digests,
//! counts, the CNF digest, verdict, collapse, the control's kind and index, the witness, the
//! label. Conflicts, `check_work`, acceptance by the checker, the certificate id and the
//! survivors are *gated* at `check` and *printed* ([`crate::prove::Uncommitted`]), never
//! written here: they depend on `cdcl-sat`'s source, and committing them would turn every
//! receipt red whenever the solver is edited.
//!
//! ## `gen` and `check` (8.3)
//!
//! [`gen`] runs [`prove`] for every job, in order, and renders. [`check`] does **the same
//! thing**: it regenerates every obligation in memory (rebuild the AIG, re-encode, re-solve,
//! re-check the DRAT, re-run the controls) and compares the text byte for byte with the
//! committed one. It never reads a status from the file: a stored `verdict unsat` is a claim
//! about the past, not evidence. A difference is `HW09`, naming the first differing line.
//!
//! ## Determinism (3.7)
//!
//! The same inputs give the same bytes: every order is an HNLF id order or a job order, no
//! hash-map is iterated, and no clock, thread or random value is read. The text is `\n`
//! terminated and ASCII.
//!
//! ## Injection
//!
//! Every free-text field (`chip`, ids, module name) is validated as a **token**: non-empty, at
//! most 256 bytes, printable ASCII without space. A newline or a space in an id cannot forge
//! a second row. The label is one of the exact strings of `labels`, with `_` for spaces.
//!
//! ## The rung (2.4)
//!
//! [`rung_of`] maps a row to the strongest VER31 rung it can reach: `enumerated` over the
//! `full` domain is `Exhaustive`, a restricted enumeration is `Tested`, `sat-drat` is
//! `Checked`. There is **no variant above `Checked`**, so no row can claim more.

use crate::claim::Claim;
use crate::error::{echo, Code, Failure};
use crate::labels::{label_token, CollapseReason};
use crate::limits::Limits;
use crate::prove::{prove, Report};
use hnl_flat::FlatNetlist;

/// The method of a row (VER18 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// `enumerated`.
    Enumerated,
    /// `sat-drat`.
    SatDrat,
}

impl Method {
    /// The spelling in a row.
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Enumerated => "enumerated",
            Method::SatDrat => "sat-drat",
        }
    }
}

/// The verdict of a row. A SAT or unknown result has **no row**, so there is no such variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowVerdict {
    /// The SAT miter is UNSAT (DRAT accepted).
    Unsat,
    /// Enumeration agrees with the specification on every case.
    EnumeratedEqual,
}

/// The `collapsed` field (VER18 6.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collapsed {
    /// `no`.
    No,
    /// `constant-fold` or `propagation-only`.
    Reason(CollapseReason),
    /// `-`: an enumeration has no miter to collapse.
    NotApplicable,
}

/// The `control` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// A SAT control, replayed.
    Sat,
    /// An enumeration on which the control failed.
    Killed,
}

/// One row of the receipt: one obligation. Field order is the file's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// `gate/<chip>/<claim>/<part>`.
    pub id: String,
    /// `hnlf-sha256:<hex>` of the HNLF the claim ran on.
    pub netlist: String,
    /// The module the claim is about.
    pub module: String,
    /// `hnlf-sha256:<hex>` of the module's own HNLF.
    pub module_sha: String,
    /// The method.
    pub method: Method,
    /// Induction depth (later slices).
    pub k: Option<u32>,
    /// `full`, `restricted:<ids>` or `-`.
    pub domain: String,
    /// Enumerated pattern count.
    pub cases: Option<u64>,
    /// AND nodes of the miter AIG.
    pub ands: Option<usize>,
    /// CNF variables.
    pub vars: Option<usize>,
    /// CNF clauses.
    pub clauses: Option<usize>,
    /// SHA-256 (hex) of the CNF's DIMACS text.
    pub cnf: Option<String>,
    /// SHA-256 (hex) of the specification model source.
    pub spec: String,
    /// SHA-256 of the abstraction map (later slices).
    pub abs: Option<String>,
    /// Structural digests of the interface edges, comma separated.
    pub iface: Option<String>,
    /// The invariant claim id.
    pub inv: Option<String>,
    /// The reset claim id.
    pub reset: Option<String>,
    /// The environment predicate id.
    pub env: Option<String>,
    /// The verdict.
    pub verdict: RowVerdict,
    /// The collapse field.
    pub collapsed: Collapsed,
    /// The control kind.
    pub control: ControlKind,
    /// The control's index in the candidate list.
    pub control_index: Option<usize>,
    /// Per-group controls killed over total.
    pub conj_controls: Option<(usize, usize)>,
    /// Whether the constraint set was shown satisfiable.
    pub witness: bool,
    /// `loaded` / `reachable-only` (the cycle simulator is a later slice).
    pub diff_start: Option<&'static str>,
    /// One of the exact label strings (spaces, not `_`).
    pub label: String,
}

/// The strongest VER31 rung a row can reach (VER18 2.4). No variant is stronger than
/// `Checked`: nothing in this crate can say `proved`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rung {
    /// Sampled inputs, or a restricted enumeration.
    Tested,
    /// Bounded model check to N clocks (a later slice).
    Bounded(u32),
    /// The whole finite domain was checked.
    Exhaustive,
    /// A DRAT certificate checked by `drat-check`.
    Checked,
}

/// The rung of a row. A row that cites an `inv` or a `reset` rests on a claim slice 1 cannot
/// establish (`gen` refuses such a claim), so it is never above `Tested`, whatever its method.
pub fn rung_of(row: &Row) -> Rung {
    if row.inv.is_some() || row.reset.is_some() {
        return Rung::Tested;
    }
    match (row.method, row.domain.as_str()) {
        (Method::Enumerated, "full") => Rung::Exhaustive,
        (Method::Enumerated, _) => Rung::Tested,
        (Method::SatDrat, _) => Rung::Checked,
    }
}

/// A domain field: `-`, `full`, or `restricted:<id>[+<id>]`, so 1 to 256 characters of
/// `[A-Za-z0-9_./:+-]` (no space, no `=` and no `,`, so it can never forge another field).
pub(crate) fn token(what: &str, s: &str) -> Result<(), Failure> {
    let ok = !s.is_empty()
        && s.len() <= 256
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b':' | b'+' | b'-')
        });
    if ok {
        Ok(())
    } else {
        Err(Failure::finding(
            Code::Hw10,
            format!(
                "{what} must be 1 to 256 characters of [A-Za-z0-9_./:+-] (got {} bytes)",
                s.len()
            ),
        ))
    }
}

/// An identifier (a claim id, a constraint id, a module name): 1 to 256 characters of
/// `[A-Za-z0-9_./-]`, at least one of them not `-` (a lone `-` is the receipt's "absent"
/// marker), and none of the words a receipt may never contain (VER18 8.6), matched as whole
/// tokens ([`crate::labels::forbidden_word_in_id`]).
pub(crate) fn id_token(what: &str, s: &str) -> Result<(), Failure> {
    let ok = !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'))
        && s.bytes().any(|b| b != b'-');
    if !ok {
        return Err(Failure::finding(
            Code::Hw10,
            format!(
                "{what} must be 1 to 256 characters of [A-Za-z0-9_./-], not only dashes (got {} bytes)",
                s.len()
            ),
        ));
    }
    if crate::labels::forbidden_word_in_id(s).is_some() {
        // The word itself is not echoed: a message never carries it either.
        return Err(Failure::finding(
            Code::Hw10,
            format!("{what} carries one of the words a receipt never contains (VER18 8.6)"),
        ));
    }
    Ok(())
}

/// **No receipt row under an `Inv`, yet** (VER18 5.2, 8.2).
///
/// A step claim under `Inv` is only as meaningful as `Inv`: it must cite the `invariant`
/// claim that establishes it and the `reset` claim that starts it. Slice 1 has neither claim
/// kind, so no citation can be honoured, whatever it names: an id that is no row at all, the
/// citing row itself, or some unrelated row of the same receipt would each let an
/// unestablished predicate be printed beside `verdict unsat`. The rule is therefore
/// unconditional: a claim (or a row) that cites an `inv` or a `reset` is refused with `HW10`.
/// When the `invariant` and `reset` kinds exist, this is where the citation will be resolved
/// to a row of that kind, about the same netlist.
///
/// The message echoes no id: this runs before the ids are validated.
pub(crate) fn refuse_citations(inv: Option<&str>, reset: Option<&str>) -> Result<(), Failure> {
    if inv.is_none() && reset.is_none() {
        return Ok(());
    }
    Err(Failure::finding(
        Code::Hw10,
        "the claim is stated under an invariant: it cites an inv or a reset claim, and slice 1 has no invariant or reset claim kind, so the citation cannot be established and no receipt row is written for it",
    ))
}

/// 64 lower-case hex digits (a SHA-256).
fn hex64(what: &str, s: &str) -> Result<(), Failure> {
    if s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(Failure::finding(
            Code::Hw10,
            format!(
                "{what} must be 64 lower-case hex digits (got {} bytes)",
                s.len()
            ),
        ))
    }
}

/// `hnlf-sha256:` and 64 lower-case hex digits (an HNLF identity).
fn sha_id(what: &str, s: &str) -> Result<(), Failure> {
    match s.strip_prefix("hnlf-sha256:") {
        Some(h) => hex64(what, h),
        None => Err(Failure::finding(
            Code::Hw10,
            format!(
                "{what} must be hnlf-sha256:<64 hex digits> (got {} bytes)",
                s.len()
            ),
        )),
    }
}

/// The `iface` field: `K=1` then `,env=<64 hex>` and/or `,inv=<64 hex>`, in that order.
fn iface_grammar(s: &str) -> Result<(), Failure> {
    let bad = || {
        Failure::finding(Code::Hw10, "the iface field must be K=1,env=<hex>,inv=<hex> (each part optional, at least one present)")
    };
    let mut parts = s.split(',');
    if parts.next() != Some("K=1") {
        return Err(bad());
    }
    let rest: Vec<&str> = parts.collect();
    let order: Vec<&str> = rest
        .iter()
        .map(|p| p.split('=').next().unwrap_or(""))
        .collect();
    let shape_ok = matches!(order.as_slice(), ["env"] | ["inv"] | ["env", "inv"]);
    if !shape_ok {
        return Err(bad());
    }
    for p in rest {
        match p.split_once('=') {
            Some((_, h)) => hex64("an iface digest", h)?,
            None => return Err(bad()),
        }
    }
    Ok(())
}

/// Whether `label` is one of the exact strings a row may carry (VER18 8.6), including the
/// `collapsed (<reason>)` forms of the SAT label.
fn known_label(label: &str) -> bool {
    use crate::labels::*;
    [
        LABEL_ENUM_FULL,
        LABEL_ENUM_RESTRICTED,
        LABEL_SAT_DRAT,
        LABEL_INDUCTION,
        LABEL_REFINE_OBS,
        LABEL_REFINE_NO_OBS,
    ]
    .contains(&label)
        || [
            CollapseReason::ConstantFold,
            CollapseReason::PropagationOnly,
        ]
        .into_iter()
        .any(|r| label == label_sat_collapsed(r))
}

fn dash<T: ToString>(v: &Option<T>) -> String {
    v.as_ref().map_or_else(|| "-".to_string(), T::to_string)
}

impl Row {
    /// The row as one line (no trailing newline), after validating every free-text field.
    pub fn render(&self) -> Result<String, Failure> {
        id_token("a claim id", &self.id)?;
        refuse_citations(self.inv.as_deref(), self.reset.as_deref())?;
        id_token("a module name", &self.module)?;
        for (what, v) in [
            ("an inv id", &self.inv),
            ("a reset id", &self.reset),
            ("an env id", &self.env),
        ] {
            if let Some(v) = v {
                id_token(what, v)?;
            }
        }
        token("a domain", &self.domain)?;
        // Every other free-form field has a fixed grammar; a row that does not fit it is a row
        // somebody built by hand, and is refused rather than printed.
        sha_id("a netlist digest", &self.netlist)?;
        sha_id("a module digest", &self.module_sha)?;
        hex64("a spec digest", &self.spec)?;
        for (what, v) in [("a cnf digest", &self.cnf), ("an abs digest", &self.abs)] {
            if let Some(v) = v {
                hex64(what, v)?;
            }
        }
        if let Some(i) = &self.iface {
            iface_grammar(i)?;
        }
        if !matches!(self.diff_start, None | Some("loaded" | "reachable-only")) {
            return Err(Failure::finding(
                Code::Hw10,
                "diff-start must be loaded or reachable-only",
            ));
        }
        if !known_label(&self.label) {
            return Err(Failure::finding(
                Code::Hw10,
                "a row's label must be one of the exact label strings of VER18 8.6",
            ));
        }
        let collapsed = match self.collapsed {
            Collapsed::No => "no",
            Collapsed::Reason(r) => r.as_str(),
            Collapsed::NotApplicable => "-",
        };
        let verdict = match self.verdict {
            RowVerdict::Unsat => "unsat",
            RowVerdict::EnumeratedEqual => "enumerated-equal",
        };
        let control = match self.control {
            ControlKind::Sat => "sat",
            ControlKind::Killed => "killed",
        };
        let conj = self
            .conj_controls
            .map_or_else(|| "-".to_string(), |(k, n)| format!("{k}/{n}"));
        Ok(format!(
            "claim {} netlist {} module {} module-sha {} method {} k {} domain {} cases {} and {} vars {} clauses {} cnf {} spec {} abs {} iface {} inv {} reset {} env {} verdict {} collapsed {} control {} control-index {} conj-controls {} witness {} diff-start {} label {}",
            self.id,
            self.netlist,
            self.module,
            self.module_sha,
            self.method.as_str(),
            dash(&self.k),
            self.domain,
            dash(&self.cases),
            dash(&self.ands),
            dash(&self.vars),
            dash(&self.clauses),
            dash(&self.cnf),
            self.spec,
            dash(&self.abs),
            dash(&self.iface),
            dash(&self.inv),
            dash(&self.reset),
            dash(&self.env),
            verdict,
            collapsed,
            control,
            dash(&self.control_index),
            conj,
            if self.witness { "witnessed" } else { "none" },
            self.diff_start.unwrap_or("-"),
            label_token(&self.label),
        ))
    }
}

/// The chip name: lower-case letters, digits, `_` and `-`, 1 to 64 bytes, starting with a
/// letter or digit.
fn check_chip(chip: &str) -> Result<(), Failure> {
    let ok = !chip.is_empty()
        && chip.len() <= 64
        && chip
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && chip
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if ok && crate::labels::forbidden_word_in_id(chip).is_none() {
        Ok(())
    } else {
        Err(Failure::finding(
            Code::Hw10,
            "the chip name must be 1 to 64 characters of [a-z0-9_-], starting with a letter or digit, and must not carry a word a receipt never contains",
        ))
    }
}

/// One claim bound to the netlist it is about.
pub struct Job<'a> {
    /// The claim.
    pub claim: Claim<'a>,
    /// The HNLF value the claim ran on.
    pub net: &'a FlatNetlist,
}

/// The header of a receipt (everything above the first `claim` line).
fn header(chip: &str, limits: &Limits) -> String {
    format!(
        "hw-proof 1\nchip {chip}\nbudget {} conflicts {} check-work {}\nenum-bits {}\n",
        limits.class(),
        limits.max_conflicts,
        limits.max_check_work,
        limits.enum_bits
    )
}

/// The generated receipt and what each job learned that is not committed.
#[derive(Clone, Debug)]
pub struct Generated {
    /// The receipt text, byte-exact and deterministic.
    pub text: String,
    /// One report per job, in job order.
    pub reports: Vec<Report>,
}

/// Run every job and render the receipt. Fails on the first job that does not pass every gate:
/// there is no partial receipt.
pub fn gen(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<Generated, Failure> {
    check_chip(chip)?;
    if jobs.is_empty() {
        return Err(Failure::finding(
            Code::Hw10,
            "a receipt needs at least one claim: an empty job list would print a receipt that says nothing, and an empty list is how a dropped claim looks",
        ));
    }
    limits.validate()?;
    let prefix = format!("gate/{chip}/");
    let mut text = header(chip, limits);
    let mut reports = Vec::with_capacity(jobs.len());
    let mut seen: Vec<String> = Vec::new();
    for job in jobs {
        if !job.claim.id.starts_with(&prefix) || job.claim.id.len() == prefix.len() {
            return Err(Failure::finding(
                Code::Hw10,
                format!(
                    "claim id {:?} must start with {prefix} and name a claim",
                    echo(&job.claim.id)
                ),
            ));
        }
        // Refused before any work is done, and again for each row by `Row::render`.
        refuse_citations(
            job.claim.inv.as_ref().map(|c| c.id.as_str()),
            job.claim.reset.as_deref(),
        )?;
        let report = prove(&job.claim, job.net, limits)?;
        for row in &report.rows {
            if seen.contains(&row.id) {
                return Err(Failure::finding(
                    Code::Hw10,
                    format!("duplicate row id {}", echo(&row.id)),
                ));
            }
            seen.push(row.id.clone());
            text.push_str(&row.render()?);
            text.push('\n');
        }
        reports.push(report);
    }
    text.push_str("end\n");
    Ok(Generated { text, reports })
}

/// The first line on which two texts differ: `(line number from 1, committed, regenerated)`.
fn first_difference(committed: &str, regenerated: &str) -> Option<(usize, String, String)> {
    let mut a = committed.split('\n');
    let mut b = regenerated.split('\n');
    let mut n = 0;
    loop {
        n += 1;
        match (a.next(), b.next()) {
            (None, None) => return None,
            (x, y) if x == y => {}
            (x, y) => {
                return Some((
                    n,
                    x.unwrap_or("<end of file>").to_string(),
                    y.unwrap_or("<end of file>").to_string(),
                ))
            }
        }
    }
}

/// Regenerate everything in memory and compare with `committed` byte for byte (`HW09` on a
/// difference). Any other failure of regeneration is returned as it is: a receipt cannot be
/// "current" for a design that no longer passes its gates.
pub fn check(
    chip: &str,
    limits: &Limits,
    jobs: &[Job<'_>],
    committed: &str,
) -> Result<Generated, Failure> {
    let generated = gen(chip, limits, jobs)?;
    match first_difference(committed, &generated.text) {
        None => Ok(generated),
        Some((line, old, new)) => Err(Failure::finding(
            Code::Hw09,
            format!(
                "the receipts are stale: line {line} differs; committed {:?}, regenerated {:?}",
                echo(&old),
                echo(&new)
            ),
        )),
    }
}
