//! # `check-flatten`: every flat netlist the proofs cite is the flattening of its source
//!
//! The receipts say which netlist each claim ran on, by identity (`netlist hnlf-sha256:<hex>`,
//! `module-sha hnlf-sha256:<hex>`).  Those flat netlists are built in memory, from the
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
//!   receipts/blocks.txt, receipts/cpu.txt:  netlist hnlf-sha256:<hex>  <-- must be one of these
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
//! cutting its state out; they are covered by that transformation's own tests, not by the
//! converter assumption, and are reported here as `derived`.
//!
//! What this is: a differential check against a second reading of the specification, rung
//! `tested`.  It does not discharge `tcb.hnl.from-netlist-correct`.

use std::collections::BTreeMap;

use gate_netlist_format::Netlist;
use hnl_flat::{identity, write, FlatNetlist};
use hnl_flat_check::{check, Verified};

use crate::blocks::{self, Blocks};
use crate::cpu::{self, Cpus};

/// The suffix of the module name of a netlist that is derived from another, not flattened.
pub const DERIVED_SUFFIX: &str = "_dbg_cut";

/// One flat netlist, the hierarchical source it must be the flattening of, and a label.
#[derive(Clone, Debug)]
pub struct Item {
    /// Where it comes from (`blocks/alu`, `cpu/w8`).
    pub label: String,
    /// The hierarchical HNL.
    pub source: Netlist,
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
    /// What was compared.
    pub verified: Verified,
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
            source,
            flat: flat.clone(),
        });
    }
    let cpus = Cpus::build()?;
    out.push(Item {
        label: "cpu/w8".to_string(),
        source: cpu::top_source(8)?,
        flat: cpus.w8,
    });
    out.push(Item {
        label: "cpu/w12".to_string(),
        source: cpu::top_source(12)?,
        flat: cpus.w12,
    });
    Ok(out)
}

/// Run [`hnl_flat_check::check`] on every item; the first refusal is the error, with the label.
pub fn check_items(items: &[Item]) -> Result<Vec<Row>, String> {
    items
        .iter()
        .map(|it| {
            let verified = check(&it.source, &it.flat)
                .map_err(|r| format!("{}: not the flattening of its source: {r}", it.label))?;
            let bytes = write(&it.flat)
                .map_err(|e| format!("{}: cannot write the netlist: {e:?}", it.label))?;
            Ok(Row {
                label: it.label.clone(),
                module: it.flat.top.clone(),
                identity: identity(&bytes),
                verified,
            })
        })
        .collect()
}

/// Every `(identity, module)` a receipt cites, in a `netlist` or `module-sha` field of a `claim`
/// line.  A line that cites two identities for one module is read as two citations.
pub fn citations(receipt: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (n, line) in receipt.lines().enumerate() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.first() != Some(&"claim") {
            continue;
        }
        let after = |key: &str| {
            toks.iter()
                .position(|t| *t == key)
                .and_then(|i| toks.get(i + 1))
                .copied()
        };
        let module =
            after("module").ok_or_else(|| format!("line {}: a claim with no module", n + 1))?;
        for key in ["netlist", "module-sha"] {
            let id = after(key).ok_or_else(|| format!("line {}: a claim with no {key}", n + 1))?;
            if !id.starts_with("hnlf-sha256:") {
                return Err(format!(
                    "line {}: {key} {id} is not an hnlf-sha256 identity",
                    n + 1
                ));
            }
            out.push((id.to_string(), module.to_string()));
        }
    }
    Ok(out)
}

/// What binding the receipts to the checked netlists found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Citations whose identity is a checked flattening.
    pub bound: usize,
    /// Citations of a derived netlist (`*_dbg_cut`), not covered by this check.
    pub derived: usize,
}

/// Every cited identity must be a checked one, except the declared derived netlists.
pub fn bind(rows: &[Row], cited: &[(String, String)]) -> Result<Binding, String> {
    let known: BTreeMap<&str, &str> = rows
        .iter()
        .map(|r| (r.identity.as_str(), r.module.as_str()))
        .collect();
    let mut b = Binding {
        bound: 0,
        derived: 0,
    };
    for (id, module) in cited {
        match known.get(id.as_str()) {
            Some(m) if m == module => b.bound += 1,
            Some(m) => {
                return Err(format!(
                    "a receipt cites {id} as module {module}, but that identity is the checked netlist of module {m}"
                ))
            }
            None if module.ends_with(DERIVED_SUFFIX) => b.derived += 1,
            None => {
                return Err(format!(
                    "a receipt cites {id} (module {module}), which is the identity of no netlist that passed the flattening check"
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
        .map(|r| {
            format!(
                "flatten-check {:<14} {} {}: {} cells, {} flops, {} constants, {} pins bound, {} output bits: ok",
                r.label,
                r.module,
                r.identity,
                r.verified.cells,
                r.verified.flops,
                r.verified.constants,
                r.verified.pins,
                r.verified.output_bits
            )
        })
        .collect();
    out.push(format!(
        "check-flatten: {} netlists are the flattening of their hierarchical source (tested: an independent elaboration, not a proof of hnl_flat::from_netlist); {} receipt citations bound to them, {} citations of derived *{DERIVED_SUFFIX} netlists not covered",
        rows.len(),
        b.bound,
        b.derived
    ));
    out
}
