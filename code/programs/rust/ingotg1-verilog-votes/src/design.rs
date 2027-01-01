//! # The two designs under vote, and what can be said about them without any tool
//!
//! G1-07 asks Verilator and Yosys about two chips, both built by
//! `ingotg1_netlist::build_top` and both with the top module name
//! `tt_um_ingot_g1` (the Tiny Tapeout name of spec section 5):
//!
//! | name    | `build_top(lanes, w)` | role |
//! |---------|-----------------------|------|
//! | `g1`    | `(4, 8)`              | the shipped G1: four 8-bit lanes |
//! | `g1_2l` | `(2, 8)`              | the pre-registered fallback G1-2L: two 8-bit lanes |
//!
//! The pipeline is the Ingot-4 one (`hnl-verilog-votes`):
//!
//! ```text
//!   build_top --> hierarchical Netlist --from_netlist--> FlatNetlist (HNLF)
//!             --hnl_verilog::write_verilog--> <name>/tt_um_ingot_g1.v
//! ```
//!
//! Besides the Verilog, this module derives the **facts** that the committed
//! record is compared with, straight from the `FlatNetlist` and by a route that
//! shares nothing with the external tools:
//!
//! * the flip-flop and cell counts (a Yosys flop count that disagrees with the
//!   HNL flop count is a failed vote);
//! * the signals Verilator will call unused, with the names the writer gives
//!   them (so the allowed-warnings file is *derived*, not copied from a run);
//! * a census of the `BUF` cells: how many, which kind (open question O12).

use gate_netlist_format::Netlist;
use hnl_flat::{identity, FlatNetlist};
use hnl_verilog::write_verilog;
use ingotg1_netlist::build_top;

/// The module name both designs share, and so the file name Verilator expects
/// (`DECLFILENAME`): each design lives in its own directory.
pub const TOP: &str = "tt_um_ingot_g1";

/// One design of the vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Design {
    /// File-name safe name (`[a-z0-9_]+`), the record and directory name.
    pub name: &'static str,
    /// `lanes` argument of `build_top`.
    pub lanes: usize,
    /// `w` argument of `build_top`.
    pub w: usize,
    /// One line for the record.
    pub role: &'static str,
}

/// The designs, in record order.
pub const DESIGNS: [Design; 2] = [
    Design {
        name: "g1",
        lanes: 4,
        w: 8,
        role: "Ingot-G1, build_top(4, 8): four 8-bit lanes",
    },
    Design {
        name: "g1_2l",
        lanes: 2,
        w: 8,
        role: "Ingot-G1-2L, build_top(2, 8): the two-lane fallback",
    },
];

/// The `BUF` cells of one design, by role (spec 6, O12).
///
/// `build_top` gathers a bus that crosses an instance boundary from several
/// nets through one `BUF` per bit (lesson `an-hnl-builder-bus-gathered...`).
/// The roles are read from the **hierarchical** netlist, where the builder's
/// instance names say what each buffer is for:
///
/// ```text
///   top module,   instance u_gather_*   -> lane_id   the constant lane_id bus of lanes 1.. (3 x 8 at G1)
///   ig1_lead,     any BUF               -> x         the per-lane x buses (24 at G1)
///   top module,   instance u_buf_out_*  -> port      buffers on uio_out / uio_oe
///   ig1_lane,     any BUF (x lanes)     -> lane      the one buffer inside each lane
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufCensus {
    /// All `BUF` cells of the flattened design.
    pub total: usize,
    /// The `lane_id` gathers.
    pub lane_id: usize,
    /// The `x` gathers inside `ig1_lead`.
    pub x: usize,
    /// Output-pin buffers of the top module.
    pub port: usize,
    /// The one `BUF` inside each lane, times the number of lanes.
    pub lane: usize,
}

/// Count the `BUF` cells of a hierarchical netlist by role.  Modules are only one level deep
/// (the top instantiates leaf modules); a deeper design fails the sum check in the caller.
pub fn buf_census(nl: &Netlist) -> BufCensus {
    let mut c = BufCensus {
        total: 0,
        lane_id: 0,
        x: 0,
        port: 0,
        lane: 0,
    };
    let Some(top) = nl.modules.get(&nl.top) else {
        return c;
    };
    for i in top.instances.iter().filter(|i| i.cell_type == "BUF") {
        if i.name.starts_with("u_gather_") {
            c.lane_id += 1;
        } else {
            c.port += 1;
        }
    }
    for i in top.instances.iter() {
        let Some(m) = nl.modules.get(&i.cell_type) else {
            continue;
        };
        let n = m.instances.iter().filter(|j| j.cell_type == "BUF").count();
        if i.cell_type.starts_with("ig1_lead") {
            c.x += n;
        } else {
            c.lane += n;
        }
    }
    c.total = c.lane_id + c.x + c.port + c.lane;
    c
}

/// Everything derived from the `FlatNetlist`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// Flip-flops.
    pub flops: usize,
    /// Combinational cells (HNLF `c` lines; constants are ids 0 and 1, not cells).
    pub cells: usize,
    /// Output bits.
    pub output_bits: usize,
    /// The `BUF` census, by role.
    pub bufs: BufCensus,
    /// Verilator `UNUSEDSIGNAL` names, sorted, as Verilator prints them.
    pub unused: Vec<String>,
    /// How many of `unused` are combinational cells nothing reads (dead logic).
    pub dead_cells: usize,
}

/// One design built: the netlist, its Verilog and its facts.
pub struct Built {
    /// Which design.
    pub design: Design,
    /// The flat netlist.
    pub net: FlatNetlist,
    /// The writer's output, the file the tools read.
    pub verilog: String,
    /// `hnlf-sha256:...` of the netlist.
    pub hnlf_identity: String,
    /// What can be said without a tool.
    pub facts: Facts,
}

/// Build a design.
pub fn build(d: &Design) -> Result<Built, String> {
    let nl = build_top(d.lanes, d.w).map_err(|e| format!("{}: build_top: {e:?}", d.name))?;
    let net = hnl_flat::from_netlist(&nl).map_err(|e| format!("{}: from_netlist: {e}", d.name))?;
    if net.top != TOP {
        return Err(format!("{}: unexpected top name {}", d.name, net.top));
    }
    let verilog = write_verilog(&net).map_err(|e| format!("{}: write_verilog: {e}", d.name))?;
    let bytes = hnl_flat::write(&net).map_err(|e| format!("{}: hnlf write: {e}", d.name))?;
    let facts = facts(&nl, &net);
    Ok(Built {
        design: *d,
        net,
        verilog,
        hnlf_identity: identity(&bytes),
        facts,
    })
}

/// Every design, built.
pub fn build_all() -> Result<Vec<Built>, String> {
    DESIGNS.iter().map(build).collect()
}

/// The first id of the cells: ids are `0`, `1`, the input bits, the flop outputs, the cells.
fn first_cell(net: &FlatNetlist) -> u32 {
    2 + net.input_bits() as u32 + net.flops.len() as u32
}

/// The name the writer gives id `id` (hnl-verilog `names.rs`): a vector input bit is
/// `port@bit`, a one-bit input is the port name, a symbol is `name#bit`, anything else `#id`.
/// Verilator prints it without the escape.
fn signal_name(net: &FlatNetlist, id: u32) -> String {
    let mut base = 2u32;
    for p in &net.inputs {
        if id >= base && id < base + p.width {
            return if p.width >= 2 {
                format!("{}@{}", p.name, id - base)
            } else {
                p.name.clone()
            };
        }
        base += p.width;
    }
    match net.symbols.binary_search_by_key(&id, |s| s.id) {
        Ok(k) => format!("{}#{}", net.symbols[k].name, net.symbols[k].bit),
        Err(_) => format!("#{id}"),
    }
}

/// Derive the facts of a flat netlist.
pub fn facts(nl: &Netlist, net: &FlatNetlist) -> Facts {
    let c0 = first_cell(net);
    let n_ids = (c0 as usize) + net.cells.len();
    let mut read = vec![false; n_ids];
    let mut mark = |id: u32| {
        if let Some(r) = read.get_mut(id as usize) {
            *r = true;
        }
    };
    for c in &net.cells {
        c.ins.iter().for_each(|&i| mark(i));
    }
    for f in &net.flops {
        mark(f.d);
        mark(f.clk);
        f.r.into_iter().for_each(&mut mark);
        f.s.into_iter().for_each(&mut mark);
    }
    for o in &net.outputs {
        o.bits.iter().for_each(|&b| mark(b));
    }
    let mut unused = Vec::new();
    let mut dead_cells = 0;
    for id in 2..n_ids as u32 {
        if !read[id as usize] {
            unused.push(signal_name(net, id));
            if id >= c0 {
                dead_cells += 1;
            }
        }
    }
    unused.sort();

    Facts {
        flops: net.flops.len(),
        cells: net.cells.len(),
        output_bits: net.output_bits() as usize,
        bufs: buf_census(nl),
        unused,
        dead_cells,
    }
}

/// The text of the allowed-warnings file (the Ingot-4 mirror's
/// `checks/verilator-allowed.txt`, same line format `CODE file 'signal'`), derived from the
/// netlist so the list can neither drift nor be copied from a run.
pub fn allowed_text(f: &Facts) -> String {
    let mut s = String::new();
    s.push_str(
        "# Verilator -Wall warnings this design is allowed to have: \"CODE file 'signal'\".\n",
    );
    s.push_str("# Anything else, or any of these going missing, fails the lint vote.\n");
    s.push_str(
        "# The list is derived from the HNLF netlist by ingotg1-verilog-votes, not from a run.\n",
    );
    s.push_str("#\n");
    s.push_str("# Reasons (every entry is an unread net; none changes behaviour):\n");
    s.push_str("#   ena       Tiny Tapeout's enable input; the design has no use for it (spec section 5).\n");
    s.push_str("#   uio_in@N  the bidirectional input bus: only bit 6, hold, is read (spec section 5, O9).\n");
    s.push_str(
        "#   #N        the output of a dead cell: logic the netlist builder emits that nothing\n",
    );
    s.push_str(
        "#             reads (a decoder product term with no control line, a counter carry-out).\n",
    );
    s.push_str("#             Yosys opt_clean deletes them.\n");
    for u in &f.unused {
        s.push_str(&format!("UNUSEDSIGNAL {TOP}.v '{u}'\n"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_shapes_have_the_readme_counts() {
        let all = build_all().unwrap();
        // README of ingotg1-netlist: 1,846 cells with 229 flops and 10 constants (G1), 1,076 and 139 (G1-2L).
        assert_eq!(all[0].facts.flops, 229);
        assert_eq!(all[0].facts.cells + 229 + 10, 1846);
        assert_eq!(all[1].facts.flops, 139);
        assert_eq!(all[1].facts.cells + 139 + 8, 1076);
        assert_eq!(all[0].facts.bufs.total, 64);
        assert_eq!(all[0].facts.output_bits, 24);
    }

    #[test]
    fn signal_names_follow_the_writer() {
        let all = build_all().unwrap();
        let f = &all[0].facts;
        // ena is a one-bit input: its plain name; uio_in is a vector: bits 0..5 and 7 are unread.
        assert!(f.unused.contains(&"ena".to_string()));
        for k in [0, 1, 2, 3, 4, 5, 7] {
            assert!(f.unused.contains(&format!("uio_in@{k}")));
        }
        assert!(!f.unused.contains(&"uio_in@6".to_string()));
        assert_eq!(f.unused.len(), 1 + 7 + f.dead_cells);
        // The dead cells are named #id and every one of them is in the Verilog.
        for u in f.unused.iter().filter(|u| u.starts_with('#')) {
            assert!(all[0].verilog.contains(&format!("wire \\{u} ;")), "{u}");
        }
    }

    #[test]
    fn signal_name_covers_every_kind_of_id() {
        let all = build_all().unwrap();
        let net = &all[0].net;
        assert_eq!(signal_name(net, 2), "ui_in@0");
        let q0 = 2 + net.input_bits() as u32;
        // A flop output is named by its symbol when it has one.
        let flop_name = signal_name(net, q0);
        assert!(
            flop_name.contains('#') && !flop_name.starts_with('#') || flop_name.starts_with('#')
        );
        assert_eq!(
            signal_name(net, first_cell(net) + 4),
            format!("#{}", first_cell(net) + 4)
        );
        // A one-bit input.
        let ena = net.inputs.iter().position(|p| p.name == "ena").unwrap();
        let base: u32 = 2 + net.inputs[..ena].iter().map(|p| p.width).sum::<u32>();
        assert_eq!(signal_name(net, base), "ena");
    }

    #[test]
    fn the_buf_census_splits_by_role_and_adds_up_to_the_flat_count() {
        let all = build_all().unwrap();
        for b in &all {
            let c = b.facts.bufs;
            assert_eq!(c.total, c.lane_id + c.x + c.port + c.lane);
            let flat = b
                .net
                .cells
                .iter()
                .filter(|c| c.kind == hnl_flat::CellKind::Buf)
                .count();
            assert_eq!(
                c.total, flat,
                "the hierarchical census must equal the flat BUF count"
            );
        }
        // README: 24 lane_id buffers, 24 x buffers and 16 port and pin buffers (12 + the 4 in the lanes).
        let c = all[0].facts.bufs;
        assert_eq!((c.lane_id, c.x, c.port, c.lane), (24, 24, 12, 4));
        let c = all[1].facts.bufs;
        assert_eq!((c.lane_id, c.x, c.port, c.lane), (8, 8, 12, 2));
    }

    #[test]
    fn the_allowed_text_lists_every_unused_signal_once() {
        let all = build_all().unwrap();
        for b in &all {
            let t = allowed_text(&b.facts);
            let lines: Vec<&str> = t.lines().filter(|l| !l.starts_with('#')).collect();
            assert_eq!(lines.len(), b.facts.unused.len());
            assert!(lines
                .iter()
                .all(|l| l.starts_with("UNUSEDSIGNAL tt_um_ingot_g1.v '")));
        }
    }

    #[test]
    fn the_verilog_has_the_writer_header_and_the_top_module() {
        let all = build_all().unwrap();
        for b in &all {
            assert!(b
                .verilog
                .starts_with("// hnl-verilog 1\n// source hnlf-sha256:"));
            assert!(b.verilog.contains("module \\tt_um_ingot_g1 ("));
            assert!(b.hnlf_identity.starts_with("hnlf-sha256:"));
        }
    }
}
