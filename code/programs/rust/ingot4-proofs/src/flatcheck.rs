//! # `check-flatten`: every flat netlist the proofs cite is the flattening of its source
//!
//! The receipts say which netlist each claim ran on, by identity (`netlist hnlf-sha256:<hex>`,
//! `module-sha hnlf-sha256:<hex>`), and the mutation audit's receipts say which netlist each
//! `mutation` line mutated (`netlist hnlf-sha256:<hex>`).  Those flat netlists are built in memory, from the
//! hierarchical HNL of `ingot4-netlist`, by `hnl_flat::from_netlist`: there is no committed
//! `.hnlf` file.  VER18 section 3.2 puts that converter in the trusted base
//! (`tcb.hnl.from-netlist-correct`).  This module takes the trust back, for these netlists:
//!
//! ```text
//!   ingot4-netlist (hierarchical HNL) --from_netlist--> FlatNetlist --write--> identity
//!                    |                                      |                     |
//!                    |        hnl_flat_check::check  <------+                     |
//!                    +------> (own elaboration, own numbering)                    |
//!                                                                                  v
//!   receipts/*.txt ([`RECEIPTS`]):          netlist hnlf-sha256:<hex>  <-- must be one of these
//! ```
//!
//! Two things are established, and the second is what makes the first about *the proofs*:
//!
//! 1. each of the thirteen netlists (eleven blocks, two CPU tops) passes
//!    [`hnl_flat_check::check`] against its hierarchical source;
//! 2. every `netlist` and `module-sha` identity in the committed receipts is the identity of one
//!    of those checked netlists, so no claim runs on a flat netlist this check did not see.
//!
//! The one exception is declared, not hidden: the two `*_dbg_cut` netlists of the `dbg` claims
//! are not a flattening of anything.  `cpu_dbg::dbg_cut` derives them from the flat CPU top by
//! cutting its state out.  They are accepted as `derived` only as exactly two `(identity, module)`
//! pairs, each **recomputed here** as `dbg_cut` of the flat top that was just checked; a receipt
//! that cites any other identity under a `*_dbg_cut` name is refused.  `dbg_cut` itself is
//! covered by its own tests, not by this check.
//!
//! **How much hierarchy this exercises.**  Eleven of the thirteen netlists have no hierarchy
//! (every primitive sits in the top module, so the flattener has nothing to rename or bind); only
//! the two CPU tops nest, one level deep.  The report prints the number of nested primitives of
//! each netlist so that this stays visible.  The randomized differential test of `hnl-flat-check`
//! (`tests/random.rs`) is what exercises deeper hierarchies, against the flattener itself.
//!
//! What this is: a differential check against a second reading of the specification, rung
//! `tested`.  It does not discharge `tcb.hnl.from-netlist-correct`.

use std::collections::BTreeMap;

use gate_netlist_format::Netlist;
use hnl_flat::{identity, write, FlatNetlist};
use hnl_flat_check::{check, Checked};

use crate::blocks::{self, Blocks};
use crate::cpu::{self, Cpus};
use crate::cpu_dbg::dbg_cut;

/// Which rules [`citations`] applies to a receipt.  The **caller** says which, from the fixed
/// [`RECEIPTS`] table; the text under check does not choose it (#22657; the same rule as for
/// every checker that re-proves nothing: it is told what it checks by its caller, not by the
/// artefact).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptKind {
    /// A proof or mutation receipt: every `claim` line names both `netlist` and `module-sha`.
    Standard,
    /// The boundary receipt (A5 #22658): its `claim` lines may omit `module-sha`.
    Boundary,
}

/// Every committed receipt that cites a flat netlist, each with its kind.  This is wider than
/// [`crate::evidence::RECEIPTS`] (the two that become claim rows): the frame claims and the two
/// mutation receipts name netlists too, and so does the boundary receipt.  `tests/flatten.rs` fails if a file in `receipts/` is
/// missing here.
pub const RECEIPTS: [(&str, ReceiptKind); 7] = [
    ("receipts/blocks.txt", ReceiptKind::Standard),
    ("receipts/cpu.txt", ReceiptKind::Standard),
    ("receipts/cpu-frame.txt", ReceiptKind::Standard),
    ("receipts/mutation.txt", ReceiptKind::Standard),
    ("receipts/mutation-sample.txt", ReceiptKind::Standard),
    ("receipts/boundary.txt", ReceiptKind::Boundary),
    ("receipts/step-mutation.txt", ReceiptKind::Standard),
];

/// The first line of the boundary receipt (`boundary.rs`).
const BOUNDARY_HEADER: &str = "hw-boundary 1";

/// The suffix of the module name of a netlist that is derived from another, not flattened.
pub const DERIVED_SUFFIX: &str = "_dbg_cut";

/// Where a cited flat netlist comes from.
#[derive(Clone, Debug)]
pub enum Origin {
    /// The flattening of this hierarchical HNL (`hnl_flat::from_netlist`): checked.
    Flattened(Netlist),
    /// `dbg_cut` of the flat netlist of the item with this label: recomputed, not flattened.
    DbgCutOf(String),
}

/// One flat netlist, where it comes from, and a label.
#[derive(Clone, Debug)]
pub struct Item {
    /// Where it comes from (`blocks/alu`, `cpu/w8`).
    pub label: String,
    /// Its origin.
    pub origin: Origin,
    /// The flat netlist the proofs use.
    pub flat: FlatNetlist,
}

/// A passed check.
#[derive(Clone, Debug)]
pub struct Row {
    /// The item's label.
    pub label: String,
    /// The design name (the receipt's `module`).
    pub module: String,
    /// `hnlf-sha256:<hex>` of the flat file, as the receipts cite it.
    pub identity: String,
    /// What was compared (`None` for a derived netlist, which is recomputed instead).
    pub matched: Option<Checked>,
    /// For a derived netlist, the label of the checked netlist it was recomputed from.
    pub derived_from: Option<String>,
}

/// The thirteen cited flat netlists with their sources, built the way the claims build them.
pub fn items() -> Result<Vec<Item>, String> {
    let blocks = Blocks::build()?;
    let mut out = Vec::new();
    for ((name, source), (flat_name, flat)) in blocks::sources()?.into_iter().zip(blocks.named()) {
        if name != flat_name {
            return Err(format!("block {name} is paired with {flat_name}"));
        }
        out.push(Item {
            label: format!("blocks/{name}"),
            origin: Origin::Flattened(source),
            flat: flat.clone(),
        });
    }
    let cpus = Cpus::build()?;
    out.push(Item {
        label: "cpu/w8".to_string(),
        origin: Origin::Flattened(cpu::top_source(8)?),
        flat: cpus.w8,
    });
    out.push(Item {
        label: "cpu/w12".to_string(),
        origin: Origin::Flattened(cpu::top_source(12)?),
        flat: cpus.w12,
    });
    // The two `dbg` netlists, as the `dbg` claims build them (`Cpus::build`).
    out.push(Item {
        label: "cpu/w8/dbg".to_string(),
        origin: Origin::DbgCutOf("cpu/w8".to_string()),
        flat: cpus.dbg8,
    });
    out.push(Item {
        label: "cpu/w12/dbg".to_string(),
        origin: Origin::DbgCutOf("cpu/w12".to_string()),
        flat: cpus.dbg12,
    });
    Ok(out)
}

/// Run [`hnl_flat_check::check`] on every flattened item, and recompute every derived one from
/// the flat netlist of the item it names; the first refusal is the error, with the label.
pub fn check_items(items: &[Item]) -> Result<Vec<Row>, String> {
    items
        .iter()
        .map(|it| {
            // The identity is taken after the comparison, so a netlist that is not even writable is
            // reported as the wrong flattening it is, not as an encoding problem.
            let ident = || {
                write(&it.flat)
                    .map(|bytes| identity(&bytes))
                    .map_err(|e| format!("{}: cannot write the netlist: {e:?}", it.label))
            };
            match &it.origin {
                Origin::Flattened(source) => {
                    let matched = check(source, &it.flat).map_err(|r| {
                        format!("{}: not the flattening of its source: {r}", it.label)
                    })?;
                    Ok(Row {
                        label: it.label.clone(),
                        module: it.flat.top.clone(),
                        identity: ident()?,
                        matched: Some(matched),
                        derived_from: None,
                    })
                }
                Origin::DbgCutOf(parent) => {
                    let p = items
                        .iter()
                        .find(|p| &p.label == parent && matches!(p.origin, Origin::Flattened(_)))
                        .ok_or_else(|| {
                            format!(
                                "{}: derived from `{parent}`, which is not a checked item",
                                it.label
                            )
                        })?;
                    let cut = dbg_cut(&p.flat)
                        .map_err(|e| format!("{}: dbg_cut of {parent}: {e}", it.label))?;
                    if cut != it.flat {
                        return Err(format!(
                            "{}: not the dbg_cut of the checked netlist {parent}",
                            it.label
                        ));
                    }
                    Ok(Row {
                        label: it.label.clone(),
                        module: it.flat.top.clone(),
                        identity: ident()?,
                        matched: None,
                        derived_from: Some(parent.clone()),
                    })
                }
            }
        })
        .collect()
}

/// How every netlist identity in a receipt starts.
const ID_PREFIX: &str = "hnlf-sha256:";

/// Every `(identity, module)` a receipt cites, in a `netlist` or `module-sha` field of a `claim`
/// line, and in the `netlist` field of a `mutation` line.
///
/// # The rule: every identity is bound or refused
///
/// [`bind`] only sees what this function returns, so an identity that is *skipped* here is never
/// held against a checked netlist, and the receipt looks checked when it is not.  So each
/// `hnlf-sha256:` in a receipt has one of two fates, returned or an error (#22657, hardening the
/// parser of A4 #22635 and A5 #22658):
///
/// | line       | keys an identity may sit under | a `module-sha` is                        |
/// |------------|--------------------------------|------------------------------------------|
/// | `claim`    | `netlist`, `module-sha`        | required (optional in a boundary receipt)|
/// | `mutation` | `netlist`                      | refused                                  |
/// | any other  | none                           | refused                                  |
///
/// Two checks enforce the table on `claim` and `mutation` lines, because each sees something the
/// other does not:
///
/// 1. **By key.**  A word holding an identity must be the value of an allowed key.  This names
///    the culprit: `module-sha: hnlf-sha256:..` (note the colon) is refused as an unknown key
///    rather than read as a line that happens to have no `module-sha`.
/// 2. **By count.**  The identities written on the line (counted in the raw text) must be as
///    many as the identities read.  A second identity glued onto an allowed value
///    (`hnlf-sha256:aahnlf-sha256:bb`) is one word under a good key, and only the count sees it.
///
/// # Who may omit `module-sha`
///
/// The boundary receipt's `claim` lines carry only `netlist`.  That relaxation needs both the
/// caller to say [`ReceiptKind::Boundary`] and the first line to be the boundary header: a
/// receipt that merely *starts with* that header does not earn it.  A `module-sha` there is read
/// and bound like any other, never skipped.
///
/// A line that cites two identities for one module is read as two citations.  An identity on any
/// other kind of line is refused, so a new row type cannot cite a netlist unnoticed.
pub fn citations(receipt: &str, kind: ReceiptKind) -> Result<Vec<(String, String)>, String> {
    let boundary = kind == ReceiptKind::Boundary && receipt.lines().next() == Some(BOUNDARY_HEADER);
    let mut out = Vec::new();
    for (n, line) in receipt.lines().enumerate() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        // What kind of line this is, the keys an identity may sit under, and the keys read.
        let (what, allowed, keys): (&str, &[&str], &[&str]) = match toks.first() {
            Some(&"claim") => (
                "claim",
                &["netlist", "module-sha"],
                if boundary && !toks.contains(&"module-sha") {
                    &["netlist"]
                } else {
                    &["netlist", "module-sha"]
                },
            ),
            Some(&"mutation") => ("mutation", &["netlist"], &["netlist"]),
            _ if line.contains(ID_PREFIX) => {
                return Err(format!(
                    "line {}: a netlist identity on a line that is neither a claim nor a mutation",
                    n + 1
                ))
            }
            _ => continue,
        };
        // Check 1: by key.  The "key" of a word that is itself the identity is the word before
        // it; a word with something in front of the identity (`netlist=hnlf-..`) is its own.
        for (i, tok) in toks.iter().enumerate() {
            let Some(at) = tok.find(ID_PREFIX) else {
                continue;
            };
            let key = match (at, i) {
                (0, 0) => "",
                (0, _) => toks[i - 1],
                _ => &tok[..at],
            };
            if at != 0 || !allowed.contains(&key) {
                // The key is receipt text: cut and escape it before it reaches a terminal.
                let key: String = key.chars().take(40).collect();
                return Err(format!(
                    "line {}: a {what} line has a netlist identity under the key `{}`; a {what} line may cite only under: {}",
                    n + 1,
                    key.escape_debug(),
                    allowed.join(", ")
                ));
            }
        }
        // A key must appear exactly once: with two `netlist` fields, which one the reader of the
        // line means would be a matter of which it looks at first.
        let after = |key: &str| -> Result<&str, String> {
            let at: Vec<usize> = (0..toks.len()).filter(|&i| toks[i] == key).collect();
            match at[..] {
                [i] => toks
                    .get(i + 1)
                    .copied()
                    .ok_or_else(|| format!("line {}: `{key}` has no value", n + 1)),
                [] => Err(format!("line {}: a citing line with no {key}", n + 1)),
                _ => Err(format!("line {}: `{key}` appears more than once", n + 1)),
            }
        };
        let module = after("module")?;
        for &key in keys {
            let id = after(key)?;
            if !id.starts_with(ID_PREFIX) {
                // Receipt text again: cut it as the key is cut above, so one long token cannot
                // flood the terminal, then escape it.
                let shown: String = id.chars().take(40).collect();
                return Err(format!(
                    "line {}: {key} {} is not an hnlf-sha256 identity",
                    n + 1,
                    shown.escape_debug()
                ));
            }
            out.push((id.to_string(), module.to_string()));
        }
        // Check 2: by count.
        let written = line.matches(ID_PREFIX).count();
        if written != keys.len() {
            return Err(format!(
                "line {}: a {what} line writes {written} netlist identities but {} were read (keys: {})",
                n + 1,
                keys.len(),
                keys.join(", ")
            ));
        }
    }
    Ok(out)
}

/// What binding the receipts to the checked netlists found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Citations whose identity is a checked flattening.
    pub bound: usize,
    /// Citations of a derived netlist (`*_dbg_cut`): recomputed from a checked one, not flattened.
    pub derived: usize,
}

/// Every cited `(identity, module)` must be one of the rows exactly: a checked flattening, or one
/// of the derived netlists that were recomputed from a checked one.  Nothing is excused by its
/// name.
pub fn bind(rows: &[Row], cited: &[(String, String)]) -> Result<Binding, String> {
    let known: BTreeMap<&str, &Row> = rows.iter().map(|r| (r.identity.as_str(), r)).collect();
    let mut b = Binding {
        bound: 0,
        derived: 0,
    };
    for (id, module) in cited {
        match known.get(id.as_str()) {
            Some(r) if &r.module == module => {
                if r.derived_from.is_some() {
                    b.derived += 1;
                } else {
                    b.bound += 1;
                }
            }
            Some(r) => {
                return Err(format!(
                    "a receipt cites {id} as module {module}, but that identity is the checked netlist of module {}",
                    r.module
                ))
            }
            None => {
                return Err(format!(
                    "a receipt cites {id} (module {module}), which is the identity of no netlist that passed the flattening check{}",
                    if module.ends_with(DERIVED_SUFFIX) {
                        " (a `*_dbg_cut` name excuses nothing: only the recomputed dbg_cut of a checked top is accepted)"
                    } else {
                        ""
                    }
                ))
            }
        }
    }
    Ok(b)
}

/// The report lines of a successful run.
pub fn report(rows: &[Row], b: &Binding) -> Vec<String> {
    let mut out: Vec<String> = rows
        .iter()
        .map(|r| match (&r.matched, &r.derived_from) {
            (Some(v), _) => format!(
                "flatten-check {:<14} {} {}: {} cells, {} flops, {} constants, {} pins bound, {} output bits, {} primitives below a module instance (depth {}): ok",
                r.label, r.module, r.identity, v.cells, v.flops, v.constants, v.pins, v.output_bits, v.nested, v.depth
            ),
            (None, Some(from)) => format!(
                "flatten-check {:<14} {} {}: derived, recomputed as dbg_cut of the checked {from} (dbg_cut itself is not covered by this check): ok",
                r.label, r.module, r.identity
            ),
            (None, None) => format!("flatten-check {:<14} {}: neither checked nor derived", r.label, r.module),
        })
        .collect();
    let checked = rows.iter().filter(|r| r.matched.is_some()).count();
    let nested = rows
        .iter()
        .filter(|r| r.matched.is_some_and(|v| v.nested > 0))
        .count();
    out.push(format!(
        "check-flatten: {checked} netlists are the flattening of their hierarchical source (tested: a second elaboration, not a proof of hnl_flat::from_netlist; only {nested} of them have any hierarchy); {} receipt citations bound to them, {} citations of the {} derived *{DERIVED_SUFFIX} netlists recomputed from checked tops",
        b.bound,
        b.derived,
        rows.len() - checked
    ));
    out
}
