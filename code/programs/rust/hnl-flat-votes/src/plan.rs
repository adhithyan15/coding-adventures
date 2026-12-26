//! # The plan for one design: every file the tools read
//!
//! For each corpus entry [`plan`] builds, in memory and deterministically:
//!
//! * `<name>.hier.v`: the hierarchical Verilog of the source ([`crate::hier`]);
//! * `<name>.flat.v`: `hnl-verilog`'s Verilog of `from_netlist` of the source;
//! * `<name>.ys`: the Yosys script that flattens the first, renames its flip-flop registers to the
//!   names the second gives them, and asks `equiv_make` / `equiv_induct` whether the two are equivalent;
//! * for each **mutant**, `<name>.mut_<m>.v` and `<name>.mut_<m>.ys`: the flat file after one edit of
//!   the kind a faulty flattener makes (a crossed net, a swapped binding, a dropped cell, a wrong
//!   cell kind, a crossed flip-flop input, a changed flip-flop kind), and the same script pointed at
//!   it.  Yosys must reject every mutant, or the vote means nothing.
//!
//! The plan also holds the HNLF identity of the flat netlist, so the committed record is bound to
//! the netlist the proofs cite (`ingot4-proofs` receipts name the same `hnlf-sha256`).
//!
//! **Independence.**  The *vote* is independent of the checker: the hierarchical Verilog
//! ([`crate::hier`]) never sees a flat netlist and Yosys does the flattening.  The *plan* is not:
//! it takes the order and instance paths of the flip-flops (to pair registers by name) from
//! `hnl-flat-check`'s elaboration, so a slip there would make the pairing fail loudly, not pass
//! quietly, but the pairing is not an independent derivation.  The vote also does not compare
//! symbol names (the names Yosys sees are paired by that rename); only `hnl-flat-check` does.
//!
//! `plan` first runs `hnl-flat-check` on the pair.  A netlist the structural check refuses gets no
//! vote: a vote on a file that is already known to be wrong would only waste Yosys's time.

use hnl_flat::{identity, write, CellKind, FlatNetlist, FlopKind};
use hnl_flat_check::{check, elaborate, number};
use hnl_verilog::write_verilog;

use crate::corpus::Entry;
use crate::hier::write_hier;

/// One variant of the flat file and the script that compares it with the hierarchical file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    /// `equiv` for the real file, `mut_<m>` for a mutant.
    pub tag: String,
    /// The flat Verilog the script reads.
    pub flat_v: String,
    /// The Yosys script.
    pub script: String,
}

/// Everything written for one design.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The corpus name.
    pub name: String,
    /// What the design is.
    pub role: String,
    /// `hnlf-sha256:<hex>` of the flat netlist.
    pub identity: String,
    /// The hierarchical Verilog.
    pub hier_v: String,
    /// The real variant, then the mutants.
    pub variants: Vec<Variant>,
    /// Matched `$equiv` cells Yosys must report: output bits plus flip-flops.
    pub n_equiv: usize,
    /// Flip-flops of the flat netlist.
    pub n_flops: usize,
    /// What `hnl-flat-check` verified, as one line.
    pub structural: String,
}

/// The file name of the hierarchical Verilog of `name`.
pub fn hier_file(name: &str) -> String {
    format!("{name}.hier.v")
}

/// The file name of the flat Verilog of variant `tag`.
pub fn flat_file(name: &str, tag: &str) -> String {
    if tag == "equiv" {
        format!("{name}.flat.v")
    } else {
        format!("{name}.{tag}.v")
    }
}

/// The script file name of variant `tag`.
pub fn script_file(name: &str, tag: &str) -> String {
    format!("{name}.{tag}.ys")
}

/// Names that may appear in a Yosys command line without quoting.
fn script_safe(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'#' | b'$'))
}

/// The renames that give each hierarchical flip-flop register the name of the flat one.
fn renames(entry: &Entry, flat: &FlatNetlist) -> Result<Vec<(String, String)>, String> {
    let elab = elaborate(&entry.source).map_err(|e| e.to_string())?;
    let num = number(&elab).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (k, &leaf_ix) in num.flops.iter().enumerate() {
        let leaf = &elab.leaves[leaf_ix];
        let sym = flat
            .symbols
            .get(k)
            .ok_or_else(|| format!("flop {k} has no symbol"))?;
        let mut from = String::new();
        for component in &leaf.path {
            from.push_str(component);
            from.push_str("__u.");
        }
        from.push_str(&leaf.local);
        from.push_str("__q");
        let to = format!("{}#{}", sym.name, sym.bit);
        for n in [&from, &to] {
            if !script_safe(n) {
                return Err(format!(
                    "`{n}` cannot be written in a Yosys script unquoted"
                ));
            }
        }
        out.push((from, to));
    }
    Ok(out)
}

/// The Yosys script comparing `hier` with `flat`.
fn script(name: &str, top: &str, flat_file: &str, renames: &[(String, String)]) -> String {
    let mut s = format!(
        "# hnl-flat-votes 1: {name}: Yosys flattens the source, we flattened the netlist\n"
    );
    s.push_str(&format!(
        "read_verilog {}\nproc\nhierarchy -top {top}\nflatten\n",
        hier_file(name)
    ));
    if !renames.is_empty() {
        s.push_str(&format!("cd {top}\n"));
        for (from, to) in renames {
            s.push_str(&format!("rename \\{from} \\{to}\n"));
        }
        s.push_str("cd ..\n");
    }
    s.push_str("async2sync\nrename -top gold\ndesign -stash gold\ndesign -reset\n");
    s.push_str(&format!(
        "read_verilog {flat_file}\nproc\nhierarchy -top {top}\nflatten\nasync2sync\nrename -top gate\n"
    ));
    s.push_str(
        "design -copy-from gold -as gold gold\nequiv_make gold gate eq\nhierarchy -top eq\nequiv_simple -undef\nequiv_induct\nequiv_status -assert\n",
    );
    s
}

/// The indices of the cells that drive an output bit or a flip-flop input directly: the cells whose
/// change shows at a port or in the state, not behind other logic.
fn output_cells(net: &FlatNetlist) -> Vec<usize> {
    let c0 = net.first_cell_id();
    let mut v: Vec<usize> = net
        .outputs
        .iter()
        .flat_map(|p| p.bits.iter().copied())
        .chain(
            net.flops
                .iter()
                .flat_map(|f| [Some(f.d), f.r, f.s].into_iter().flatten()),
        )
        .filter_map(|id| u64::from(id).checked_sub(c0).map(|j| j as usize))
        .filter(|&j| j < net.cells.len())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// A non-clock input bit of the design, other than `not`; else a constant.
fn other_input(net: &FlatNetlist, not: u32) -> u32 {
    let clock = net.clock_id();
    (2..2 + net.input_bits() as u32)
        .find(|&id| id != not && Some(id) != clock)
        .unwrap_or(u32::from(not == 0))
}

/// The same function negated (or un-negated): a cell of this kind with the other kind reads the
/// same pins and drives the opposite value.
fn opposite(kind: CellKind) -> Option<CellKind> {
    use CellKind::*;
    Some(match kind {
        And2 => Nand2,
        Nand2 => And2,
        Or2 => Nor2,
        Nor2 => Or2,
        Xor2 => Xnor2,
        Xnor2 => Xor2,
        And3 => Nand3,
        Nand3 => And3,
        Or3 => Nor3,
        Nor3 => Or3,
        Xor3 => Xnor3,
        Xnor3 => Xor3,
        And4 => Nand4,
        Nand4 => And4,
        Or4 => Nor4,
        Nor4 => Or4,
        Not => Buf,
        Buf => Not,
        Mux2 => return None,
    })
}

/// The edits of a faulty flattener, each as `(name, edited netlist)`; one is left out when the
/// design has no cell or flip-flop it can apply to.  Each combinational edit is on a cell that
/// drives an output bit, so a behavioural change is not hidden behind dead logic.  Two edits are on
/// flip-flops (a crossed `D`, a changed kind), because a flattener that mishandled sequential
/// instances would not be seen by edits of cells alone.
pub fn mutants(net: &FlatNetlist) -> Vec<(&'static str, FlatNetlist)> {
    let mut out = Vec::new();
    let cells = output_cells(net);
    // crossed net: the first input of an output cell is read from another net (an input bit
    // that is not the clock, else a constant)
    if let Some(&j) = cells.iter().find(|&&j| !net.cells[j].ins.is_empty()) {
        let mut m = net.clone();
        m.cells[j].ins[0] = other_input(net, net.cells[j].ins[0]);
        out.push(("crossed_net", m));
    }
    // swapped binding: the A and B pins of a multiplexer exchange their nets
    if let Some(j) = (0..net.cells.len())
        .filter(|j| {
            net.cells[*j].kind == CellKind::Mux2 && net.cells[*j].ins[0] != net.cells[*j].ins[1]
        })
        .min_by_key(|j| !cells.contains(j))
    {
        let mut m = net.clone();
        m.cells[j].ins.swap(0, 1);
        out.push(("swapped_binding", m));
    }
    // dropped cell: an output cell is removed and its readers read constant 0
    if let Some(&j) = cells.first() {
        let mut m = net.clone();
        m.cells[j] = hnl_flat::Cell {
            kind: CellKind::Buf,
            ins: vec![0],
        };
        out.push(("dropped_cell", m));
    }
    // wrong kind: an output cell becomes its negation, pins unchanged
    if let Some((j, kind)) = cells
        .iter()
        .find_map(|&j| opposite(net.cells[j].kind).map(|k| (j, k)))
    {
        let mut m = net.clone();
        m.cells[j].kind = kind;
        out.push(("wrong_kind", m));
    }
    // crossed flip-flop input: the D pin of a flip-flop reads another net
    if let Some(k) = (0..net.flops.len()).next() {
        let mut m = net.clone();
        m.flops[k].d = other_input(net, net.flops[k].d);
        out.push(("crossed_flop_d", m));
    }
    // flip-flop kind: a plain flip-flop gains an asynchronous reset, or one loses it
    if let Some(k) = (0..net.flops.len()).next() {
        let mut m = net.clone();
        let f = &mut m.flops[k];
        match f.kind {
            FlopKind::Dff => {
                f.kind = FlopKind::DffR;
                f.r = Some(other_input(net, u32::MAX));
            }
            FlopKind::DffR | FlopKind::DffS => {
                f.kind = FlopKind::Dff;
                f.r = None;
                f.s = None;
            }
            FlopKind::DffRs => {
                f.kind = FlopKind::DffR;
                f.s = None;
            }
        }
        out.push(("flop_kind", m));
    }
    out
}

/// Build the plan of one design.
pub fn plan(entry: &Entry) -> Result<Plan, String> {
    let flat = hnl_flat::from_netlist(&entry.source)
        .map_err(|e| format!("{}: from_netlist: {e}", entry.name))?;
    let verified = check(&entry.source, &flat)
        .map_err(|r| format!("{}: hnl-flat-check refuses the flattening: {r}", entry.name))?;
    let hier_v = write_hier(&entry.source).map_err(|e| format!("{}: {e}", entry.name))?;
    let flat_v = write_verilog(&flat).map_err(|e| format!("{}: hnl-verilog: {e:?}", entry.name))?;
    let bytes = write(&flat).map_err(|e| format!("{}: {e:?}", entry.name))?;
    let renames = renames(entry, &flat).map_err(|e| format!("{}: {e}", entry.name))?;
    let top = &entry.source.top;
    if !script_safe(top) {
        return Err(format!(
            "{}: top `{top}` cannot be written in a Yosys script",
            entry.name
        ));
    }
    let mut variants = vec![Variant {
        tag: "equiv".to_string(),
        script: script(&entry.name, top, &flat_file(&entry.name, "equiv"), &renames),
        flat_v,
    }];
    for (m, net) in mutants(&flat) {
        let tag = format!("mut_{m}");
        let text = write_verilog(&net).map_err(|e| format!("{}: mutant {m}: {e:?}", entry.name))?;
        variants.push(Variant {
            script: script(&entry.name, top, &flat_file(&entry.name, &tag), &renames),
            flat_v: text,
            tag,
        });
    }
    let output_bits: usize = flat.outputs.iter().map(|p| p.bits.len()).sum();
    Ok(Plan {
        name: entry.name.clone(),
        role: entry.role.clone(),
        identity: identity(&bytes),
        hier_v,
        variants,
        n_equiv: output_bits + flat.flops.len(),
        n_flops: flat.flops.len(),
        structural: format!(
            "{} cells, {} flops, {} constants, {} pins bound",
            verified.cells, verified.flops, verified.constants, verified.pins
        ),
    })
}

/// The `<name>.vars` text `votes.sh` reads as data.
pub fn vars(p: &Plan) -> String {
    let mutants: Vec<&str> = p
        .variants
        .iter()
        .filter_map(|v| v.tag.strip_prefix("mut_"))
        .collect();
    format!(
        "NAME={}\nN_EQUIV={}\nN_FLOPS={}\nMUTANTS={}\n",
        p.name,
        p.n_equiv,
        p.n_flops,
        mutants.join(" ")
    )
}
