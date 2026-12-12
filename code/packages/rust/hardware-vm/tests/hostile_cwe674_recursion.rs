//! CWE-674 (uncontrolled recursion): nothing in the simulator may recurse in
//! proportion to input size.
//!
//! * Levelization is an explicit-worklist Kahn sort: a combinational chain a
//!   million cells deep costs heap, not stack.
//! * Evaluation is one loop over the levelized `Vec`.
//! * `settle` is a bounded loop, not recursion through R/S feedback.
//! * Hierarchy is flattened by `gate-netlist-format`, which descends with an
//!   explicit heap stack (not recursion) and stops at `MAX_HIER_DEPTH`.
//!
//! The tests run the whole pipeline on a thread with a deliberately SMALL
//! stack (256 KiB: a recursive levelizer would die within a few thousand
//! cells), so a stack overflow here means a real recursion crept in.

mod common;

use common::*;
use gate_netlist_format::{Instance, Module, NetSlice, Netlist, MAX_FLAT_CELLS, MAX_HIER_DEPTH};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64};

/// Run `f` on a thread with a 256 KiB stack and return its result; a stack
/// overflow aborts the whole test process, which fails the test run loudly.
fn small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    on_stack(256 * 1024, f)
}

fn on_stack<T: Send + 'static>(bytes: usize, f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(bytes)
        .spawn(f)
        .unwrap()
        .join()
        .expect("thread panicked")
}

#[test]
fn cwe674_longest_accepted_chain_does_not_touch_the_stack() {
    // The longest chain the format accepts: MAX_FLAT_CELLS inversions.
    const _: () = assert!(
        MAX_FLAT_CELLS.is_multiple_of(2),
        "the parity check below needs an even count"
    );
    const N: usize = MAX_FLAT_CELLS as usize;
    let nl = not_chain(N);
    let (y1, y0) = small_stack(move || {
        let mut sim = HnlSimulator::new(&nl).unwrap();
        assert_eq!(sim.cell_count(), N);
        sim.set_input("a", 1).unwrap();
        let y1 = sim.read("y").unwrap();
        sim.set_input("a", 0).unwrap();
        (y1, sim.read("y").unwrap())
    });
    // An even number of inversions: output equals input.
    assert_eq!((y1, y0), (1, 0));
}

#[test]
fn cwe674_odd_chain_and_64_lane_mode() {
    // MAX_FLAT_CELLS - 1 inversions: an odd count.
    let nl = not_chain(MAX_FLAT_CELLS as usize - 1);
    let out = small_stack(move || {
        let mut sim = HnlSimulator64::new(&nl).unwrap();
        sim.set_input_lanes("a", &[0xDEAD_BEEF_0123_4567]).unwrap();
        sim.read_lanes("y").unwrap()
    });
    assert_eq!(
        out,
        vec![!0xDEAD_BEEF_0123_4567u64],
        "odd inversions flip every lane"
    );
}

#[test]
fn cwe674_deep_chain_through_a_flop_per_stage_and_through_reset() {
    // 2,000 flops in a shift register: every Q feeds the next D.  Not
    // recursive at all (flops are sources), but the loop that visits them
    // must not be either.
    let n = 2_000usize;
    let nets: Vec<_> = (0..n - 1)
        .map(|i| gate_netlist_format::Net::new(format!("s{i}"), 1))
        .collect();
    let mut inst = Vec::new();
    for i in 0..n {
        let d = if i == 0 {
            "din".to_string()
        } else {
            format!("s{}", i - 1)
        };
        let q = if i == n - 1 {
            "dout".to_string()
        } else {
            format!("s{i}")
        };
        inst.push(g(
            &format!("f{i}"),
            "DFF",
            &[("D", &d, 0), ("CLK", "clk", 0), ("Q", &q, 0)],
        ));
    }
    let nl = netlist(module(
        "sr",
        vec![input("clk", 1), input("din", 1), output("dout", 1)],
        nets,
        inst,
    ));
    let last = small_stack(move || {
        let mut sim = HnlSimulator::new(&nl).unwrap();
        sim.set_input("din", 1).unwrap();
        for _ in 0..n {
            sim.tick("clk").unwrap();
        }
        sim.read("dout").unwrap()
    });
    assert_eq!(last, 1, "the 1 emerges after exactly n clocks");
}

/// A hierarchy `h0 -> h1 -> ... -> h{depth-1}` where the innermost module
/// holds one BUF.
fn hierarchy(depth: usize) -> Netlist {
    let mut nl = Netlist::new("h0");
    for i in 0..depth {
        let mut m = Module::new(format!("h{i}"));
        m.ports = vec![input("a", 1), output("y", 1)];
        if i + 1 == depth {
            m.instances
                .push(g("b", "BUF", &[("A", "a", 0), ("Y", "y", 0)]));
        } else {
            m.instances.push(
                Instance::new("u", format!("h{}", i + 1))
                    .connect("a", NetSlice::single("a", 0))
                    .connect("y", NetSlice::single("y", 0)),
            );
        }
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn cwe674_deep_hierarchies_are_bounded_and_fail_cleanly() {
    // Flatten is iterative now (it once overflowed a 256 KiB debug stack at
    // depth 256), so the whole pipeline at the deepest accepted hierarchy
    // runs on the small stack.
    let ok = hierarchy(MAX_HIER_DEPTH);
    let out = small_stack(move || {
        let mut sim = HnlSimulator::new(&ok).unwrap();
        sim.set_input("a", 1).unwrap();
        sim.read("y").unwrap()
    });
    assert_eq!(out, 1);
    for depth in [MAX_HIER_DEPTH + 1, MAX_HIER_DEPTH + 10, 5_000] {
        let bad = hierarchy(depth);
        let r = small_stack(move || HnlSimulator::new(&bad).map(|_| ()));
        assert!(
            matches!(r, Err(HnlError::Netlist(_))),
            "depth {depth}: {r:?}"
        );
    }
}

#[test]
fn observed_the_depth_cap_now_binds_before_the_name_cap() {
    // OBSERVED: hierarchical names are joined with `_` (`u_u_u_..._b`). When
    // MAX_HIER_DEPTH was 256, a chain of one-letter instance names hit
    // MAX_NAME_LEN (256 bytes) at depth ~128, well before the depth cap. With
    // MAX_HIER_DEPTH = 64 the longest flat name is about 130 bytes, so the
    // deepest accepted hierarchy builds, and anything deeper is refused by
    // the depth check, not the name check.
    const _: () = assert!(2 * MAX_HIER_DEPTH + 1 < gate_netlist_format::MAX_NAME_LEN);
    let r = small_stack(|| HnlSimulator::new(&hierarchy(MAX_HIER_DEPTH)).map(|_| ()));
    assert!(r.is_ok(), "{r:?}");
    let deeper = small_stack(|| HnlSimulator::new(&hierarchy(MAX_HIER_DEPTH + 1)).map(|_| ()));
    match deeper {
        Err(HnlError::Netlist(e)) => assert!(e.to_string().contains("deeper than"), "{e}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn cwe674_module_recursion_is_rejected_not_followed() {
    let mut a = Module::new("a");
    a.ports = vec![input("i", 1)];
    a.instances
        .push(Instance::new("u", "a").connect("i", NetSlice::single("i", 0)));
    let mut nl = Netlist::new("a");
    nl.modules.insert("a".into(), a);
    let r = small_stack(move || HnlSimulator::new(&nl).map(|_| ()));
    assert!(matches!(r, Err(HnlError::Netlist(_))), "{r:?}");
}

#[test]
fn cwe674_cloning_and_dropping_a_deep_simulator_is_not_recursive() {
    // Clone and Drop of the engine are flat `Vec` operations.
    let nl = not_chain(100_000);
    small_stack(move || {
        let sim = HnlSimulator::new(&nl).unwrap();
        let copy = sim.clone();
        drop(sim);
        drop(copy);
        drop(nl); // the netlist itself is flat vectors and maps too
    });
}
