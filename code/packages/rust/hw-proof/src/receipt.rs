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
//! **Slice 2 fields (additive).** A row of a new kind (`reset`, `invariant` base and step,
//! `bmc`), or a row that cites an invariant, carries three more fields after the label, and
//! no other row does, so the rows of a slice-1 receipt stay byte for byte what they were:
//!
//! ```text
//!   ... label <label> kind <kind> bounded <n|-> cites <row-id,row-id,...|->
//!   kind   reset | invariant-base | invariant-step | bmc | step-equiv
//!   bounded  N for a bmc row (its rung is bounded(N)), `-` otherwise
//!   cites  the ids of every row a citing claim rests on: all rows of its invariant claim
//!          and of its reset claim, sorted. `gen` fills it after the citation closure
//!          (VER18 8.8) has been established; a citing row with `-` is not printed.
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

use crate::claim::{Claim, Kind};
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
    /// `induction`: the base or step obligation of an invariant (`k 1`).
    Induction,
}

impl Method {
    /// The spelling in a row.
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Enumerated => "enumerated",
            Method::SatDrat => "sat-drat",
            Method::Induction => "induction",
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
    /// A SAT control, replayed, whose netlist edit was the whole reset network at once
    /// (`Mutation::ResetNetwork`, VER18 7.1: every `DFF_R` and `DFF_S` flipped together). The row
    /// says so because a reader should know the obligation was not sensitive to any single edit.
    SatResetNetwork,
    /// An enumeration on which the control failed.
    Killed,
}

/// What a row is about (the slice 2 `kind` field). A row without a kind is a slice-1 block
/// row (a `comb-equiv` or `step-equiv` that cites nothing) and prints no slice 2 field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A `reset` claim (VER18 5.3, first form).
    Reset,
    /// The base obligation of one conjunct of an `invariant` claim.
    InvariantBase,
    /// The step obligation of one conjunct of an `invariant` claim.
    InvariantStep,
    /// A `bmc(N)` claim.
    Bmc,
    /// A `step-equiv` claim stated under an `Inv` (it cites). A `comb-equiv` claim has no
    /// state, so no invariant can be stated for it and it has no kind of its own.
    StepEquiv,
}

impl RowKind {
    /// The spelling in a row.
    pub fn as_str(self) -> &'static str {
        match self {
            RowKind::Reset => "reset",
            RowKind::InvariantBase => "invariant-base",
            RowKind::InvariantStep => "invariant-step",
            RowKind::Bmc => "bmc",
            RowKind::StepEquiv => "step-equiv",
        }
    }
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
    /// The slice 2 kind (`None` for a slice-1 block row).
    pub kind: Option<RowKind>,
    /// `bmc`: the number of clocks `N`; the rung is `bounded(N)`.
    pub bounded: Option<u32>,
    /// The rows this row rests on (VER18 8.8); filled by `gen` once the citation closure
    /// holds, empty for a row that cites nothing.
    pub cites: Vec<String>,
}

/// The strongest VER31 rung a row can reach (VER18 2.4). No variant is stronger than
/// `Checked`: nothing in this crate can say `proved`. The ladder is
/// `Tested < Bounded(N) < Exhaustive < Checked`; `Bounded(a) < Bounded(b)` when `a < b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rung {
    /// Sampled inputs, or a restricted enumeration.
    Tested,
    /// Bounded model check to N clocks: nothing past N.
    Bounded(u32),
    /// The whole finite domain was checked.
    Exhaustive,
    /// A DRAT certificate checked by `drat-check`.
    Checked,
}

impl Rung {
    fn key(self) -> (u8, u32) {
        match self {
            Rung::Tested => (0, 0),
            Rung::Bounded(n) => (1, n),
            Rung::Exhaustive => (2, 0),
            Rung::Checked => (3, 0),
        }
    }
}

impl PartialOrd for Rung {
    fn partial_cmp(&self, other: &Rung) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Rung {
    fn cmp(&self, other: &Rung) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

/// The rung a row reaches **on its own method**, ignoring what it cites.
fn own_rung(row: &Row) -> Rung {
    match (row.method, row.domain.as_str()) {
        (Method::Enumerated, "full") => Rung::Exhaustive,
        (Method::Enumerated, _) => Rung::Tested,
        (Method::SatDrat | Method::Induction, _) => {
            row.bounded.map_or(Rung::Checked, Rung::Bounded)
        }
    }
}

/// The rung of a row **read alone**. A row that cites an `inv` or a `reset` rests on rows this
/// function cannot see, so it is never above `Tested` here; [`rungs`] resolves the citations
/// within a receipt and ranks such a row no higher than its weakest cited row.
pub fn rung_of(row: &Row) -> Rung {
    if row.inv.is_some() || row.reset.is_some() {
        return Rung::Tested;
    }
    own_rung(row)
}

/// The rung of every row of a receipt, citations resolved (VER18 8.8): a row that cites
/// ranks **no higher than its weakest cited row**, and a citation that names no row of
/// `rows`, or a citing row with nothing in `cites`, ranks `Tested`. Index `k` of the result
/// is the rung of `rows[k]`.
pub fn rungs(rows: &[Row]) -> Vec<Rung> {
    // Ids indexed once (the first row of an id wins; a duplicate id is refused elsewhere).
    let mut index: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::with_capacity(rows.len());
    for (k, row) in rows.iter().enumerate() {
        index.entry(row.id.as_str()).or_insert(k);
    }
    let cites_ok = |k: usize, row: &Row| -> bool {
        // A cited row must exist, be another row, and be a `reset` or an `invariant` row.
        row.cites.iter().all(|c| {
            index.get(c.as_str()).is_some_and(|&j| {
                j != k
                    && matches!(
                        rows[j].kind,
                        Some(RowKind::Reset | RowKind::InvariantBase | RowKind::InvariantStep)
                    )
            })
        })
    };
    let mut r: Vec<Rung> = rows
        .iter()
        .enumerate()
        .map(|(k, row)| {
            let citing = row.inv.is_some() || row.reset.is_some();
            if (citing && row.cites.is_empty()) || !cites_ok(k, row) {
                Rung::Tested
            } else {
                own_rung(row)
            }
        })
        .collect();
    // A fixpoint, at most one round per row: a rung only goes down, so the loop ends.
    for _ in 0..rows.len() {
        let mut changed = false;
        for (k, row) in rows.iter().enumerate() {
            for c in &row.cites {
                let cited = index.get(c.as_str()).map_or(Rung::Tested, |&j| r[j]);
                if cited < r[k] {
                    r[k] = cited;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    r
}

/// The most rows one row may cite (a bound on the line length).
pub(crate) const MAX_CITES: usize = 256;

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

/// **A row under an `Inv` is printed only with its citations** (VER18 5.2, 8.2, 8.8).
///
/// A step claim under `Inv` is only as meaningful as `Inv`: it must cite the `invariant`
/// claim that establishes it and the `reset` claim that starts it. Whether the citation is
/// honoured is decided by `gen` over the whole job list (the cited claims must be in it,
/// pass in the same run, and carry structurally equal `inv` and `rst` digests). A row that
/// names an `inv` or a `reset` and has **no** `cites` is a row nobody resolved, whatever it
/// names: an id that is no row, the citing row itself, or some unrelated row would each let an
/// unestablished predicate be printed beside `verdict unsat`. `prove` returns such rows (it
/// sees one claim), and `Row::render` refuses them with `HW10`; only `gen`, after the closure,
/// fills `cites`.
///
/// The message echoes no id: this runs before the ids are validated.
pub(crate) fn refuse_citations(
    inv: Option<&str>,
    reset: Option<&str>,
    cites: &[String],
) -> Result<(), Failure> {
    if (inv.is_none() && reset.is_none()) || !cites.is_empty() {
        return Ok(());
    }
    Err(Failure::finding(
        Code::Hw10,
        "the claim is stated under an invariant: it cites an inv or a reset claim, and the citation is established only by gen over a job list that holds the cited claims; no receipt row is written for an unresolved citation",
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

/// The `iface` field: `K=<n>`, then `,env=<64 hex>`, `,inv=<64 hex>` and `,rst=<64 hex>`,
/// each optional, in that order, at least one present. `K` is 1 except for a `bmc(N)` row.
fn iface_grammar(s: &str) -> Result<(), Failure> {
    let bad = || {
        Failure::finding(
            Code::Hw10,
            "the iface field must be K=<n>,env=<hex>,inv=<hex>,rst=<hex> (each part after K optional, at least one present)",
        )
    };
    let mut parts = s.split(',');
    let k_ok = parts
        .next()
        .and_then(|k| k.strip_prefix("K="))
        .is_some_and(|n| {
            !n.is_empty()
                && n.len() <= 3
                && n.bytes().all(|b| b.is_ascii_digit())
                && !n.starts_with('0')
        });
    if !k_ok {
        return Err(bad());
    }
    let rest: Vec<&str> = parts.collect();
    let order: Vec<&str> = rest
        .iter()
        .map(|p| p.split('=').next().unwrap_or(""))
        .collect();
    let shape_ok = matches!(
        order.as_slice(),
        ["env"]
            | ["inv"]
            | ["rst"]
            | ["env", "inv"]
            | ["env", "rst"]
            | ["inv", "rst"]
            | ["env", "inv", "rst"]
    );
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

/// The value of one part of an `iface` field (`inv`, `rst`, `env`), if present. The field is
/// a row's own text, already validated by [`iface_grammar`] when it was rendered.
pub(crate) fn iface_part<'a>(iface: &'a str, name: &str) -> Option<&'a str> {
    iface
        .split(',')
        .find_map(|p| p.strip_prefix(name).and_then(|r| r.strip_prefix('=')))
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
        || crate::labels::bmc_label_bound(label).is_some()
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
    /// The fields of a row must tell one story (VER18 8.2): the method and `k` follow from the
    /// kind, a row that cites is a stated-under-`Inv` row and the reverse, and a label of the
    /// induction family belongs to an invariant row. A row that does not is one somebody built
    /// by hand (or a bug), and is refused rather than printed.
    fn consistent(&self) -> Result<(), Failure> {
        let bad = |m: &str| Err(Failure::finding(Code::Hw10, m.to_string()));
        let citing = self.inv.is_some() || self.reset.is_some();
        if citing != !self.cites.is_empty() {
            return bad("a row cites rows exactly when it states an inv or a reset");
        }
        if citing && (self.inv.is_none() || self.reset.is_none()) {
            return bad("a row that cites an invariant must also cite its reset claim");
        }
        let (method, k) = (self.method, self.k);
        match self.kind {
            Some(RowKind::Reset) => {
                if method != Method::SatDrat || k.is_some() || citing {
                    return bad("a reset row is a sat-drat row with no k and no citation");
                }
            }
            Some(RowKind::InvariantBase | RowKind::InvariantStep) => {
                if method != Method::Induction || k != Some(1) || citing {
                    return bad("an invariant row is an induction row with k 1 and no citation");
                }
            }
            Some(RowKind::Bmc) => {
                if method != Method::SatDrat || k != self.bounded || k.is_none() || citing {
                    return bad(
                        "a bmc row is a sat-drat row whose k is its bound, with no citation",
                    );
                }
            }
            Some(RowKind::StepEquiv) => {
                if method == Method::Induction || k.is_some() || !citing {
                    return bad("a step-equiv kind belongs to a row stated under an invariant");
                }
            }
            None => {
                if method == Method::Induction || citing {
                    return bad("an induction row, or a row that cites, needs its kind");
                }
            }
        }
        if self.control == ControlKind::SatResetNetwork
            && !matches!(
                self.kind,
                Some(RowKind::Reset | RowKind::InvariantBase | RowKind::Bmc)
            )
        {
            return bad("the reset-network control belongs to a reset, base or bmc row");
        }
        if self.label == crate::labels::LABEL_INDUCTION
            && !matches!(
                self.kind,
                Some(RowKind::InvariantBase | RowKind::InvariantStep)
            )
        {
            return bad("the induction label belongs to an invariant row");
        }
        Ok(())
    }

    /// The row as one line (no trailing newline), after validating every free-text field.
    pub fn render(&self) -> Result<String, Failure> {
        id_token("a claim id", &self.id)?;
        refuse_citations(self.inv.as_deref(), self.reset.as_deref(), &self.cites)?;
        id_token("a module name", &self.module)?;
        for c in &self.cites {
            id_token("a cited row id", c)?;
        }
        if self.cites.len() > MAX_CITES {
            return Err(Failure::finding(
                Code::Hw10,
                "a row cites more rows than the receipt allows",
            ));
        }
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
            ControlKind::SatResetNetwork => "sat-reset-network",
            ControlKind::Killed => "killed",
        };
        let conj = self
            .conj_controls
            .map_or_else(|| "-".to_string(), |(k, n)| format!("{k}/{n}"));
        if let Some(n) = crate::labels::bmc_label_bound(&self.label) {
            if self.kind != Some(RowKind::Bmc) || self.bounded != Some(n) {
                return Err(Failure::finding(
                    Code::Hw10,
                    "a bmc label needs a bmc row whose bound is the label's N",
                ));
            }
        } else if self.kind == Some(RowKind::Bmc) {
            return Err(Failure::finding(
                Code::Hw10,
                "a bmc row must carry the bmc(N) label",
            ));
        }
        self.consistent()?;
        // The slice 2 fields exist only on a row of a new kind or a citing row.
        let tail = if self.kind.is_some() {
            let kind = self
                .kind
                .ok_or_else(|| Failure::finding(Code::Hw10, "a row that cites needs a kind"))?;
            let cites = if self.cites.is_empty() {
                "-".to_string()
            } else {
                self.cites.join(",")
            };
            format!(
                " kind {} bounded {} cites {cites}",
                kind.as_str(),
                dash(&self.bounded)
            )
        } else {
            if self.bounded.is_some() {
                return Err(Failure::finding(
                    Code::Hw10,
                    "a row with a bound needs a kind",
                ));
            }
            String::new()
        };
        Ok(format!(
            "claim {} netlist {} module {} module-sha {} method {} k {} domain {} cases {} and {} vars {} clauses {} cnf {} spec {} abs {} iface {} inv {} reset {} env {} verdict {} collapsed {} control {} control-index {} conj-controls {} witness {} diff-start {} label {}{tail}",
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
    /// One report per job, in job order. A citing row's `cites` is filled (the closure has
    /// been established), so the rows here are the rows of the text.
    pub reports: Vec<Report>,
    /// Every row of the text, in order (the rows of `reports`, flattened).
    pub rows: Vec<Row>,
}

/// A job that emitted no row, and why (VER18 8.8: absence is the fail-closed signal; the run
/// says why).
#[derive(Clone, Debug)]
pub struct Refusal {
    /// The claim id of the job.
    pub claim: String,
    /// Why it emitted nothing: its own failure, or the citation that could not be established.
    pub failure: Failure,
}

/// The result of [`closure`]: which jobs emitted rows and which did not.
#[derive(Clone, Debug)]
pub struct Closure {
    /// The rows of every job that passed **and** whose citations hold, in job order.
    pub emitted: Vec<Row>,
    /// Every job that emitted nothing, in job order.
    pub refused: Vec<Refusal>,
    /// The report of each job that passed its own gates (whether or not its citations held).
    pub reports: Vec<Option<Report>>,
}

fn hw10(m: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw10, m)
}

/// The job a citation names, which must be a claim of kind `want` (VER18 8.8). A claim that
/// cites itself, or a claim of the wrong kind, is refused: a citation target must be an
/// `invariant` or `reset` claim, and those cite nothing, so **no citation cycle can exist** in
/// this slice (a cycle needs the `refine` claim and a non-empty don't-care set, VER18 5.3).
fn target(jobs: &[Job<'_>], id: &str, want: Kind, what: &str) -> Result<usize, Failure> {
    let Some(j) = jobs.iter().position(|j| j.claim.id == id) else {
        return Err(hw10(format!(
            "the cited {what} claim {} is not in the job list",
            echo(id)
        )));
    };
    if jobs[j].claim.kind != want {
        return Err(hw10(format!(
            "the cited {what} claim {} is not a claim of that kind",
            echo(id)
        )));
    }
    Ok(j)
}

/// The citations of job `k` that can be checked before anything is proved: the cited claims
/// exist, are of the right kind, and the citing claim states its `Rst`. Returns the positions
/// of the cited `invariant` and `reset` jobs, or `None` for a claim that cites nothing.
fn pre_check(jobs: &[Job<'_>], k: usize) -> Result<Option<(usize, usize)>, Failure> {
    let c = &jobs[k].claim;
    let (inv, reset) =
        match (&c.inv_id, &c.reset) {
            (None, None) => return Ok(None),
            (Some(i), Some(r)) => (i, r),
            _ => return Err(hw10(
                "a claim that cites an invariant must also cite its reset claim, and the reverse",
            )),
        };
    if c.kind != Kind::Step {
        return Err(hw10(
            "only a step-equiv claim is stated under an invariant (a comb-equiv claim has no state)",
        ));
    }
    if c.rst.is_none() {
        return Err(hw10(
            "a claim stated under an invariant must state its Rst predicate (with_rst) so that the citation can be checked structurally against the cited rows",
        ));
    }
    let a = target(jobs, inv, Kind::Invariant, "invariant")?;
    let b = target(jobs, reset, Kind::Reset, "reset")?;
    Ok(Some((a, b)))
}

/// The structural citation check of VER18 8.8, on the rows the jobs produced: every cited row
/// is about the same module, and the cited `iface` parts (`inv`, `rst`, and `env`: both absent
/// or equal) equal the citing row's. Returns the sorted ids of the rows cited.
fn structural(
    citing: &[Row],
    inv_rows: &[Row],
    reset_rows: &[Row],
) -> Result<Vec<String>, Failure> {
    if inv_rows.is_empty() || reset_rows.is_empty() {
        return Err(hw10("a cited claim has no rows"));
    }
    for r in citing {
        let r_iface = r.iface.as_deref().unwrap_or("");
        for (cited, parts) in [
            (inv_rows, &["inv", "rst", "env"][..]),
            (reset_rows, &["rst", "env"][..]),
        ] {
            for c in cited {
                if c.module_sha != r.module_sha {
                    return Err(hw10(format!(
                        "the cited row {} is about a different module than the citing row {}",
                        echo(&c.id),
                        echo(&r.id)
                    )));
                }
                let c_iface = c.iface.as_deref().unwrap_or("");
                for part in parts {
                    match (iface_part(c_iface, part), iface_part(r_iface, part)) {
                        (Some(a), Some(b)) if a == b => {}
                        // The environment is optional: a claim proved under no `Env` and a
                        // claim proved under one are about different input spaces.
                        (None, None) if *part == "env" => {}
                        _ => {
                            return Err(hw10(format!(
                                "the {part} digest of the citing row {} is not the cited row {}'s: the citation names a different predicate",
                                echo(&r.id),
                                echo(&c.id)
                            )))
                        }
                    }
                }
            }
        }
    }
    let mut ids: Vec<String> = inv_rows
        .iter()
        .chain(reset_rows)
        .map(|r| r.id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// The validated, ordered run of every job. `strict` stops at the first job that fails.
fn run_jobs(
    chip: &str,
    limits: &Limits,
    jobs: &[Job<'_>],
    strict: bool,
) -> Result<Vec<Result<Report, Failure>>, Failure> {
    check_chip(chip)?;
    if jobs.is_empty() {
        return Err(hw10(
            "a receipt needs at least one claim: an empty job list would print a receipt that says nothing, and an empty list is how a dropped claim looks",
        ));
    }
    limits.validate()?;
    let prefix = format!("gate/{chip}/");
    for (k, job) in jobs.iter().enumerate() {
        if !job.claim.id.starts_with(&prefix) || job.claim.id.len() == prefix.len() {
            return Err(hw10(format!(
                "claim id {:?} must start with {prefix} and name a claim",
                echo(&job.claim.id)
            )));
        }
        // A citation is resolved by claim id, so ids are unique.
        if jobs[..k].iter().any(|j| j.claim.id == job.claim.id) {
            return Err(hw10(format!("duplicate claim id {}", echo(&job.claim.id))));
        }
    }
    let mut results: Vec<Result<Report, Failure>> = Vec::with_capacity(jobs.len());
    for k in 0..jobs.len() {
        let r = match pre_check(jobs, k) {
            Err(e) => Err(e),
            Ok(_) => prove(&jobs[k].claim, jobs[k].net, limits),
        };
        let failed = r.is_err();
        results.push(r);
        if failed && strict {
            break;
        }
    }
    Ok(results)
}

/// Run every job and resolve the citations (VER18 8.8). A job emits rows only if it passed
/// every gate **and** every claim it cites passed in this run and carries the same `inv` and
/// `rst` digests; otherwise it emits none and its [`Refusal`] says why. Unlike [`gen`], a
/// failing job does not stop the run: the manifest emitter needs to know which claims are
/// absent. Errors in the job list itself (an empty list, a bad chip, a duplicate id, a limit
/// above its ceiling) are `Err`.
pub fn closure(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<Closure, Failure> {
    let results = run_jobs(chip, limits, jobs, false)?;
    let mut emitted: Vec<Row> = Vec::new();
    let mut refused = Vec::new();
    let mut reports: Vec<Option<Report>> = Vec::with_capacity(jobs.len());
    for (k, r) in results.iter().enumerate() {
        reports.push(r.as_ref().ok().cloned());
        let claim = jobs[k].claim.id.clone();
        let own = match r {
            Ok(rep) => rep,
            Err(e) => {
                refused.push(Refusal {
                    claim,
                    failure: e.clone(),
                });
                continue;
            }
        };
        match resolve(jobs, &results, k, own) {
            Ok(rows) => {
                // A row id is unique in a receipt (a bmc claim named like another claim's
                // row would otherwise print the same id twice).
                if let Some(dup) = rows.iter().find(|r| emitted.iter().any(|e| e.id == r.id)) {
                    refused.push(Refusal {
                        claim,
                        failure: hw10(format!("duplicate row id {}", echo(&dup.id))),
                    });
                } else {
                    emitted.extend(rows);
                }
            }
            Err(e) => refused.push(Refusal { claim, failure: e }),
        }
    }
    Ok(Closure {
        emitted,
        refused,
        reports,
    })
}

/// The rows of job `k` with their `cites` filled, or why the citation does not hold.
fn resolve(
    jobs: &[Job<'_>],
    results: &[Result<Report, Failure>],
    k: usize,
    own: &Report,
) -> Result<Vec<Row>, Failure> {
    let Some((a, b)) = pre_check(jobs, k)? else {
        return Ok(own.rows.clone());
    };
    let cited = |j: usize| -> Result<&Report, Failure> {
        results[j].as_ref().map_err(|e| {
            hw10(format!(
                "the cited claim {} did not pass ({}), so nothing that rests on it is emitted",
                echo(&jobs[j].claim.id),
                e.code().map_or("internal error", Code::as_str)
            ))
        })
    };
    let (inv, reset) = (cited(a)?, cited(b)?);
    let ids = structural(&own.rows, &inv.rows, &reset.rows)?;
    let mut rows = own.rows.clone();
    for r in &mut rows {
        r.cites = ids.clone();
    }
    Ok(rows)
}

/// Run every job and render the receipt. Fails on the first job that does not pass every gate
/// (or whose citation cannot be established): there is no partial receipt. For a run that
/// reports which jobs were refused, see [`closure`].
pub fn gen(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<Generated, Failure> {
    let results = run_jobs(chip, limits, jobs, true)?;
    let mut text = header(chip, limits);
    let mut reports = Vec::with_capacity(jobs.len());
    let mut all_rows: Vec<Row> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    // A strict run stops at its first failure, so `results` may be shorter than `jobs`; a
    // failure takes precedence over every citation question (and over the cited job that
    // never ran).
    if let Some(Err(e)) = results.iter().find(|r| r.is_err()) {
        return Err(e.clone());
    }
    for k in 0..jobs.len() {
        let Some(Ok(own)) = results.get(k) else {
            return Err(Failure::Internal("a job produced no result".to_string()));
        };
        let rows = resolve(jobs, &results, k, own)?;
        for row in &rows {
            if seen.contains(&row.id) {
                return Err(hw10(format!("duplicate row id {}", echo(&row.id))));
            }
            seen.push(row.id.clone());
            text.push_str(&row.render()?);
            text.push('\n');
        }
        let mut report = own.clone();
        report.rows = rows.clone();
        reports.push(report);
        all_rows.extend(rows);
    }
    text.push_str("end\n");
    Ok(Generated {
        text,
        reports,
        rows: all_rows,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BvDomain, Pred, SpecIo};

    struct Any;
    impl Pred for Any {
        fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
            io.inputs[0].clone()
        }
    }

    struct AnySpec;
    impl crate::Spec for AnySpec {
        fn eval<D: BvDomain>(&self, _d: &mut D, _io: &SpecIo<D::V>) -> crate::SpecOut<D::V> {
            crate::SpecOut {
                outputs: vec![],
                next: None,
            }
        }
    }

    fn net() -> FlatNetlist {
        FlatNetlist {
            top: "n".into(),
            inputs: vec![hnl_flat::InputPort {
                name: "a".into(),
                width: 1,
            }],
            outputs: vec![],
            flops: vec![],
            cells: vec![],
            symbols: vec![],
        }
    }

    #[test]
    fn a_half_stated_citation_is_refused_before_anything_is_proved() {
        let n = net();
        let mut c = Claim::invariant("a/b/i", "s", &Any).with_predicate(&Any);
        c.inv_id = Some("a/b/x".into());
        let jobs = [Job { claim: c, net: &n }];
        let e = pre_check(&jobs, 0).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        let c = Claim::comb("a/b/c", "s", &AnySpec);
        let mut c = c;
        c.inv_id = Some("a/b/x".into());
        c.reset = Some("a/b/y".into());
        let jobs = [Job { claim: c, net: &n }];
        let e = pre_check(&jobs, 0).unwrap_err();
        assert!(e.to_string().contains("comb-equiv"), "{e}");
        let mut c = Claim::invariant("a/b/i", "s", &Any).with_predicate(&Any);
        c.reset = Some("a/b/y".into());
        let jobs = [Job { claim: c, net: &n }];
        assert!(pre_check(&jobs, 0).is_err());
    }

    #[test]
    fn a_citation_that_names_no_rows_is_refused() {
        let e = structural(&[], &[], &[]).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        let r = row(Some("K=1,inv=a,rst=b"));
        let e = structural(std::slice::from_ref(&r), std::slice::from_ref(&r), &[]).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    }

    fn row(iface: Option<&str>) -> Row {
        Row {
            id: "gate/c/x".into(),
            netlist: "n".into(),
            module: "m".into(),
            module_sha: "s".into(),
            method: Method::SatDrat,
            k: None,
            domain: "-".into(),
            cases: None,
            ands: None,
            vars: None,
            clauses: None,
            cnf: None,
            spec: "p".into(),
            abs: None,
            iface: iface.map(str::to_string),
            inv: None,
            reset: None,
            env: None,
            verdict: RowVerdict::Unsat,
            collapsed: Collapsed::No,
            control: ControlKind::Sat,
            control_index: None,
            conj_controls: None,
            witness: false,
            diff_start: None,
            label: String::new(),
            kind: None,
            bounded: None,
            cites: vec![],
        }
    }

    #[test]
    fn a_cited_row_must_carry_every_required_interface_part() {
        // Both rows lack the invariant digest: absent on both sides is not agreement, except
        // for the optional environment.
        let r = row(Some("K=1,rst=b"));
        let e = structural(
            std::slice::from_ref(&r),
            std::slice::from_ref(&r),
            std::slice::from_ref(&r),
        )
        .unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        assert!(e.to_string().contains("inv digest"), "{e}");
        // With every required part present on both sides and no env at all, it holds.
        let r = row(Some("K=1,inv=a,rst=b"));
        assert!(structural(
            std::slice::from_ref(&r),
            std::slice::from_ref(&r),
            std::slice::from_ref(&r)
        )
        .is_ok());
    }

    #[test]
    fn the_iface_grammar_rejects_malformed_depths() {
        for bad in ["K=", "K=0", "K=0001", "K=x", "J=1", "K=1234", ""] {
            assert!(iface_grammar(bad).is_err(), "{bad:?} must not be an iface");
        }
    }
}
