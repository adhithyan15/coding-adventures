//! The Ingot-4 top level at W = 8 and W = 12 (PF46d): built by
//! `ingot4_netlist::build_top`, converted by `hnl_flat::from_netlist`, written
//! and re-read byte-identically, imported, and compared with both engines.
//!
//! The counts are asserted: W = 8 has 113 flops and 686 cells, W = 12 has
//! 129 flops and 734 cells (HNLF counts: flops and combinational cells
//! separately).

mod common;
use common::*;
use hnl_flat::{from_netlist, identity, read, write, Limits};
use ingot4_netlist::build_top;

fn top_flat(w: usize) -> (gate_netlist_format::Netlist, hnl_flat::FlatNetlist) {
    let nl = build_top(w).unwrap_or_else(|e| panic!("W={w}: {e}"));
    let flat = from_netlist(&nl).unwrap_or_else(|e| panic!("W={w}: from_netlist: {e}"));
    (nl, flat)
}

/// Converts deterministically, writes, and re-reads byte-identically.
#[test]
fn top_converts_deterministically_writes_and_rereads() {
    for (w, flops, cells) in [(8usize, 113usize, 686usize), (12, 129, 734)] {
        let (nl, flat) = top_flat(w);
        assert_eq!(flat.flops.len(), flops, "W={w} flops");
        assert_eq!(flat.cells.len(), cells, "W={w} cells");
        // Deterministic: converting again (a fresh build, a fresh value)
        // gives the same value and the same bytes.
        let again = from_netlist(&build_top(w).unwrap()).unwrap();
        assert_eq!(flat, again, "W={w}: same value");
        let again2 = from_netlist(&nl).unwrap();
        assert_eq!(flat, again2, "W={w}: same value from the same netlist");
        let bytes = write(&flat).expect("writes");
        assert_eq!(bytes, write(&again).unwrap(), "W={w}: same bytes");
        // Re-reads byte-identically: write(read(b)) == b, and read(b) == value.
        let back = read(&bytes, &Limits::default()).expect("reads back");
        assert_eq!(back, flat, "W={w}: read(write(x)) == x");
        assert_eq!(write(&back).unwrap(), bytes, "W={w}: write(read(b)) == b");
        assert_eq!(identity(&bytes), identity(&write(&again).unwrap()));
        println!("W={w}: {} bytes, {}", bytes.len(), identity(&bytes));
    }
}

#[test]
fn top_imports_the_same_from_the_value_and_from_its_bytes() {
    for w in [8usize, 12] {
        let (_, flat) = top_flat(w);
        let back = read(&write(&flat).unwrap(), &Limits::default()).unwrap();
        let (a, b) = (imp(&flat), imp(&back));
        assert_eq!(a.i_ids, b.i_ids);
        assert_eq!(a.o, b.o);
        assert_eq!(a.d, b.d);
        assert_eq!(a.aig.num_nodes(), b.aig.num_nodes());
        println!(
            "W={w}: {} inputs, {} state bits, {} outputs, {} AND nodes",
            a.i.len(),
            a.s.len(),
            a.o.len(),
            a.aig.num_ands()
        );
    }
}

#[test]
fn top_agrees_with_the_reference_machine_and_the_hnl_simulator() {
    for (w, mach_cycles, sim_cycles) in [(8usize, 150usize, 3000usize), (12, 150, 3000)] {
        let (nl, flat) = top_flat(w);
        let cut = imp(&flat);
        let probs = probs_by_name(&flat, &cut);
        let mut rng = Rng::new(0x1460_0000 + w as u64);
        diff_machine(&flat, &cut, &mut rng, mach_cycles, 64, &probs);
        diff_hnl(&nl, &flat, &cut, &mut rng, sim_cycles, &probs);
    }
    report("ingot4 top W=8,12");
}
