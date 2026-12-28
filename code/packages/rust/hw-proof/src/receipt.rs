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
    /// The second form of the `reset` claim (VER18 5.3): one clock from any state with `Rst`
    /// reaches `Boundary and Inv and Init_A(abs)`. It cites nothing; a `refine` row cites it.
    ResetSecondForm,
    /// A `refine` claim (VER18 5.6): one row, citing an `invariant` claim and a second-form
    /// `reset` claim.
    Refine,
    /// The `init` row of a system with no reset pin (VER04y 6.1): for all `s` with `I.init(s)`,
    /// `Boundary(s)` and `A.init(abs(s))` and `A.inv(abs(s))`. It cites nothing; the `refine`
    /// row of the same system cites it.
    Init,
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
            RowKind::ResetSecondForm => "reset-second-form",
            RowKind::Refine => "refine",
            RowKind::Init => "init",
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
    /// Per-conjunct controls killed over total (VER18 7.2). Always `n/n` on an emitted row:
    /// a self-check that the engine reads each compared conjunct and that the model replays,
    /// **not** independent evidence that the conjunct is necessary (once the obligation is
    /// UNSAT and its premise is witnessed, the negated conjunct is satisfiable by logic
    /// alone). The evidence that the netlist matters is the `control` field.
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
    /// The brick key and contract digest of a row of a brick claim (ING05 2.4): printed as the
    /// last seven words of the trailer. `None` for every row of a chip.
    pub brick: Option<crate::brick::BrickTag>,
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
    // A refine row that cites no inv and no reset (a system's: it rests on its sibling `init` row)
    // reads no more than Tested alone. Every committed netlist refine row cites an inv and a reset
    // and was already Tested here, so keying on the kind changes no Ingot-4 rung.
    if row.inv.is_some() || row.reset.is_some() || row.kind == Some(RowKind::Refine) {
        return Rung::Tested;
    }
    own_rung(row)
}

/// The rung of every row of a receipt, citations resolved (VER18 8.8). Index `k` of the result
/// is the rung of `rows[k]`.
///
/// `rows` may be anything a caller built by hand, so this function trusts nothing: it runs
/// the same per-row audit as `gen` runs on what it emits (the private `audit_row`), and a row that
/// fails it ranks `Tested`, the lowest rung.
///
/// ```text
///   the row fails the audit (inconsistent fields, an id used twice,
///   a citation that does not close)                                   tested
///   the row cites nothing                                             its own rung
///   the row cites                                                     min(its own rung, each cited row's rung)
/// ```
///
/// A cited row cites nothing itself (the audit requires it), so one level of `min` is the
/// whole fixed point, and the work is linear in the size of the rows: every `cites` list is
/// at most `MAX_CITES` long or the row fails the audit before the list is walked.
///
/// **Advisory for hand-built rows.** A row does not record how many conjuncts its invariant
/// has, so the audit can check only the conjuncts a citing row names. A row set from which
/// one conjunct's `base` and `step` rows *and* their `cites` entries were removed still ranks
/// the citing row by the rows that remain. Rows that `gen` produced cite every row of the
/// target job, so for them the rung is exact; trust it for anything else only after `check`.
pub fn rungs(rows: &[Row]) -> Vec<Rung> {
    let refs: Vec<&Row> = rows.iter().collect();
    let index = Index::of(&refs);
    let alone: Vec<Rung> = (0..refs.len())
        .map(|k| match audit_row(&refs, &index, k) {
            Ok(()) => own_rung(refs[k]),
            Err(_) => Rung::Tested,
        })
        .collect();
    refs.iter()
        .enumerate()
        .map(|(k, row)| {
            // A row that failed the audit is already `Tested`: its `cites` list (possibly
            // enormous) is not walked. A row that passed has at most `MAX_CITES` cites, each
            // of which resolves.
            if alone[k] == Rung::Tested {
                return Rung::Tested;
            }
            row.cites
                .iter()
                .map(|c| index.unique(c).map_or(Rung::Tested, |j| alone[j]))
                .fold(alone[k], Rung::min)
        })
        .collect()
}

/// The most rows one row may cite (a bound on the line length).
pub(crate) const MAX_CITES: usize = 256;

/// The 25 fixed fields of a `claim` row, in file order (VER18 8.2): the single table
/// [`Row::render`] writes by and `brick::parse_row_line` reads by. (The report's reader keeps its
/// own copy on purpose: two independent readers are the point.)
pub(crate) const ROW_FIELDS: [&str; 25] = [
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

/// The `domain` field: `-`, `full`, or `restricted:` and one or more ids joined by `+`. An
/// empty list (`restricted:`) says the domain was narrowed and not by what: refused.
pub(crate) fn domain_grammar(s: &str) -> Result<(), Failure> {
    token("a domain", s)?;
    let ok = match s.strip_prefix("restricted:") {
        Some(ids) => ids.split('+').all(|id| id_token("a domain id", id).is_ok()),
        None => s == "-" || s == "full",
    };
    if ok {
        Ok(())
    } else {
        Err(Failure::finding(
            Code::Hw10,
            "a domain must be -, full, or restricted:<id>[+<id>...] with no empty id",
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

/// A number as a receipt writes it: ASCII digits, no sign, no leading zero except `0` itself.
pub(crate) fn plain_u64(t: &str) -> Option<u64> {
    let digits = !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !digits || (t.len() > 1 && t.starts_with('0')) {
        return None;
    }
    t.parse().ok()
}

/// 64 lower-case hex digits (a SHA-256).
pub(crate) fn hex64(what: &str, s: &str) -> Result<(), Failure> {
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

/// `warrant:` and 64 lower-case hex digits: what the `netlist` and `module-sha` fields of an
/// `init` row or a system `refine` row say the row is about (the document of a system with no
/// reset pin, VER04y 7.1). An `hnlf-sha256:` id is refused here on purpose: a netlist always has
/// a reset pin, so no netlist system emits these rows, and a forged one must not pass for it.
/// Every other row keeps the stricter [`sha_id`].
pub(crate) fn system_id(what: &str, s: &str) -> Result<(), Failure> {
    match s.strip_prefix("warrant:") {
        Some(h) => hex64(what, h),
        None => Err(Failure::finding(
            Code::Hw10,
            format!(
                "{what} of a system with no reset pin must be warrant:<64 hex digits> (got {} bytes)",
                s.len()
            ),
        )),
    }
}

/// `hnlf-sha256:` and 64 lower-case hex digits (an HNLF identity).
pub(crate) fn sha_id(what: &str, s: &str) -> Result<(), Failure> {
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
    if s.split(',')
        .nth(1)
        .is_some_and(|p| p.starts_with("boundary="))
    {
        return refine_iface_grammar(s);
    }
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

/// The `iface` of a `refine` or second-form `reset` row (VER18 8.2):
///
/// ```text
///   K=<n>,boundary=<h>,bonly=<name>:<h>[+<name>:<h>...],inv=<h>,abs=<h>,rst=<h>[,env=<h>],
///        init=<h>,mach=<h>
///        [,ext=<h>,done=<h>[,obs=<h>],memory=<names>,optional=<names>,ignored=<names>,
///         data=<names>,reset=<names>,mem=<n>]   (the last group: a refine row only)
/// ```
///
/// `bonly` may be empty (a claim whose Boundary has no conjunct has nothing to list). Each of
/// the five name lists is `name+name+...` (sorted, possibly empty), and `mem` is the number of
/// names in `memory`.
fn refine_iface_grammar(s: &str) -> Result<(), Failure> {
    let bad = || {
        Failure::finding(
            Code::Hw10,
            "the iface field of a refine row must follow the refine grammar (K, boundary, bonly, inv, abs, rst, optional env, init, mach, then ext, done, optional obs, memory, optional, ignored, data, reset, mem)",
        )
    };
    let parts: Vec<&str> = s.split(',').collect();
    let at = std::cell::Cell::new(0usize);
    let next = |name: &str| -> Option<&str> {
        let v = parts.get(at.get())?.strip_prefix(name)?.strip_prefix('=')?;
        at.set(at.get() + 1);
        Some(v)
    };
    let k = next("K").ok_or_else(bad)?;
    if k.is_empty() || k.len() > 2 || !k.bytes().all(|b| b.is_ascii_digit()) || k.starts_with('0') {
        return Err(bad());
    }
    hex64("an iface digest", next("boundary").ok_or_else(bad)?)?;
    let bonly = next("bonly").ok_or_else(bad)?;
    if !bonly.is_empty() {
        for item in bonly.split('+') {
            let (name, h) = item.rsplit_once(':').ok_or_else(bad)?;
            if name.is_empty() || name.contains(':') {
                return Err(bad());
            }
            token("a boundary conjunct name", name)?;
            hex64("an iface digest", h)?;
        }
    }
    let inv = next("inv").ok_or_else(bad)?;
    if inv != "none" {
        hex64("an iface digest", inv)?;
    }
    for name in ["abs", "rst"] {
        hex64("an iface digest", next(name).ok_or_else(bad)?)?;
    }
    if let Some(h) = next("env") {
        hex64("an iface digest", h)?;
    }
    for name in ["init", "mach"] {
        hex64("an iface digest", next(name).ok_or_else(bad)?)?;
    }
    // `ainv` (the machine has an A.inv) and `iinit` (an init row's I.init), each optional.
    for name in ["ainv", "iinit"] {
        if let Some(h) = next(name) {
            hex64("an iface digest", h)?;
        }
    }
    if parts.get(at.get()).is_some_and(|p| p.starts_with("ext=")) {
        hex64("an iface digest", next("ext").ok_or_else(bad)?)?;
        hex64("an iface digest", next("done").ok_or_else(bad)?)?;
        if let Some(h) = next("obs") {
            hex64("an iface digest", h)?;
        }
        let mut named = 0usize;
        for list in ["memory", "optional", "ignored", "data", "reset"] {
            let names = next(list).ok_or_else(bad)?;
            if names.is_empty() {
                continue;
            }
            let mut last = "";
            for name in names.split('+') {
                id_token("a port name", name)?;
                // Sorted and without repeats: one reading of the same claim.
                if name <= last {
                    return Err(bad());
                }
                last = name;
                if list == "memory" {
                    named += 1;
                }
            }
        }
        let m = next("mem").ok_or_else(bad)?;
        if m.is_empty()
            || m.len() > 3
            || !m.bytes().all(|b| b.is_ascii_digit())
            || m.parse::<usize>().ok() != Some(named)
        {
            return Err(bad());
        }
    }
    // The parts a document of machines adds (VER04y 7.1): all four, in order, or none.
    if let Some(name) = next("impl") {
        id_token("a machine name", name)?;
        id_token("a machine name", next("spec").ok_or_else(bad)?)?;
        hex64("an iface digest", next("layout").ok_or_else(bad)?)?;
        let shared = next("shared").ok_or_else(bad)?;
        for name in shared.split('+') {
            id_token("a shared model name", name)?;
        }
    }
    if at.get() != parts.len() {
        return Err(bad());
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
pub(crate) fn known_label(label: &str) -> bool {
    use crate::labels::*;
    [
        LABEL_ENUM_FULL,
        LABEL_ENUM_RESTRICTED,
        LABEL_SAT_DRAT,
        LABEL_INDUCTION,
        LABEL_REFINE_OBS,
        LABEL_REFINE_WRAPPED,
        LABEL_REFINE_NO_OBS,
        LABEL_REFINE_SYSTEM,
        LABEL_INIT_SYSTEM,
        LABEL_INDUCTION_SYSTEM,
    ]
    .contains(&label)
        || is_warrant_label(label)
        || crate::labels::bmc_label_bound(label).is_some()
        || [
            CollapseReason::ConstantFold,
            CollapseReason::PropagationOnly,
        ]
        .into_iter()
        .any(|r| label == label_sat_collapsed(r))
}

/// The labels of a `refine` row over a system with no reset pin.
fn is_system_refine_label(label: &str) -> bool {
    label == crate::labels::LABEL_REFINE_SYSTEM || crate::labels::is_warrant_label(label)
}

fn dash<T: ToString>(v: &Option<T>) -> String {
    v.as_ref().map_or_else(|| "-".to_string(), T::to_string)
}

impl Row {
    /// Whether this row may be cited for `gate.isa-equivalence` (VER18 5.6): a `refine` row
    /// that observed its memory ports (the [`LABEL_REFINE_OBS`](crate::labels::LABEL_REFINE_OBS)
    /// label), observed each of `required_memory` as a memory port, **declared each of
    /// `required_data` as a data input**, declared **exactly `required_reset`** as its reset
    /// inputs, and was proved under **no environment assumption**.
    /// A row without memory observations says "correct given supplied bytes" and is never a
    /// basis for ISA equivalence, whatever else it proves.
    ///
    /// **What a `true` means** (on a row from [`gen`](crate::gen) or accepted by
    /// [`check`](crate::check)): for *every* value of every input that is not a named reset
    /// pin, at every clock (so for every content of the cut memory and every level of every
    /// control pin) and with the reset pins held where `Rst` is false, the netlist refines
    /// the machine of the row's `spec`, and the named memory ports carry what the machine
    /// says. No predicate the claimant supplied narrows the data or the control inputs.
    ///
    /// **All three lists must be non-empty.** The consumer, not the claimant, knows which
    /// pins of the netlist are the cut memory's address and data (`rom_addr`, `rom_data`)
    /// and which are reset (`rst`). With an empty `required_data` the row's own word for
    /// "the data input" would be taken, and a claim that declared a spare pin the data input
    /// would pass. With an empty `required_memory` a claim that observed some other pin as
    /// "memory" would pass. With an empty `required_reset` whatever the claim called reset
    /// would pass. So an empty list answers `false`.
    ///
    /// The names are read from the row's own `iface` (`memory=`, `data=`, `reset=`), not from
    /// its label: a claim that declared `acc` its memory port and ignored the real address
    /// output has the label but not the port a client such as `rom_addr` needs. The row must
    /// also tell one story ([`Row::render`] would print it: the label, `mem`, `K` and the
    /// grammar agree, it cites what it states), and a row whose obligation folded to a
    /// constant (nothing was left to prove) is never a basis.
    ///
    /// Why `required_data` (the memory-port rule, VER18 5.6): the engine proves that the cone
    /// of each memory port holds no *declared* data input, so the rule is only as good as the
    /// declaration. A claim that declared a spare pin its data input would pass the rule while
    /// the real ROM byte reached the address. The engine refuses a claim that leaves an input
    /// unclassified, but a consumer must still say which input **is** the cut memory's data:
    /// this predicate is true only when the row's `data=` list contains every name in
    /// `required_data`.
    ///
    /// Why no environment: an `Env` narrows the inputs the obligation ranges over, and it can
    /// pin exactly the data input whose dependence the rule exists to expose (`rom[2:0] = 0`
    /// makes `addr = pc xor rom` look independent of the ROM). `ISA equivalence` quantifies
    /// over every ROM content, so a row stated under an `Env` is refused here, whether the
    /// environment shows in the row's `env` field or in the `env=` part of its `iface`. (A
    /// claimant that wants a basis for ISA equivalence states the machine without an `Env`.)
    ///
    /// Why `required_reset`, compared **exactly**: the refinement assumes `NOT Rst` at every
    /// clock, so `Rst` is an `Env` stated by its negation. `Rst = rst | rom[3]` hides every
    /// ROM byte with bit 3 set; `Rst = rst | test` hides every clock with the TEST pin high
    /// (for a CPU whose conditional jump reads TEST, every taken-on-TEST branch). The row
    /// carries only the *digest* of `Rst`, from which its cone cannot be read. So the engine
    /// refuses (`HW10`) a memory-observing claim, and its second-form reset claim, whose
    /// `Rst` reads any bit that is not a declared **reset input**
    /// ([`Refinement::reset_input`](crate::Refinement::reset_input)), and writes those inputs
    /// in the row as `reset=`. A `LABEL_REFINE_OBS` row with `reset=rst` exists only if `Rst`
    /// read nothing but `rst`, in `gen` and again in every `check` (which rebuilds the claim
    /// and compares the row). This predicate then requires the row's reset list to be the
    /// consumer's list, no more and no fewer: an extra name is a pin whose values the
    /// refinement may have left out; a missing one is a reset the consumer expected.
    ///
    /// The other claimant predicates cannot narrow an input: `Boundary` and `Inv` read state
    /// bits only and are re-established by the refine obligation and the second form; `done`,
    /// `ext`, `obs`, `step` and `Init_A` are compared, not assumed (their identity is the
    /// row's `spec`); the class predicates only add non-vacuity witnesses.
    ///
    /// What is left to the consumer: `Rst` may be any satisfiable, falsifiable function of
    /// the named reset pins. With one one-bit pin that is `rst` or `not rst` (the polarity);
    /// the refinement covers the other level, and the second form proves that the `Rst` level
    /// really resets. A consumer that names several reset pins accepts any function of them.
    ///
    /// **Scope.** This is a per-row predicate. It does not resolve citations: it never looks
    /// at the invariant or reset rows the row cites (their `env` is checked for agreement by
    /// the citation closure, not here). It is meaningful only on rows produced by
    /// [`gen`](crate::gen) or accepted by [`check`](crate::check), which have resolved them.
    pub fn supports_isa_equivalence(
        &self,
        required_memory: &[&str],
        required_data: &[&str],
        required_reset: &[&str],
    ) -> bool {
        let Some(iface) = self.iface.as_deref() else {
            return false;
        };
        if self.kind != Some(RowKind::Refine)
            || self.label != crate::labels::LABEL_REFINE_OBS
            || matches!(
                self.collapsed,
                Collapsed::Reason(CollapseReason::ConstantFold)
            )
            || self.env.is_some()
            || iface_part(iface, "env").is_some()
            || iface_grammar(iface).is_err()
            || self.consistent().is_err()
        {
            return false;
        }
        let names = |part: &str| -> Vec<&str> {
            iface_part(iface, part)
                .map(|m| m.split('+').filter(|n| !n.is_empty()).collect())
                .unwrap_or_default()
        };
        let (memory, data, reset) = (names("memory"), names("data"), names("reset"));
        // An empty requirement is not "no requirement": the consumer must name the cut
        // memory's address and data ports (see above). `all` over an empty list is true,
        // hence the explicit tests.
        // The reset list is compared as a SET, exactly: a pin the consumer did not name is a
        // pin `Rst` may read, and so a pin whose values the refinement may have left out.
        !required_memory.is_empty()
            && !required_data.is_empty()
            && !required_reset.is_empty()
            && required_memory.iter().all(|r| memory.contains(r))
            && required_data.iter().all(|r| data.contains(r))
            && required_reset.iter().all(|r| reset.contains(r))
            && reset.iter().all(|r| required_reset.contains(r))
    }

    /// The `refine` row of a system with no reset pin: it states no invariant claim and no
    /// reset claim (a system's refine row rests on its sibling `init` row, VER04y 7.1).
    fn is_system_refine(&self) -> bool {
        self.kind == Some(RowKind::Refine)
            && self.inv.is_none()
            && self.reset.is_none()
            && is_system_refine_label(&self.label)
    }

    /// The `inv/base` or `inv/step` row of a system with no reset pin.
    fn is_system_invariant(&self) -> bool {
        matches!(
            self.kind,
            Some(RowKind::InvariantBase | RowKind::InvariantStep)
        ) && self.label == crate::labels::LABEL_INDUCTION_SYSTEM
    }

    /// Any row of a system with no reset pin: it names a `warrant:` document.
    fn is_system_row(&self) -> bool {
        self.kind == Some(RowKind::Init) || self.is_system_refine() || self.is_system_invariant()
    }

    /// The fields of a row must tell one story (VER18 8.2): the method and `k` follow from the
    /// kind, a row that cites is a stated-under-`Inv` row and the reverse, and a label of the
    /// induction family belongs to an invariant row. A row that does not is one somebody built
    /// by hand (or a bug), and is refused rather than printed.
    fn consistent(&self) -> Result<(), Failure> {
        let bad = |m: &str| Err(Failure::finding(Code::Hw10, m.to_string()));
        let citing = self.inv.is_some() || self.reset.is_some();
        // The `refine` row of a system with no reset pin states no inv and no reset claim and
        // cites its sibling `init` row, and only that (VER04y 7.1): `<claim>/refine` cites
        // `<claim>/init`.
        let init_cite = self.is_system_refine() && !self.cites.is_empty();
        if init_cite {
            // `<claim>/init`, and then `<claim>/inv/base` and `<claim>/inv/step` exactly when
            // the claim has an invariant (the `inv=` part is a digest, not `none`).
            let stem = self.id.strip_suffix("/refine");
            let inductive = self
                .iface
                .as_deref()
                .and_then(|i| iface_part(i, "inv"))
                .is_some_and(|v| v != "none");
            let want = stem.map(|stem| {
                let mut v = vec![format!("{stem}/init")];
                if inductive {
                    v.extend([format!("{stem}/inv/base"), format!("{stem}/inv/step")]);
                }
                v
            });
            if want.as_deref() != Some(self.cites.as_slice()) {
                return bad(
                    "the refine row of a system with no reset pin cites its init row, and its inv rows exactly when it has an invariant",
                );
            }
        } else if citing != !self.cites.is_empty() {
            return bad("a row cites rows exactly when it states an inv or a reset");
        }
        // The rows of a system with no reset pin name a `warrant:` document, never a netlist
        // (a netlist always has a reset pin).  This lives here, not only in `render`, because
        // `rungs` audits a hand-built row through `consistent` and never renders it: a netlist
        // refine row relabelled as a system row and paired with a forged init row for the same
        // `hnlf-sha256:` digest would otherwise rank Checked without the netlist's Rst and Inv.
        if self.is_system_row() {
            system_id("a netlist digest", &self.netlist)?;
            system_id("a module digest", &self.module_sha)?;
        }
        // `inv=none`, and the parts a document of machines adds, belong to such rows only.
        let part_of_any = |n: &str| self.iface.as_deref().and_then(|i| iface_part(i, n));
        let system_only = part_of_any("inv") == Some("none")
            || ["impl", "spec", "layout", "shared"]
                .into_iter()
                .any(|n| part_of_any(n).is_some());
        if system_only && !self.is_system_row() {
            return bad("inv=none and the machine parts belong to a system row only");
        }
        if self.label == crate::labels::LABEL_INDUCTION_SYSTEM && !self.is_system_invariant() {
            return bad("the system induction label belongs to an invariant row");
        }
        // The row-level mirror of what the driver refuses a system with no reset pin: its premises
        // are Boundary and Inv only (no Env), and (d) is mandatory for every output (none ignored).
        if self.is_system_refine() {
            let part = |n: &str| self.iface.as_deref().and_then(|i| iface_part(i, n));
            if self.env.is_some() || part("env").is_some() {
                return bad("the refine row of a system with no reset pin states no Env");
            }
            if part("ignored").is_some_and(|l| !l.is_empty()) {
                return bad("the refine row of a system with no reset pin ignores no output");
            }
        }
        // `iinit` (the digest of I.init) belongs to the init row, and every init row has one.
        let iinit = self
            .iface
            .as_deref()
            .is_some_and(|i| iface_part(i, "iinit").is_some());
        if iinit != (self.kind == Some(RowKind::Init)) {
            return bad("an iface carries an iinit digest exactly when the row is an init row");
        }
        if citing && (self.inv.is_none() || self.reset.is_none()) {
            return bad("a row that cites an invariant must also cite its reset claim");
        }
        // An assumed state predicate is always visible: the `inv=` digest is in the `iface`
        // exactly when the row is about a predicate set (invariant, bmc) or cites one. A
        // block row with an `inv=` digest and no citation would be a claim under an
        // assumption nobody proved; a citing row without one would cite nothing checkable.
        let inv_part = self
            .iface
            .as_deref()
            .is_some_and(|i| iface_part(i, "inv").is_some());
        let about_predicates = matches!(
            self.kind,
            Some(
                RowKind::InvariantBase
                    | RowKind::InvariantStep
                    | RowKind::Bmc
                    | RowKind::ResetSecondForm
                    | RowKind::Init
            )
        );
        if inv_part != (about_predicates || citing || init_cite) {
            return bad(
                "a row's iface carries an inv digest exactly when it is an invariant or bmc row or it cites an invariant",
            );
        }
        // A restricted enumeration names what restricted it: the row's env and inv ids.
        if let Some(ids) = self.domain.strip_prefix("restricted:") {
            let want: Vec<&str> = [self.env.as_deref(), self.inv.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            if want.is_empty() || ids != want.join("+") {
                return bad(
                    "a restricted domain names the row's env and inv ids, and at least one",
                );
            }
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
            Some(RowKind::ResetSecondForm) => {
                if method != Method::SatDrat || k.is_some() || citing {
                    return bad(
                        "a second-form reset row is a sat-drat row with no k and no citation",
                    );
                }
            }
            Some(RowKind::Refine) => {
                if method != Method::SatDrat || k.is_none() || !(citing || init_cite) {
                    return bad(
                        "a refine row is a sat-drat row with a k that cites an invariant and a second-form reset (or, for a system with no reset pin, its init row)",
                    );
                }
            }
            Some(RowKind::Init) => {
                if method != Method::SatDrat || k.is_some() || citing || !self.cites.is_empty() {
                    return bad("an init row is a sat-drat row with no k and no citation");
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
                Some(
                    RowKind::Reset
                        | RowKind::ResetSecondForm
                        | RowKind::InvariantBase
                        | RowKind::Bmc
                )
            )
        {
            return bad(
                "the reset-network control belongs to a reset, second-form reset, base or bmc row",
            );
        }
        if self.label == crate::labels::LABEL_INDUCTION
            && !matches!(
                self.kind,
                Some(RowKind::InvariantBase | RowKind::InvariantStep)
            )
        {
            return bad("the induction label belongs to an invariant row");
        }
        self.refine_story()
    }

    /// The part of [`Row::consistent`] that is about the refine family: the refine labels, the
    /// refine `iface` grammar and its `K`, `ext`, `done` and `mem` parts belong to a refine
    /// row (and the second form's grammar to a second-form row), and to no other.
    fn refine_story(&self) -> Result<(), Failure> {
        let bad = |m: &str| Err(Failure::finding(Code::Hw10, m.to_string()));
        let label = self.label.as_str();
        let observed_label = label == crate::labels::LABEL_REFINE_OBS
            || label == crate::labels::LABEL_REFINE_WRAPPED;
        let refine_label = observed_label || label == crate::labels::LABEL_REFINE_NO_OBS;
        let iface = self.iface.as_deref().unwrap_or("");
        let refine_form = iface_part(iface, "boundary").is_some();
        let has = |name: &str| iface_part(iface, name).is_some();
        // The system labels are spoofable on no other kind of row.
        if (is_system_refine_label(label) && !self.is_system_refine())
            || (label == crate::labels::LABEL_INIT_SYSTEM && self.kind != Some(RowKind::Init))
        {
            return bad("a system label belongs to a system refine row or an init row only");
        }
        let parsed = |name: &str| iface_part(iface, name).and_then(|v| v.parse::<u32>().ok());
        match self.kind {
            Some(RowKind::Refine) => {
                let system = self.is_system_refine();
                if !refine_form || !has("ext") || !has("done") || !has("mem") {
                    return bad(
                        "a refine row carries the refine iface with its ext, done and mem parts",
                    );
                }
                if parsed("K").is_none() || parsed("K") != self.k {
                    return bad("the K of a refine row's iface is the row's k");
                }
                let mem = parsed("mem").unwrap_or(0);
                if system {
                    // A system with no reset pin carries its own label (slice 6a).
                    let shared = iface_part(iface, "shared");
                    let observed = ["memory", "optional"]
                        .into_iter()
                        .any(|n| iface_part(iface, n).is_some_and(|l| !l.is_empty()));
                    let names: Vec<&str> = match shared {
                        None | Some("none") => Vec::new(),
                        Some(list) => list.split('+').collect(),
                    };
                    let want = match shared {
                        None => crate::labels::LABEL_REFINE_SYSTEM.to_string(),
                        Some(_) => crate::labels::label_warrant(observed, &names),
                    };
                    if label != want {
                        return bad(
                            "the refine row of a system with no reset pin carries the system label",
                        );
                    }
                } else if !refine_label || observed_label != (mem >= 1) {
                    return bad(
                        "a refine row carries a refine label, and the memory-observed label exactly when it observed a memory port",
                    );
                }
            }
            Some(kind @ (RowKind::ResetSecondForm | RowKind::Init)) => {
                if !refine_form || has("ext") || has("done") || has("mem") || has("obs") {
                    return bad("a second-form reset row carries the refine iface without its ext, done, obs and mem parts");
                }
                if parsed("K") != Some(1) {
                    return bad("the K of a second-form reset row's iface is 1");
                }
                if refine_label {
                    return bad("the refine labels belong to a refine row");
                }
                if (kind == RowKind::Init) != (label == crate::labels::LABEL_INIT_SYSTEM) {
                    return bad(
                        "the init label belongs to an init row, and an init row carries it",
                    );
                }
            }
            Some(RowKind::InvariantBase | RowKind::InvariantStep) if self.is_system_invariant() => {
                if !refine_form || has("ext") || has("done") || has("mem") || has("obs") {
                    return bad("a system invariant row carries the refine iface without its ext, done, obs and mem parts");
                }
                if parsed("K") != Some(1) || has("iinit") {
                    return bad(
                        "the K of a system invariant row's iface is 1, and it has no iinit part",
                    );
                }
            }
            _ => {
                if refine_form || refine_label {
                    return bad("the refine iface and the refine labels belong to refine and second-form rows");
                }
            }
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
        domain_grammar(&self.domain)?;
        // Every other free-form field has a fixed grammar; a row that does not fit it is a row
        // somebody built by hand, and is refused rather than printed.
        // A `warrant:` id belongs to the rows of a system with no reset pin only.
        if self.is_system_row() {
            system_id("a netlist digest", &self.netlist)?;
            system_id("a module digest", &self.module_sha)?;
        } else {
            sha_id("a netlist digest", &self.netlist)?;
            sha_id("a module digest", &self.module_sha)?;
        }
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
        // The slice 2 fields exist only on a row of a new kind or a citing row, and on every row
        // of a brick claim (ING05 2.4), whose trailer is the trio plus the brick words. A brick
        // row of the slice-1 kind (no `kind`) prints the kind `block`, so the trailer is never
        // half there.
        let tail = if let Some(tag) = &self.brick {
            let trailer = tag.trailer()?;
            let (kind, cites) = match self.kind {
                Some(k) => (
                    k.as_str(),
                    if self.cites.is_empty() {
                        "-".to_string()
                    } else {
                        self.cites.join(",")
                    },
                ),
                None => {
                    if self.bounded.is_some() || !self.cites.is_empty() {
                        return Err(Failure::finding(
                            Code::Hw10,
                            "a block row of a brick has no bound and no cites",
                        ));
                    }
                    ("block", "-".to_string())
                }
            };
            format!(
                " kind {kind} bounded {} cites {cites} {trailer}",
                dash(&self.bounded)
            )
        } else if self.kind.is_some() {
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
        // The values in the order of [`ROW_FIELDS`]: the one table the writer and the brick
        // reader (`brick::parse_row_line`) both go by, so they cannot drift apart.
        let values: [String; 25] = [
            self.netlist.clone(),
            self.module.clone(),
            self.module_sha.clone(),
            self.method.as_str().to_string(),
            dash(&self.k),
            self.domain.clone(),
            dash(&self.cases),
            dash(&self.ands),
            dash(&self.vars),
            dash(&self.clauses),
            dash(&self.cnf),
            self.spec.clone(),
            dash(&self.abs),
            dash(&self.iface),
            dash(&self.inv),
            dash(&self.reset),
            dash(&self.env),
            verdict.to_string(),
            collapsed.to_string(),
            control.to_string(),
            dash(&self.control_index),
            conj,
            if self.witness { "witnessed" } else { "none" }.to_string(),
            self.diff_start.unwrap_or("-").to_string(),
            label_token(&self.label),
        ];
        let mut line = format!("claim {}", self.id);
        for (name, value) in ROW_FIELDS.iter().zip(&values) {
            line.push(' ');
            line.push_str(name);
            line.push(' ');
            line.push_str(value);
        }
        line.push_str(&tail);
        Ok(line)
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
    crate::prove::check_assumptions(c)?;
    let (inv, reset) =
        match (&c.inv_id, &c.reset) {
            (None, None) => return Ok(None),
            (Some(i), Some(r)) => (i, r),
            _ => return Err(hw10(
                "a claim that cites an invariant must also cite its reset claim, and the reverse",
            )),
        };
    if !matches!(c.kind, Kind::Step | Kind::Refine) {
        return Err(hw10(
            "only a step-equiv or refine claim is stated under an invariant (a comb-equiv claim has no state)",
        ));
    }
    if c.kind == Kind::Step && c.rst.is_none() {
        return Err(hw10(
            "a claim stated under an invariant must state its Rst predicate (with_rst) so that the citation can be checked structurally against the cited rows",
        ));
    }
    let a = target(jobs, inv, Kind::Invariant, "invariant")?;
    let want = if c.kind == Kind::Refine {
        Kind::ResetSecondForm
    } else {
        Kind::Reset
    };
    let b = target(
        jobs,
        reset,
        want,
        if c.kind == Kind::Refine {
            "second-form reset"
        } else {
            "reset"
        },
    )?;
    Ok(Some((a, b)))
}

/// The structural citation check of VER18 8.8, on the rows the jobs produced: every cited row
/// is about the same module, and the cited `iface` parts (`inv`, `rst`, and `env`: both absent
/// or equal) equal the citing row's. Returns the sorted ids of the rows cited.
fn structural(
    citing: &[Row],
    inv_rows: &[&Row],
    reset_rows: &[&Row],
) -> Result<Vec<String>, Failure> {
    if inv_rows.is_empty() || reset_rows.is_empty() {
        return Err(hw10("a cited claim has no rows"));
    }
    for r in citing {
        let r_iface = r.iface.as_deref().unwrap_or("");
        // A second-form reset row is about the whole refinement interface (VER18 8.8), not
        // only the reset predicate: every part it shares with the refine row must be equal.
        let second_form = reset_rows
            .iter()
            .all(|c| c.kind == Some(RowKind::ResetSecondForm));
        let reset_parts: &[&str] = if second_form {
            &[
                "boundary", "bonly", "inv", "abs", "rst", "env", "init", "mach",
            ]
        } else {
            &["rst", "env"]
        };
        for (cited, parts) in [
            (inv_rows, &["inv", "rst", "env"][..]),
            (reset_rows, reset_parts),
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

/// Every row id the claim may emit, known **before anything is proved** (it depends on the
/// claim's shape only):
///
/// ```text
///   comb-equiv, step-equiv   <id>/miter, <id>/exhaustive   (the second only when enumerable)
///   reset, bmc               <id>
///   invariant                <id>[/<conjunct>]/base, <id>[/<conjunct>]/step   per conjunct
/// ```
///
/// It is a superset of what a run emits (a block too big to enumerate has no `/exhaustive`
/// row), on purpose: whether two claims collide must not depend on `enum_bits` or on which
/// of them passes.
pub(crate) fn planned_row_ids(claim: &Claim<'_>) -> Vec<String> {
    match claim.kind {
        Kind::Comb | Kind::Step => vec![
            format!("{}/miter", claim.id),
            format!("{}/exhaustive", claim.id),
        ],
        Kind::Reset | Kind::ResetSecondForm | Kind::Bmc | Kind::Refine => vec![claim.id.clone()],
        Kind::Invariant => (0..claim.conj_names.len())
            .flat_map(|j| crate::induct::invariant_row_ids(claim, j))
            .collect(),
    }
}

/// **The shape of the job list**, checked before any job runs (VER18 8.8). An error here is an
/// error of the whole list: nothing is proved, nothing is emitted, and [`closure`] returns
/// `Err` rather than a refusal for one of the jobs.
///
/// Why duplicates are a list error and not a refusal of the later job: "which of two claims
/// keeps the id" would depend on the job order, and a claim that cites the one that lost
/// would be resolved against a job whose rows are not in the receipt. With unique claim ids
/// and disjoint row ids, a job and its rows name each other without ambiguity.
fn check_job_list(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<(), Failure> {
    check_chip(chip)?;
    if jobs.is_empty() {
        return Err(hw10(
            "a receipt needs at least one claim: an empty job list would print a receipt that says nothing, and an empty list is how a dropped claim looks",
        ));
    }
    limits.validate()?;
    let prefix = format!("gate/{chip}/");
    // Claim ids and planned row ids, each mapped to the job that owns it. A `BTreeMap`: the
    // order of iteration never reaches the output, and no hash is involved (3.7).
    let mut claims: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    let mut rows: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    // The chip token `brick` is the brick id family (ING05 2.2, ING00 6.1): every claim of such
    // a job list carries a brick tag whose prefix its id extends, and no other chip's claim
    // carries one. So a chip row can never be mistaken for a brick row, nor the reverse.
    let brick_chip = chip == crate::brick::BRICK_CHIP;
    for (k, job) in jobs.iter().enumerate() {
        match (&job.claim.brick, brick_chip) {
            (Some(tag), true) => {
                let p = tag.claim_prefix()?;
                let id = job.claim.id.as_str();
                crate::brick::brick_id_grammar(id)?;
                if id != p && !(id.starts_with(&p) && id[p.len()..].starts_with('/')) {
                    return Err(hw10(format!(
                        "claim id {:?} must be {p} or start with {p}/ (the id family of its brick tag)",
                        echo(id)
                    )));
                }
            }
            (None, true) => {
                return Err(hw10(
                    "a claim of the chip token `brick` needs a brick tag (Claim::with_brick)",
                ))
            }
            (Some(_), false) => {
                return Err(hw10(
                    "a brick tag belongs to a receipt of the chip token `brick`",
                ))
            }
            (None, false) => {}
        }
        if !job.claim.id.starts_with(&prefix) || job.claim.id.len() == prefix.len() {
            return Err(hw10(format!(
                "claim id {:?} must start with {prefix} and name a claim",
                echo(&job.claim.id)
            )));
        }
        // A citation is resolved by claim id, so ids are unique.
        if claims.insert(&job.claim.id, k).is_some() {
            return Err(hw10(format!("duplicate claim id {}", echo(&job.claim.id))));
        }
        // Bound the work of this check itself before it allocates: `planned_row_ids` builds
        // two strings per conjunct, so an over-long conjunct list is refused here, with the
        // same limit (and the same code, HW01) that `check_claim` applies when the claim runs.
        let n = job.claim.invs.len().max(job.claim.conj_names.len());
        if n > limits.max_conjuncts {
            return Err(Failure::finding(
                Code::Hw01,
                format!(
                    "claim {}: {n} conjuncts, over the limit {}",
                    echo(&job.claim.id),
                    limits.max_conjuncts
                ),
            ));
        }
        for id in planned_row_ids(&job.claim) {
            // Two conjuncts of ONE claim with the same name are that claim's own fault and
            // are refused when it is proved; only a collision between two jobs is a list error.
            if rows.get(&id).is_some_and(|&other| other != k) {
                return Err(hw10(format!(
                    "duplicate row id {}: two claims of the job list would emit it (a claim named like a row of another claim?)",
                    echo(&id)
                )));
            }
            rows.insert(id, k);
        }
    }
    Ok(())
}

/// The validated, ordered run of every job. `strict` stops at the first job that fails.
///
/// The result always has **one entry per job**. In a strict run the jobs after the first
/// failure are not proved; each carries a refusal that says so, and [`gen`] reports the
/// failure that stopped the run, never one of these.
fn run_jobs(
    chip: &str,
    limits: &Limits,
    jobs: &[Job<'_>],
    strict: bool,
) -> Result<Vec<Result<Report, Failure>>, Failure> {
    check_job_list(chip, limits, jobs)?;
    let mut results: Vec<Result<Report, Failure>> = Vec::with_capacity(jobs.len());
    let mut stopped = false;
    for k in 0..jobs.len() {
        if stopped {
            results.push(Err(hw10(
                "the claim was not run: an earlier claim of the job list failed",
            )));
            continue;
        }
        let r = match pre_check(jobs, k) {
            Err(e) => Err(e),
            Ok(_) => prove(&jobs[k].claim, jobs[k].net, limits).map(|mut report| {
                // The brick tag belongs to the claim, not to any one obligation: every row the
                // claim emits carries it (ING05 2.4).
                for row in &mut report.rows {
                    row.brick = jobs[k].claim.brick.clone();
                }
                report
            }),
        };
        stopped = strict && r.is_err();
        results.push(r);
    }
    Ok(results)
}

// ------------------------------------------------- the citation closure (8.8) --
//
// One function, [`resolve`], decides which jobs emit rows. `gen`, `check` and `closure` all
// go through it (by way of [`resolve_jobs`]), so they cannot disagree about the closure.
//
// ```text
//   the contract (VER18 8.8):   a job emits rows  <=>  it passed its own gates
//                                                  AND every job it cites EMITTED its rows
//                                                  AND the cited rows are structurally equal
//
//   the computation: a LEAST fixed point over the job list
//
//       emitted := {}
//       repeat
//           for each undecided job k:
//               own failure                        -> refused(k)
//               cites a refused job                -> refused(k)      (transitive)
//               every cited job is in `emitted`    -> emitted += k    (after the structural check)
//               otherwise                          -> still undecided
//       until nothing changes
//       every job still undecided                  -> refused         (a citation cycle)
// ```
//
// Two things make the contract hold **by construction** rather than by a list of cases:
//
// * The question asked about a cited job is "is it in the emitted set?", and the emitted
//   set is the only thing rows are ever taken from. A new way for a job to be refused (now:
//   its own failure, a citation that does not hold, a row that cannot be rendered, a row id
//   it did not plan; later: anything) removes it from that set, and every job that rests on
//   it follows without a line of code naming the reason.
// * The fixed point is the *least* one: a job enters only after the jobs it cites. A cycle
//   of citations has no first member, so none of its jobs ever enters. (A greatest fixed
//   point, "start with everything and strike what fails", would keep a cycle in which every
//   job vouches for the next.)
//
// Jobs are identified by their **position** in the job list, never by an id string: a row id
// that happens to equal another job's cannot stand in for it.

/// One job as the resolver sees it.
struct Entry<'r> {
    /// The claim id, for messages.
    id: &'r str,
    /// Every row id the job may emit ([`planned_row_ids`]).
    planned: Vec<String>,
    /// What the job's own gates said: its rows, or its failure.
    own: Result<&'r [Row], Failure>,
    /// The positions of the cited `invariant` and `reset` jobs, for a job that cites.
    cites: Option<(usize, usize)>,
}

/// The rows a job emits: `cites` filled, every row rendered.
#[derive(Clone, Debug)]
struct Emitted {
    rows: Vec<Row>,
    /// `rows[k].render()`, so nothing is emitted that cannot be printed.
    lines: Vec<String>,
}

/// The last step before a job enters the emitted set: fill `cites`, and check that every row
/// is one the job planned, is not repeated, and renders. A row that fails any of these was
/// built by a bug or by hand; the job is refused, and so is everything that cites it.
fn finish(e: &Entry<'_>, rows: &[Row], cites: &[String]) -> Result<Emitted, Failure> {
    let mut out = Emitted {
        rows: Vec::with_capacity(rows.len()),
        lines: Vec::with_capacity(rows.len()),
    };
    for r in rows {
        let repeated = out.rows.iter().any(|x| x.id == r.id);
        if repeated || !e.planned.contains(&r.id) {
            return Err(Failure::Internal(format!(
                "the claim {} produced a row id it did not plan, or the same row id twice",
                echo(e.id)
            )));
        }
        if let Some(tag) = &r.brick {
            // A brick row lives in `gate/brick/<name>/<slug>/...`, strictly inside its claim.
            let prefix = format!("{}/", tag.claim_prefix()?);
            crate::brick::brick_id_grammar(&r.id)?;
            if !r.id.starts_with(&prefix) || r.id.len() == prefix.len() {
                return Err(hw10(format!(
                    "the row {} is outside the id family of its brick claim (gate/brick/<name>/<slug>/<obligation>)",
                    echo(&r.id)
                )));
            }
        }
        let mut row = r.clone();
        row.cites = cites.to_vec();
        out.lines.push(row.render()?);
        out.rows.push(row);
    }
    Ok(out)
}

/// Why job `k` is refused when the job `j` it cites is not emitted.
fn cited_refusal(entries: &[Entry<'_>], j: usize, why: &Failure) -> Failure {
    let code = why.code().map_or("internal error", Code::as_str);
    let id = entries.get(j).map_or("", |e| e.id);
    // The cited job's own gates failed, or it passed them and was refused by the closure.
    if entries.get(j).is_some_and(|e| e.own.is_err()) {
        hw10(format!(
            "the cited claim {} did not pass ({code}), so nothing that rests on it is emitted",
            echo(id)
        ))
    } else {
        hw10(format!(
            "the cited claim {} was not emitted in this run ({code}), so nothing that rests on it is emitted",
            echo(id)
        ))
    }
}

/// **The citation closure**: which jobs emit rows (see the comment above). Index `k` of the
/// result is job `k`'s rows, or why it emits none. `Err` is an internal error: the emitted
/// set failed its own audit.
fn resolve(entries: &[Entry<'_>]) -> Result<Vec<Result<Emitted, Failure>>, Failure> {
    let n = entries.len();
    let mut state: Vec<Option<Result<Emitted, Failure>>> = vec![None; n];
    // At most one round per job decides nothing new, so the loop ends within `n + 1` rounds.
    loop {
        let mut changed = false;
        for k in 0..n {
            if state[k].is_some() {
                continue;
            }
            let e = &entries[k];
            let decided: Option<Result<Emitted, Failure>> = match (&e.own, e.cites) {
                (Err(f), _) => Some(Err(f.clone())),
                (Ok(rows), None) => Some(finish(e, rows, &[])),
                (Ok(rows), Some((a, b))) => {
                    // A position outside the list names no job: it is never emitted.
                    let look = |j: usize| state.get(j).and_then(|s| s.as_ref());
                    match (look(a), look(b)) {
                        (Some(Err(f)), _) => Some(Err(cited_refusal(entries, a, f))),
                        (_, Some(Err(f))) => Some(Err(cited_refusal(entries, b, f))),
                        (Some(Ok(inv)), Some(Ok(reset))) => Some(
                            structural(
                                rows,
                                &inv.rows.iter().collect::<Vec<_>>(),
                                &reset.rows.iter().collect::<Vec<_>>(),
                            )
                            .and_then(|ids| finish(e, rows, &ids)),
                        ),
                        // A cited job is not decided yet (or does not exist): wait.
                        _ => None,
                    }
                }
            };
            if decided.is_some() {
                state[k] = decided;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let resolved: Vec<Result<Emitted, Failure>> = state
        .into_iter()
        .map(|s| {
            s.unwrap_or_else(|| {
                Err(hw10(
                    "the claim's citations never resolve: it cites itself, a claim that is not in the job list, or a cycle of claims that each rest on the next; nothing in such a chain is established, so none of it is emitted",
                ))
            })
        })
        .collect();
    let emitted: Vec<&Row> = resolved
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .flat_map(|e| e.rows.iter())
        .collect();
    audit(&emitted)?;
    Ok(resolved)
}

/// Where each row id is, and whether it is the id of exactly one row.
struct Index<'a> {
    /// `Some(k)`: row `k` alone has the id. `None`: two or more rows have it.
    at: std::collections::HashMap<&'a str, Option<usize>>,
}

impl<'a> Index<'a> {
    fn of(rows: &[&'a Row]) -> Index<'a> {
        let mut at = std::collections::HashMap::with_capacity(rows.len());
        for (k, row) in rows.iter().enumerate() {
            at.entry(row.id.as_str())
                .and_modify(|e| *e = None)
                .or_insert(Some(k));
        }
        Index { at }
    }

    /// The one row with this id, if there is exactly one.
    fn unique(&self, id: &str) -> Option<usize> {
        self.at.get(id).copied().flatten()
    }
}

/// The conjunct a cited invariant row is about, and whether it is the base row: the id is
/// `<inv>/base`, `<inv>/step`, `<inv>/<name>/base` or `<inv>/<name>/step`.
fn conjunct_of<'r>(inv: &str, id: &'r str) -> Option<(&'r str, bool)> {
    let rest = id.strip_prefix(inv)?;
    let (name, base) = match rest.strip_suffix("/base") {
        Some(n) => (n, true),
        None => (rest.strip_suffix("/step")?, false),
    };
    // `name` is empty (one unnamed predicate) or `/<name>`.
    (name.is_empty() || name.starts_with('/')).then_some((name, base))
}

/// **The invariant of one row among a set of rows**, read from the rows alone (it knows
/// nothing of jobs or claims). `gen` runs it on every row it is about to emit ([`audit`]);
/// [`rungs`] runs it on whatever rows it is handed.
///
/// ```text
///   1. the row's id is the id of no other row;
///   2. the row's own fields agree with each other (`Row::consistent`): among them, it
///      states an `inv` and a `reset` exactly when it cites rows, and its `iface` carries
///      an `inv=` digest exactly when it is an invariant or bmc row or it cites;
///   and, for a row that cites:
///   3. at most `MAX_CITES` ids, strictly ascending (sorted, none twice);
///   4. every cited id is the id of exactly one other row of the set, of kind `reset` or
///      `invariant`, which cites nothing itself;
///   5. exactly ONE reset row is cited, and its id is the row's `reset` field;
///   6. every cited invariant row is a row of the claim the `inv` field names, and each
///      conjunct cited comes with its base row AND its step row (at least one conjunct);
///   7. the cited rows are about the same module (name, netlist and digest) and carry the
///      same `inv`, `rst` and `env` interface parts ([`structural`]).
/// ```
fn audit_row(rows: &[&Row], index: &Index<'_>, k: usize) -> Result<(), &'static str> {
    let row = rows[k];
    if index.unique(&row.id) != Some(k) {
        return Err("a row id is emitted twice");
    }
    let citing = row.inv.is_some() || row.reset.is_some();
    // The refine row of a system with no reset pin cites its init row without stating an
    // inv or a reset (VER04y 7.1): `consistent` checks that the cite is the sibling's id.
    let system_cite = row.is_system_refine() && !row.cites.is_empty();
    if !system_cite && citing != !row.cites.is_empty() {
        return Err("a row cites rows without stating an inv and a reset, or the reverse");
    }
    if row.consistent().is_err() {
        return Err("a row's fields do not agree with each other");
    }
    if system_cite {
        // The cited rows, in the order `consistent` fixed: the init row, then the inv rows.
        // Each is a row of the same system, of the right kind, and cites nothing itself.
        let kinds = [
            RowKind::Init,
            RowKind::InvariantBase,
            RowKind::InvariantStep,
        ];
        for (c, kind) in row.cites.iter().zip(kinds) {
            let cited = match index.unique(c) {
                Some(j) if j != k => rows[j],
                _ => return Err("a cited row is not in the emitted set"),
            };
            if cited.kind != Some(kind)
                || (kind != RowKind::Init && !cited.is_system_invariant())
                || !cited.cites.is_empty()
                || cited.module != row.module
                || cited.netlist != row.netlist
                || cited.module_sha != row.module_sha
            {
                return Err("a row a refine row cites is not a row of the same system, of the kind its id says");
            }
            // The rows are about the same claim: the same abstraction map and the same
            // boundary, abstraction, A.init, A.inv, machine and layout parts.
            fn of<'r>(r: &'r Row, name: &str) -> Option<&'r str> {
                r.iface.as_deref().and_then(|i| iface_part(i, name))
            }
            let same_iface = |name: &str| of(cited, name) == of(row, name);
            if cited.abs != row.abs
                || ![
                    "boundary", "bonly", "inv", "abs", "init", "mach", "ainv", "impl", "spec",
                    "layout", "shared",
                ]
                .into_iter()
                .all(same_iface)
            {
                return Err("a row a refine row cites is about another claim (abs, boundary, init, machine, layout or invariant differ)");
            }
        }
        return Ok(());
    }
    let (Some(inv), Some(reset)) = (&row.inv, &row.reset) else {
        // Not citing (a half-stated citation is not consistent).
        return Ok(());
    };
    if row.cites.len() > MAX_CITES || !row.cites.windows(2).all(|w| w[0] < w[1]) {
        return Err("a cites list is too long, out of order, or names a row twice");
    }
    let (mut inv_rows, mut reset_rows): (Vec<&Row>, Vec<&Row>) = (Vec::new(), Vec::new());
    // Per conjunct: (base row cited, step row cited).
    let mut conjuncts: std::collections::BTreeMap<&str, (bool, bool)> =
        std::collections::BTreeMap::new();
    for c in &row.cites {
        let cited = match index.unique(c) {
            Some(j) if j != k => rows[j],
            _ => return Err("a cited row is not in the emitted set"),
        };
        if !cited.cites.is_empty() || cited.inv.is_some() || cited.reset.is_some() {
            return Err("a cited row cites rows itself");
        }
        if cited.module != row.module || cited.netlist != row.netlist {
            return Err(
                "a citing row and the rows it cites do not agree on module, inv, rst or env",
            );
        }
        match cited.kind {
            Some(RowKind::InvariantBase | RowKind::InvariantStep) => {
                let is_base = cited.kind == Some(RowKind::InvariantBase);
                match conjunct_of(inv, &cited.id) {
                    Some((name, base)) if base == is_base => {
                        let e = conjuncts.entry(name).or_insert((false, false));
                        if base {
                            e.0 = true;
                        } else {
                            e.1 = true;
                        }
                    }
                    _ => return Err("a cited invariant row is not a row of the cited inv"),
                }
                inv_rows.push(cited);
            }
            Some(kind @ (RowKind::Reset | RowKind::ResetSecondForm)) => {
                if cited.id != *reset {
                    return Err("a cited reset row is not the row the reset field names");
                }
                // A refine row rests on the second form, a step row on the first.
                let want = if row.kind == Some(RowKind::Refine) {
                    RowKind::ResetSecondForm
                } else {
                    RowKind::Reset
                };
                if kind != want {
                    return Err("a cited reset row is not of the form the citing row needs");
                }
                reset_rows.push(cited);
            }
            _ => return Err("a cited row is not a reset or an invariant row"),
        }
    }
    if reset_rows.len() != 1
        || conjuncts.is_empty()
        || conjuncts.values().any(|&e| e != (true, true))
    {
        return Err("a citing row must cite one reset row, and a base and a step row per conjunct");
    }
    match structural(std::slice::from_ref(row), &inv_rows, &reset_rows) {
        Ok(ids) if ids == row.cites => Ok(()),
        _ => Err("a citing row and the rows it cites do not agree on module, inv, rst or env"),
    }
}

/// **The invariant of the emitted set**, checked on the rows themselves after the closure has
/// been computed (a second, independent reading: it knows nothing of jobs): [`audit_row`]
/// holds for every row.
///
/// The resolver guarantees it, so a violation is an internal error, never a refusal: the
/// whole run fails rather than print a receipt whose citations do not close.
fn audit(emitted: &[&Row]) -> Result<(), Failure> {
    let index = Index::of(emitted);
    for k in 0..emitted.len() {
        audit_row(emitted, &index, k)
            .map_err(|m| Failure::Internal(format!("citation closure audit: {m}")))?;
    }
    Ok(())
}

/// [`resolve`] over a job list and the results of [`run_jobs`]: the one path from "what each
/// job's gates said" to "what is emitted", shared by [`gen`], [`check`] and [`closure`].
fn resolve_jobs(
    jobs: &[Job<'_>],
    results: &[Result<Report, Failure>],
) -> Result<Vec<Result<Emitted, Failure>>, Failure> {
    let entries: Vec<Entry<'_>> = jobs
        .iter()
        .zip(results)
        .enumerate()
        .map(|(k, (job, result))| {
            // A job with a static citation error never ran (`run_jobs` recorded the error as
            // its result). The citation is read again here, from the claim, so that a result
            // can never be resolved against a citation that was not checked.
            let (own, cites) = match result {
                Err(e) => (Err(e.clone()), None),
                Ok(rep) => match pre_check(jobs, k) {
                    Ok(c) => (Ok(&rep.rows[..]), c),
                    Err(e) => (Err(e), None),
                },
            };
            Entry {
                id: &job.claim.id,
                planned: planned_row_ids(&job.claim),
                own,
                cites,
            }
        })
        .collect();
    resolve(&entries)
}

/// Run every job and resolve the citations (VER18 8.8). **A job emits rows only if it passed
/// every gate and every claim it cites was itself emitted in this run** with the same module
/// and the same `inv`, `rst` and `env` digests; otherwise it emits none and its [`Refusal`]
/// says why. A refusal is transitive: whatever the reason a cited claim emitted nothing, no
/// claim that rests on it is emitted (see `resolve`). Unlike [`gen`], a failing job does not
/// stop the run: the manifest emitter needs to know which claims are absent.
///
/// Errors in the **job list itself** are `Err` and nothing is run: an empty list, a bad chip
/// name, a claim id outside `gate/<chip>/`, a duplicate claim id, two claims that could emit
/// the same row id, a limit above its ceiling.
pub fn closure(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<Closure, Failure> {
    let results = run_jobs(chip, limits, jobs, false)?;
    let resolved = resolve_jobs(jobs, &results)?;
    let mut emitted: Vec<Row> = Vec::new();
    let mut refused = Vec::new();
    for (job, r) in jobs.iter().zip(resolved) {
        match r {
            Ok(e) => emitted.extend(e.rows),
            Err(failure) => refused.push(Refusal {
                claim: job.claim.id.clone(),
                failure,
            }),
        }
    }
    Ok(Closure {
        emitted,
        refused,
        reports: results.into_iter().map(Result::ok).collect(),
    })
}

/// Run every job and render the receipt. Fails on the first job that does not pass every gate
/// (or whose citation cannot be established): there is no partial receipt. For a run that
/// reports which jobs were refused, see [`closure`]; both decide what is emitted with the same
/// function (`resolve`).
pub fn gen(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<Generated, Failure> {
    let results = run_jobs(chip, limits, jobs, true)?;
    // A job's own failure takes precedence over every citation question. A strict run stops
    // at the first one, so it is the only real failure in `results`.
    if let Some(Err(e)) = results.iter().find(|r| r.is_err()) {
        return Err(e.clone());
    }
    let resolved = resolve_jobs(jobs, &results)?;
    let mut text = header(chip, limits);
    let mut reports: Vec<Report> = Vec::with_capacity(jobs.len());
    let mut all_rows: Vec<Row> = Vec::new();
    // Every result is `Ok` here, so flattening keeps one report per job, in job order.
    for (mut report, r) in results.into_iter().flatten().zip(resolved) {
        let e = r?;
        for line in &e.lines {
            text.push_str(line);
            text.push('\n');
        }
        report.rows = e.rows.clone();
        reports.push(report);
        all_rows.extend(e.rows);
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

/// Compare a committed receipt with one already regenerated, byte for byte: `Ok` when they
/// are equal, `HW09` naming the first differing line otherwise. The message echoes each side
/// through `echo` (printable, clipped, forbidden words withheld), so a hostile committed file
/// cannot shape it.
///
/// This is the comparison half of [`check`], public so a client can compare many candidate
/// texts against **one** generation (a tamper test, for instance) without re-solving every
/// obligation per candidate, and without keeping a second copy of the comparison.
pub fn compare(committed: &str, regenerated: &str) -> Result<(), Failure> {
    match first_difference(committed, regenerated) {
        None => Ok(()),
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

/// Regenerate everything in memory and compare with `committed` byte for byte (`HW09` on a
/// difference, [`compare`]). Any other failure of regeneration is returned as it is: a receipt
/// cannot be "current" for a design that no longer passes its gates.
pub fn check(
    chip: &str,
    limits: &Limits,
    jobs: &[Job<'_>],
    committed: &str,
) -> Result<Generated, Failure> {
    let generated = gen(chip, limits, jobs)?;
    compare(committed, &generated.text)?;
    Ok(generated)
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
        c.0.inv_id = Some("a/b/x".into());
        let jobs = [Job {
            claim: c.into(),
            net: &n,
        }];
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
        c.0.reset = Some("a/b/y".into());
        let jobs = [Job {
            claim: c.into(),
            net: &n,
        }];
        assert!(pre_check(&jobs, 0).is_err());
    }

    #[test]
    fn a_citation_that_names_no_rows_is_refused() {
        let e = structural(&[], &[], &[]).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        let r = row(Some("K=1,inv=a,rst=b"));
        let e = structural(std::slice::from_ref(&r), &[&r], &[]).unwrap_err();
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
            brick: None,
        }
    }

    #[test]
    fn a_cited_row_must_carry_every_required_interface_part() {
        // Both rows lack the invariant digest: absent on both sides is not agreement, except
        // for the optional environment.
        let r = row(Some("K=1,rst=b"));
        let e = structural(std::slice::from_ref(&r), &[&r], &[&r]).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        assert!(e.to_string().contains("inv digest"), "{e}");
        // With every required part present on both sides and no env at all, it holds.
        let r = row(Some("K=1,inv=a,rst=b"));
        assert!(structural(std::slice::from_ref(&r), &[&r], &[&r]).is_ok());
    }

    #[test]
    fn the_iface_grammar_rejects_malformed_depths() {
        for bad in ["K=", "K=0", "K=0001", "K=x", "J=1", "K=1234", ""] {
            assert!(iface_grammar(bad).is_err(), "{bad:?} must not be an iface");
        }
    }

    // ------------------------------------------------ the closure, by construction --
    //
    // The resolver is tested on hand-built entries: the public constructors cannot make a
    // claim that cites a claim that cites (the cited kinds cite nothing in this slice), and
    // the contract has to hold for the shapes a later slice will be able to make.

    const HEX_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HEX_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const HEX_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    /// A row of `kind` that renders: the fields `prove` would give it.
    fn good(id: &str, kind: RowKind) -> Row {
        let induction = matches!(kind, RowKind::InvariantBase | RowKind::InvariantStep);
        let citing = kind == RowKind::StepEquiv;
        let iface = match kind {
            RowKind::Reset => format!("K=1,rst={HEX_B}"),
            _ => format!("K=1,inv={HEX_A},rst={HEX_B}"),
        };
        Row {
            id: id.into(),
            netlist: format!("hnlf-sha256:{HEX_C}"),
            module: "m".into(),
            module_sha: format!("hnlf-sha256:{HEX_C}"),
            method: if induction {
                Method::Induction
            } else {
                Method::SatDrat
            },
            k: match kind {
                RowKind::Bmc => Some(2),
                _ => induction.then_some(1),
            },
            bounded: (kind == RowKind::Bmc).then_some(2),
            spec: HEX_C.into(),
            iface: Some(iface),
            inv: citing.then(|| "gate/c/inv".to_string()),
            reset: citing.then(|| "gate/c/reset".to_string()),
            label: if induction {
                crate::labels::LABEL_INDUCTION.to_string()
            } else {
                crate::labels::LABEL_SAT_DRAT.to_string()
            },
            kind: Some(kind),
            ..row(None)
        }
    }

    fn entry<'r>(id: &'r str, own: &'r [Row], cites: Option<(usize, usize)>) -> Entry<'r> {
        Entry {
            id,
            planned: own.iter().map(|r| r.id.clone()).collect(),
            own: Ok(own),
            cites,
        }
    }

    fn failed(id: &str, code: Code) -> Entry<'_> {
        Entry {
            id,
            planned: vec![],
            own: Err(Failure::finding(code, "the claim's own gates failed")),
            cites: None,
        }
    }

    /// The emitted rows of a resolution, flattened.
    fn emitted_ids(r: &[Result<Emitted, Failure>]) -> Vec<String> {
        r.iter()
            .filter_map(|x| x.as_ref().ok())
            .flat_map(|e| e.rows.iter().map(|r| r.id.clone()))
            .collect()
    }

    fn why(r: &[Result<Emitted, Failure>], k: usize) -> String {
        r[k].as_ref().unwrap_err().to_string()
    }

    #[test]
    fn a_closed_citation_is_emitted_with_its_cites_whatever_the_order() {
        let inv = [
            good("gate/c/inv/base", RowKind::InvariantBase),
            good("gate/c/inv/step", RowKind::InvariantStep),
        ];
        let reset = [good("gate/c/reset", RowKind::Reset)];
        let step = [good("gate/c/s/miter", RowKind::StepEquiv)];
        // The citing job first: it is decided in the second round, after the jobs it cites.
        let r = resolve(&[
            entry("gate/c/s", &step, Some((1, 2))),
            entry("gate/c/inv", &inv, None),
            entry("gate/c/reset", &reset, None),
        ])
        .unwrap();
        let s = r[0].as_ref().unwrap();
        assert_eq!(
            s.rows[0].cites,
            ["gate/c/inv/base", "gate/c/inv/step", "gate/c/reset"]
        );
        assert_eq!(s.lines.len(), 1);
        assert!(s.lines[0].ends_with("cites gate/c/inv/base,gate/c/inv/step,gate/c/reset"));
        assert_eq!(emitted_ids(&r).len(), 4);
    }

    #[test]
    fn a_refusal_propagates_to_every_claim_that_rests_on_it_transitively() {
        // c cites b, b cites a, a failed its own gates. Listed so that each round of the fixed
        // point decides exactly one more job: [c, b, a, reset].
        let b_rows = [good("gate/c/b/base", RowKind::InvariantBase)];
        let c_rows = [good("gate/c/c/miter", RowKind::StepEquiv)];
        let reset = [good("gate/c/reset", RowKind::Reset)];
        let r = resolve(&[
            entry("gate/c/c", &c_rows, Some((1, 3))),
            entry("gate/c/b", &b_rows, Some((2, 3))),
            failed("gate/c/a", Code::Hw03),
            entry("gate/c/reset", &reset, None),
        ])
        .unwrap();
        assert_eq!(emitted_ids(&r), ["gate/c/reset"]);
        assert_eq!(r[2].as_ref().unwrap_err().code(), Some(Code::Hw03));
        // b: its cited claim failed. c: its cited claim passed its own gates and was not
        // emitted. Neither message is about c's or b's own rows.
        assert!(
            why(&r, 1).contains("gate/c/a did not pass (HW03)"),
            "{}",
            why(&r, 1)
        );
        assert!(
            why(&r, 0).contains("gate/c/b was not emitted in this run (HW10)"),
            "{}",
            why(&r, 0)
        );
        // The same through the reset side of the citation.
        let r = resolve(&[
            entry("gate/c/c", &c_rows, Some((1, 2))),
            entry("gate/c/inv", &b_rows, None),
            failed("gate/c/reset", Code::Hw05),
        ])
        .unwrap();
        assert_eq!(emitted_ids(&r), ["gate/c/b/base"]);
        assert!(why(&r, 0).contains("gate/c/reset did not pass (HW05)"));
    }

    #[test]
    fn a_cited_claim_refused_for_any_reason_takes_its_citers_with_it() {
        let reset = [good("gate/c/reset", RowKind::Reset)];
        let step = [good("gate/c/s/miter", RowKind::StepEquiv)];
        let inv = [good("gate/c/inv/base", RowKind::InvariantBase)];
        // Each way a job that PASSED ITS OWN GATES can still fail to be emitted.
        let unplanned = Entry {
            planned: vec!["gate/c/inv/other".into()],
            ..entry("gate/c/inv", &inv, None)
        };
        let twice = [inv[0].clone(), inv[0].clone()];
        let mut unprintable = inv.clone();
        unprintable[0].label = "not a label".into();
        for (bad, what) in [
            (unplanned, "an unplanned row id"),
            (entry("gate/c/inv", &twice, None), "a row id twice"),
            (
                entry("gate/c/inv", &unprintable, None),
                "a row that does not render",
            ),
        ] {
            let r = resolve(&[
                bad,
                entry("gate/c/reset", &reset, None),
                entry("gate/c/s", &step, Some((0, 1))),
            ])
            .unwrap();
            assert_eq!(emitted_ids(&r), ["gate/c/reset"], "{what}");
            assert!(r[0].is_err(), "{what}");
            assert!(
                why(&r, 2).contains("gate/c/inv was not emitted in this run"),
                "{what}: {}",
                why(&r, 2)
            );
        }
    }

    #[test]
    fn a_citation_cycle_a_self_citation_and_a_missing_position_emit_nothing() {
        let a = [good("gate/c/a/miter", RowKind::StepEquiv)];
        let b = [good("gate/c/b/miter", RowKind::StepEquiv)];
        let reset = [good("gate/c/reset", RowKind::Reset)];
        // a rests on b, b rests on a: neither has a first member to stand on.
        let r = resolve(&[
            entry("gate/c/a", &a, Some((1, 2))),
            entry("gate/c/b", &b, Some((0, 2))),
            entry("gate/c/reset", &reset, None),
        ])
        .unwrap();
        assert_eq!(emitted_ids(&r), ["gate/c/reset"]);
        for k in [0, 1] {
            assert_eq!(r[k].as_ref().unwrap_err().code(), Some(Code::Hw10));
            assert!(why(&r, k).contains("never resolve"), "{}", why(&r, k));
        }
        // A claim that cites itself, and one that cites a position past the list.
        let r = resolve(&[
            entry("gate/c/a", &a, Some((0, 2))),
            entry("gate/c/b", &b, Some((2, 9))),
            entry("gate/c/reset", &reset, None),
        ])
        .unwrap();
        assert_eq!(emitted_ids(&r), ["gate/c/reset"]);
        assert!(why(&r, 0).contains("never resolve"));
        assert!(why(&r, 1).contains("never resolve"));
    }

    #[test]
    fn a_structural_mismatch_refuses_the_citing_job_only() {
        let inv = [good("gate/c/inv/base", RowKind::InvariantBase)];
        let reset = [good("gate/c/reset", RowKind::Reset)];
        let mut step = [good("gate/c/s/miter", RowKind::StepEquiv)];
        step[0].iface = Some(format!("K=1,inv={HEX_C},rst={HEX_B}"));
        let r = resolve(&[
            entry("gate/c/inv", &inv, None),
            entry("gate/c/reset", &reset, None),
            entry("gate/c/s", &step, Some((0, 1))),
        ])
        .unwrap();
        assert_eq!(emitted_ids(&r), ["gate/c/inv/base", "gate/c/reset"]);
        assert!(why(&r, 2).contains("inv digest"), "{}", why(&r, 2));
    }

    #[test]
    fn two_jobs_that_emit_one_row_id_fail_the_whole_run() {
        // The job-list check makes this unreachable through `gen` and `closure`; the audit
        // stands behind it.
        let a = [good("gate/c/x", RowKind::Reset)];
        let e = resolve(&[entry("gate/c/a", &a, None), entry("gate/c/b", &a, None)]).unwrap_err();
        assert!(matches!(e, Failure::Internal(_)), "{e}");
        assert!(e.to_string().contains("emitted twice"), "{e}");
    }

    #[test]
    fn the_audit_refuses_every_emitted_set_whose_citations_do_not_close() {
        let base = good("gate/c/inv/base", RowKind::InvariantBase);
        let stp = good("gate/c/inv/step", RowKind::InvariantStep);
        let reset = good("gate/c/reset", RowKind::Reset);
        let mut step = good("gate/c/s/miter", RowKind::StepEquiv);
        step.cites = vec![base.id.clone(), stp.id.clone(), reset.id.clone()];
        assert!(audit(&[&base, &stp, &reset, &step]).is_ok());
        let refused = |rows: &[&Row], what: &str| {
            let e = audit(rows).unwrap_err();
            assert!(matches!(e, Failure::Internal(_)), "{what}: {e}");
            assert!(e.to_string().contains(what), "{what}: {e}");
        };
        // The cited invariant row is not in the emitted set (the finding this guards).
        refused(&[&stp, &reset, &step], "not in the emitted set");
        // A citing row with no cites, and a row with cites that states no inv.
        let mut bare = step.clone();
        bare.cites.clear();
        refused(&[&base, &stp, &reset, &bare], "without stating");
        let mut loose = reset.clone();
        loose.cites = vec![base.id.clone()];
        refused(&[&base, &loose], "without stating");
        // A row that cites itself.
        let mut selfish = step.clone();
        selfish.cites = vec![step.id.clone()];
        refused(&[&base, &stp, &reset, &selfish], "not in the emitted set");
        // A cited row of the wrong kind: a bmc row, and a slice-1 row with no kind.
        let bmc = good("gate/c/bmc", RowKind::Bmc);
        let mut on_bmc = step.clone();
        on_bmc.cites = vec![bmc.id.clone(), reset.id.clone()];
        refused(&[&bmc, &reset, &on_bmc], "not a reset or an invariant row");
        let mut plain = good("gate/c/bmc", RowKind::Reset);
        plain.kind = None;
        refused(
            &[&plain, &reset, &on_bmc],
            "not a reset or an invariant row",
        );
        // Only the reset cited; only the invariant; a base with no step, a step with no base.
        for (cites, what) in [
            (vec![&reset], "one reset row, and a base and a step"),
            (vec![&base, &stp], "one reset row, and a base and a step"),
            (vec![&base, &reset], "one reset row, and a base and a step"),
            (vec![&stp, &reset], "one reset row, and a base and a step"),
        ] {
            let mut half = step.clone();
            half.cites = cites.iter().map(|r| r.id.clone()).collect();
            refused(&[&base, &stp, &reset, &half], what);
        }
        // Two conjuncts, one of them without its step row.
        let a_base = good("gate/c/inv/a/base", RowKind::InvariantBase);
        let a_step = good("gate/c/inv/a/step", RowKind::InvariantStep);
        let b_base = good("gate/c/inv/b/base", RowKind::InvariantBase);
        let b_step = good("gate/c/inv/b/step", RowKind::InvariantStep);
        let mut two = step.clone();
        two.cites = vec![
            a_base.id.clone(),
            a_step.id.clone(),
            b_base.id.clone(),
            b_step.id.clone(),
            reset.id.clone(),
        ];
        assert!(audit(&[&a_base, &a_step, &b_base, &b_step, &reset, &two]).is_ok());
        two.cites.remove(3);
        refused(
            &[&a_base, &a_step, &b_base, &b_step, &reset, &two],
            "one reset row, and a base and a step",
        );
        // An invariant row of some other claim, a base row under a step id, and a row whose
        // id only starts like the cited inv.
        for (id, kind) in [
            ("gate/c/other/base", RowKind::InvariantBase),
            ("gate/c/inv/step", RowKind::InvariantBase),
            ("gate/c/invx/base", RowKind::InvariantBase),
            ("gate/c/inv/q", RowKind::InvariantStep),
        ] {
            let alien = good(id, kind);
            let mut on_alien = step.clone();
            on_alien.cites = vec![alien.id.clone(), reset.id.clone()];
            on_alien.cites.sort();
            refused(&[&alien, &reset, &on_alien], "not a row of the cited inv");
        }
        // A second reset row, and a reset row that is not the one the `reset` field names.
        let reset2 = good("gate/c/reset2", RowKind::Reset);
        let mut two_resets = step.clone();
        two_resets.cites.push(reset2.id.clone());
        refused(
            &[&base, &stp, &reset, &reset2, &two_resets],
            "not the row the reset field names",
        );
        // A cited row that cites.
        let mut citing_base = base.clone();
        citing_base.cites = vec![reset.id.clone()];
        refused(&[&citing_base, &stp, &reset, &step], "without stating");
        let mut deep = good("gate/c/inv/base", RowKind::InvariantBase);
        deep.inv = Some("gate/c/x".into());
        deep.reset = Some("gate/c/y".into());
        deep.cites = vec![reset.id.clone()];
        let e = audit_row(
            &[&deep, &stp, &reset, &step],
            &Index::of(&[&deep, &stp, &reset, &step]),
            3,
        )
        .unwrap_err();
        assert!(e.contains("cites rows itself"), "{e}");
        // Cited rows about another module name or netlist.
        for field in 0..2 {
            let mut far = base.clone();
            if field == 0 {
                far.module = "other".into();
            } else {
                far.netlist = format!("hnlf-sha256:{HEX_A}");
            }
            refused(&[&far, &stp, &reset, &step], "do not agree");
        }
        // Cited rows that carry another predicate, and a cites list out of order or with a
        // row twice, or too long.
        let mut other = base.clone();
        other.iface = Some(format!("K=1,inv={HEX_C},rst={HEX_B}"));
        refused(&[&other, &stp, &reset, &step], "do not agree");
        let mut unsorted = step.clone();
        unsorted.cites.reverse();
        refused(&[&base, &stp, &reset, &unsorted], "out of order");
        let mut twice = step.clone();
        twice.cites.insert(0, base.id.clone());
        refused(&[&base, &stp, &reset, &twice], "names a row twice");
        let mut long = step.clone();
        long.cites = (0..=MAX_CITES).map(|n| format!("gate/c/r{n:04}")).collect();
        refused(&[&base, &stp, &reset, &long], "too long");
        // A row whose own fields disagree: an inv digest on a row that neither cites nor is
        // about a predicate set (the finding this guards), and the reverse.
        let mut silent = good("gate/c/s/miter", RowKind::StepEquiv);
        silent.kind = None;
        silent.inv = None;
        silent.reset = None;
        refused(&[&silent], "do not agree with each other");
        let mut blind = step.clone();
        blind.iface = Some(format!("K=1,rst={HEX_B}"));
        refused(
            &[&base, &stp, &reset, &blind],
            "do not agree with each other",
        );
        // The same row id twice.
        refused(&[&base, &base], "emitted twice");
    }

    /// `Row::consistent`, kind by kind: a row of each slice-2 kind with a citation it may
    /// not have, with the wrong method or depth, and the kinds that need a citation without
    /// one. Each is a row whose fields tell two stories.
    #[test]
    fn a_row_of_each_kind_is_refused_when_its_fields_disagree() {
        let cite = |r: &mut Row| {
            r.inv = Some("gate/c/inv".into());
            r.reset = Some("gate/c/reset".into());
            r.cites = vec!["gate/c/inv/base".into()];
            if r.kind == Some(RowKind::Reset) {
                // So that the inv-digest rule is not what refuses it.
                r.iface = Some(format!("K=1,inv={HEX_A},rst={HEX_B}"));
            }
        };
        for kind in [RowKind::Reset, RowKind::InvariantBase, RowKind::Bmc] {
            let ok = good("gate/c/x", kind);
            assert!(ok.consistent().is_ok(), "{kind:?}");
            let mut r = ok.clone();
            cite(&mut r);
            let e = r.consistent().unwrap_err();
            assert!(e.to_string().contains("no citation"), "{kind:?}: {e}");
            let mut r = ok.clone();
            r.method = Method::Enumerated;
            assert!(r.consistent().is_err(), "{kind:?}: method");
        }
        // A bmc row with no depth at all, and one whose depth is not its bound.
        let mut r = good("gate/c/bmc", RowKind::Bmc);
        (r.k, r.bounded) = (None, None);
        assert!(r.consistent().unwrap_err().to_string().contains("bmc row"));
        let mut r = good("gate/c/bmc", RowKind::Bmc);
        r.k = Some(3);
        assert!(r.consistent().is_err());
        // A step-equiv kind on a row that cites nothing (its inv digest removed, so that
        // the kind is what refuses it), with a depth, or by induction.
        let mut citing = good("gate/c/s/miter", RowKind::StepEquiv);
        citing.cites = vec!["gate/c/inv/base".into()];
        assert!(citing.consistent().is_ok());
        let mut r = good("gate/c/s/miter", RowKind::StepEquiv);
        (r.inv, r.reset) = (None, None);
        r.iface = Some(format!("K=1,rst={HEX_B}"));
        let e = r.consistent().unwrap_err();
        assert!(e.to_string().contains("step-equiv kind"), "{e}");
        let mut r = citing.clone();
        r.k = Some(1);
        assert!(r.consistent().is_err());
        let mut r = citing.clone();
        r.method = Method::Induction;
        assert!(r.consistent().is_err());
        // No kind: an induction row, and a row that cites.
        let mut r = good("gate/c/x", RowKind::InvariantBase);
        r.kind = None;
        r.iface = Some(format!("K=1,rst={HEX_B}"));
        r.label = crate::labels::LABEL_SAT_DRAT.to_string();
        let e = r.consistent().unwrap_err();
        assert!(e.to_string().contains("needs its kind"), "{e}");
        let mut r = citing.clone();
        r.kind = None;
        assert!(r
            .consistent()
            .unwrap_err()
            .to_string()
            .contains("needs its kind"));
    }

    /// The audit's "a cited row cites nothing" clause, field by field: the `cites` list, the
    /// `inv` field and the `reset` field of the cited row are each enough.
    #[test]
    fn a_cited_row_that_states_any_part_of_a_citation_is_refused() {
        let base = good("gate/c/inv/base", RowKind::InvariantBase);
        let stp = good("gate/c/inv/step", RowKind::InvariantStep);
        let reset = good("gate/c/reset", RowKind::Reset);
        let mut step = good("gate/c/s/miter", RowKind::StepEquiv);
        step.cites = vec![base.id.clone(), stp.id.clone(), reset.id.clone()];
        for field in 0..3 {
            let mut bad = base.clone();
            match field {
                0 => bad.cites = vec![reset.id.clone()],
                1 => bad.inv = Some("gate/c/x".into()),
                _ => bad.reset = Some("gate/c/y".into()),
            }
            let rows = [&bad, &stp, &reset, &step];
            let e = audit_row(&rows, &Index::of(&rows), 3).unwrap_err();
            assert!(e.contains("cites rows itself"), "{field}: {e}");
            // And `rungs` ranks the citing row tested for it.
            let owned: Vec<Row> = rows.iter().map(|r| (*r).clone()).collect();
            assert_eq!(rungs(&owned)[3], Rung::Tested, "{field}");
        }
        let owned = [base, stp, reset, step];
        assert_eq!(rungs(&owned)[3], Rung::Checked);
    }

    #[test]
    fn a_domain_names_what_restricted_it() {
        for ok in ["-", "full", "restricted:gate/c/env", "restricted:a+b"] {
            assert!(domain_grammar(ok).is_ok(), "{ok}");
        }
        for bad in [
            "restricted:",
            "restricted:a+",
            "restricted:+a",
            "restricted:a++b",
            "restricted:-",
            "restricted",
            "fuller",
            "",
            "a b",
        ] {
            let e = domain_grammar(bad).unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw10), "{bad:?}");
        }
        // The list is the row's own env and inv ids, in that order.
        let mut r = good("gate/c/x/exhaustive", RowKind::Reset);
        r.kind = None;
        r.iface = Some(format!("K=1,env={HEX_A}"));
        r.method = Method::Enumerated;
        r.env = Some("gate/c/env".into());
        r.domain = "restricted:gate/c/env".into();
        assert!(r.consistent().is_ok(), "{:?}", r.consistent());
        r.domain = "restricted:gate/c/other".into();
        assert!(r.consistent().is_err());
        r.env = None;
        r.domain = "restricted:".into();
        assert!(r.consistent().is_err());
    }

    /// `q <- q`, reset to 0 by input 1: ids 0 and 1 are the constants, 2 is `clk`, 3 is `rst`,
    /// 4 is `q`, 5 an inverter on `q` (so the catalogue has a cell to mutate).
    fn holder() -> FlatNetlist {
        use hnl_flat::{Cell, CellKind, Flop, FlopKind, InputPort, OutputPort};
        FlatNetlist {
            top: "hold".into(),
            inputs: vec![
                InputPort {
                    name: "clk".into(),
                    width: 1,
                },
                InputPort {
                    name: "rst".into(),
                    width: 1,
                },
            ],
            outputs: vec![OutputPort {
                name: "q".into(),
                bits: vec![4],
            }],
            flops: vec![Flop {
                kind: FlopKind::DffR,
                d: 4,
                clk: 2,
                r: Some(3),
                s: None,
            }],
            cells: vec![Cell {
                kind: CellKind::Not,
                ins: vec![4],
            }],
            symbols: vec![],
        }
    }

    struct Rst;
    impl Pred for Rst {
        fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
            io.inputs[1].clone()
        }
    }

    struct Low;
    impl Pred for Low {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            let q = d.bit(&io.state, 0);
            d.not(&q)
        }
    }

    /// "The next state is 0", on `holder`: false (from `q = 1` without reset the next state
    /// is 1), and true on the states `Low` allows.
    struct ZeroNext;
    impl crate::Spec for ZeroNext {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> crate::SpecOut<D::V> {
            crate::SpecOut {
                outputs: vec![io.state.clone()],
                next: Some(d.constant(1, 0)),
            }
        }
    }

    /// The finding: a step claim that assumes a state predicate and cites nothing. The miter
    /// would assume it, the claim would pass, and its row would say `inv -  reset -` with no
    /// kind and no cites: a narrower claim printed as an unconditional one.
    ///
    /// No public builder makes this claim any more (`with_predicate` and `with_conjunct`
    /// exist on `PredicateClaim` only), so it is forged here through the crate-private
    /// fields, and refused wherever a claim enters the engine.
    #[test]
    fn a_block_claim_that_assumes_a_predicate_without_citing_it_is_refused_everywhere() {
        let n = holder();
        let lim = Limits::default();
        // The honest claim is false: the counterexample is the state the predicate excludes.
        let honest = Claim::step("gate/h/hold", "s", &ZeroNext);
        let e = crate::prove(&honest, &n, &lim).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw03), "{e}");
        let forged = |named: bool| -> Claim<'_> {
            let c = crate::PredicateClaim(Claim::step("gate/h/hold", "s", &ZeroNext));
            if named {
                c.with_conjunct("x", &Low).0
            } else {
                c.with_predicate(&Low).0
            }
        };
        for named in [false, true] {
            // The assumption is really there, and would really make the claim hold.
            let cut = hnl_aig::import(&n).unwrap();
            let miter = crate::miter::Miter::build(&forged(named), &cut, None, &lim).unwrap();
            assert!(miter.has_constraints());
            let e = crate::prove(&forged(named), &n, &lim).unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw10), "{e}");
            assert!(e.to_string().contains("without citing"), "{e}");
            let e = crate::obligation_cnf(&forged(named), &n, &lim).unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw10), "{e}");
            let jobs = [Job {
                claim: forged(named),
                net: &n,
            }];
            let e = pre_check(&jobs, 0).unwrap_err();
            assert!(e.to_string().contains("without citing"), "{e}");
            let e = gen("h", &lim, &jobs).unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw10), "{e}");
            let c = closure("h", &lim, &jobs).unwrap();
            assert!(c.emitted.is_empty(), "{:?}", c.emitted);
            assert_eq!(c.refused.len(), 1);
            assert!(check("h", &lim, &jobs, "hw-proof 1\n").is_err());
        }
        // The same predicate WITH its citation is the ordinary citing claim: it passes its
        // own gates (and is emitted only with the cited rows).
        let cited = Claim::step("gate/h/hold", "s", &ZeroNext)
            .with_inv("gate/h/inv", "gate/h/reset", &Low)
            .with_rst(&Rst);
        crate::prove(&cited, &n, &lim).unwrap();
        // A reset or comb claim forged the same way is refused too.
        let c = crate::PredicateClaim(Claim::comb("gate/h/c", "s", &ZeroNext))
            .with_predicate(&Low)
            .0;
        assert_eq!(
            crate::prove(&c, &n, &lim).unwrap_err().code(),
            Some(Code::Hw10)
        );
    }

    #[test]
    fn the_planned_row_ids_are_the_ids_prove_gives_its_rows() {
        let n = holder();
        let lim = Limits::default();
        let claims = [
            Claim::reset("gate/h/reset", "s", &Rst, &[false]),
            Claim::invariant("gate/h/inv", "s", &Rst)
                .with_predicate(&Low)
                .into(),
            Claim::invariant("gate/h/named", "s", &Rst)
                .with_conjunct("low", &Low)
                .into(),
            Claim::bmc("gate/h/bmc", "s", &Rst, 2)
                .with_predicate(&Low)
                .into(),
        ];
        for c in &claims {
            let rows = prove(c, &n, &lim).unwrap().rows;
            let ids: Vec<String> = rows.into_iter().map(|r| r.id).collect();
            assert_eq!(ids, planned_row_ids(c), "{}", c.id);
        }
        assert_eq!(
            planned_row_ids(&claims[2]),
            ["gate/h/named/low/base", "gate/h/named/low/step"]
        );
        // A block claim plans both of its rows, whether or not it will enumerate; the form
        // that is never proved still owns its id.
        assert_eq!(
            planned_row_ids(&Claim::step("gate/h/s", "s", &AnySpec)),
            ["gate/h/s/miter", "gate/h/s/exhaustive"]
        );
        assert_eq!(
            planned_row_ids(&Claim::reset_second_form("gate/h/r2", "s")),
            ["gate/h/r2"]
        );
    }

    #[test]
    fn a_colliding_row_id_that_slips_past_the_list_check_fails_the_run() {
        // The finding this module was rewritten for: a bmc claim named like the base row of an
        // invariant claim. `check_job_list` refuses the list; here it is bypassed, and the
        // resolver must still not print a receipt.
        let n = holder();
        let lim = Limits::default();
        let jobs = [
            Job {
                claim: Claim::bmc("gate/h/inv/base", "s", &Rst, 2)
                    .with_predicate(&Low)
                    .into(),
                net: &n,
            },
            Job {
                claim: Claim::invariant("gate/h/inv", "s", &Rst)
                    .with_predicate(&Low)
                    .into(),
                net: &n,
            },
        ];
        let e = check_job_list("h", &lim, &jobs).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        assert!(e.to_string().contains("duplicate row id"), "{e}");
        let results: Vec<Result<Report, Failure>> =
            jobs.iter().map(|j| prove(&j.claim, j.net, &lim)).collect();
        assert!(results.iter().all(Result::is_ok));
        let e = resolve_jobs(&jobs, &results).unwrap_err();
        assert!(matches!(e, Failure::Internal(_)), "{e}");
    }

    #[test]
    fn a_result_is_never_resolved_against_a_citation_that_was_not_checked() {
        // A report handed in for a job whose citation is malformed (it names no reset claim):
        // `run_jobs` would never have proved it, and `resolve_jobs` does not take its word.
        let n = holder();
        let lim = Limits::default();
        let good_report =
            prove(&Claim::reset("gate/h/reset", "s", &Rst, &[false]), &n, &lim).unwrap();
        let mut claim = Claim::reset("gate/h/reset", "s", &Rst, &[false]);
        claim.inv_id = Some("gate/h/inv".into());
        let jobs = [Job { claim, net: &n }];
        let r = resolve_jobs(&jobs, &[Ok(good_report)]).unwrap();
        assert_eq!(r[0].as_ref().unwrap_err().code(), Some(Code::Hw10));
    }

    #[test]
    fn a_strict_run_has_one_result_per_job() {
        let n = holder();
        let lim = Limits::default();
        let jobs = [
            Job {
                claim: Claim::reset("gate/h/wrong", "s", &Rst, &[true]),
                net: &n,
            },
            Job {
                claim: Claim::reset("gate/h/reset", "s", &Rst, &[false]),
                net: &n,
            },
        ];
        let strict = run_jobs("h", &lim, &jobs, true).unwrap();
        assert_eq!(strict.len(), 2);
        assert_eq!(strict[0].as_ref().unwrap_err().code(), Some(Code::Hw03));
        let skipped = strict[1].as_ref().unwrap_err();
        assert!(skipped.to_string().contains("was not run"), "{skipped}");
        // A run that is not strict proves the second job.
        let all = run_jobs("h", &lim, &jobs, false).unwrap();
        assert!(all[1].is_ok());
    }
}
