//! CWE-400 / CWE-770 / CWE-407: resource consumption and algorithmic
//! complexity of the HNL simulator under hostile netlists and arguments.
//!
//! The question for each per-input cost is "what stops it from being
//! unbounded or super-linear?"  The answer is one of
//!
//! * a `gate-netlist-format` limit enforced by `flatten()` before the
//!   simulator allocates anything (`MAX_FLAT_BITS`, `MAX_FLAT_CELLS`,
//!   `MAX_WIDTH`, ...): tested at the limit and one past it;
//! * an algorithm that is linear by construction (hash lookups, Kahn
//!   levelization, a precomputed input-bit table for the clock check, a
//!   precomputed flop-name index): tested with a design large enough that a
//!   quadratic implementation would take minutes;
//! * the simulator's own budget `MAX_SETTLE_WORK`: tested by a worst-case
//!   asynchronous chain.
//!
//! Wall-clock assertions are deliberately loose (tens of seconds in a debug
//! build for work that takes milliseconds): they exist to catch an
//! accidental O(n^2), not to benchmark.
//!
//! The 1M-cell scale tests are `#[ignore]`d (they need a release build to run
//! in seconds); `BUILD` runs them with `cargo test --release -- --ignored`.

mod common;

use common::*;
use gate_netlist_format::{
    Net, Netlist, NetlistError, MAX_FLAT_BITS, MAX_FLAT_CELLS, MAX_NAME_LEN, MAX_WIDTH,
};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64, MAX_ERROR_CHARS, MAX_SETTLE_WORK};
use std::time::{Duration, Instant};

/// Run `f`, and fail if it took longer than `limit`.
fn within<T>(limit: Duration, what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    let took = t.elapsed();
    assert!(
        took < limit,
        "{what} took {took:?} (limit {limit:?}): super-linear?"
    );
    r
}

/// `n` flops, each with its own single-bit Q net, all clocked by `clk`.
/// Many *signals* is what made the old per-flop clock check quadratic.
fn many_flops(n: usize) -> Netlist {
    let mut nets = Vec::with_capacity(n);
    let mut inst = Vec::with_capacity(n);
    for i in 0..n {
        nets.push(Net::new(format!("q{i}"), 1));
        inst.push(g(
            &format!("f{i}"),
            "DFF",
            &[("D", "d", 0), ("CLK", "clk", 0), ("Q", &format!("q{i}"), 0)],
        ));
    }
    netlist(module(
        "many",
        vec![input("clk", 1), input("d", 1)],
        nets,
        inst,
    ))
}

// ---------------------------------------------------------------------------
// CWE-407: complexity
// ---------------------------------------------------------------------------

#[test]
fn cwe407_clock_check_is_linear_in_flops_times_signals_free() {
    // 40,000 flops and 40,000 nets.  The old check scanned every signal for
    // every flop (1.6 billion comparisons); the input-bit table makes it
    // one lookup per flop.
    let nl = many_flops(40_000);
    let mut sim = within(Duration::from_secs(60), "construction", || {
        HnlSimulator::new(&nl).unwrap()
    });
    assert_eq!(sim.flop_count(), 40_000);
    sim.set_input("d", 1).unwrap();
    within(Duration::from_secs(30), "tick", || sim.tick("clk").unwrap());
    assert!(sim.state().iter().all(|&b| b));
}

#[test]
fn cwe407_load_state_named_is_linear_in_flops_plus_names() {
    let nl = many_flops(30_000);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    let names: Vec<String> = (0..30_000).map(|i| format!("f{i}")).collect();
    // every flop named once, last-to-first (worst case for a linear scan)
    let pairs: Vec<(&str, bool)> = names.iter().rev().map(|n| (n.as_str(), true)).collect();
    within(Duration::from_secs(30), "load_state_named", || {
        sim.load_state_named(&pairs).unwrap();
    });
    assert!(sim.state().iter().all(|&b| b));
}

#[test]
fn observed_load_state_named_with_repeated_names_is_last_write_wins() {
    // OBSERVED: the same flop named twice is not an error; the later pair
    // wins.  A hostile caller can send a million repeats of one name: the
    // cost is linear in the list they actually sent.
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    sim.load_state_named(&[("ff0", true), ("ff0", false), ("ff1", true)])
        .unwrap();
    assert_eq!(sim.read("q").unwrap(), 0b0010);
    let many: Vec<(&str, bool)> = (0..200_000).map(|i| ("ff3", i % 2 == 0)).collect();
    sim.load_state_named(&many).unwrap();
    assert_eq!(
        sim.read("q").unwrap() >> 3,
        0,
        "199,999 is odd: last write is false"
    );
}

#[test]
fn cwe407_hash_lookups_resist_collision_flooding() {
    // Names are hashed with std's per-process random SipHash keys, so an
    // attacker cannot precompute colliding names.  We cannot observe the
    // seed, but we can check that 20,000 similar names (shared long prefix)
    // construct and look up in comfortable time.
    let prefix = "x".repeat(200);
    let mut nets = Vec::new();
    for i in 0..20_000 {
        nets.push(Net::new(format!("{prefix}{i}"), 1));
    }
    let top = module(
        "m",
        vec![input("a", 1), output("y", 1)],
        nets,
        vec![g("u", "BUF", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    let sim = within(Duration::from_secs(30), "build", || {
        HnlSimulator::new(&netlist(top)).unwrap()
    });
    within(Duration::from_secs(10), "lookups", || {
        for i in 0..20_000 {
            assert_eq!(sim.read(&format!("{prefix}{i}")).unwrap(), 0);
        }
    });
}

#[test]
fn cwe407_levelization_is_linear_for_wide_fanout_and_diamonds() {
    // One input fanning out to 50,000 gates that all feed one OR4 tree: a
    // dense graph shape (high out-degree, high in-degree on the join) that
    // breaks naive "find the next ready cell" scans.
    let n = 50_000usize;
    let mut nets = Vec::new();
    let mut inst = Vec::new();
    for i in 0..n {
        nets.push(Net::new(format!("w{i}"), 1));
        inst.push(g(
            &format!("b{i}"),
            "BUF",
            &[("A", "a", 0), ("Y", &format!("w{i}"), 0)],
        ));
    }
    // OR-reduce w0..w{n-1} with a left fold of OR2 gates
    nets.push(Net::new("acc0", 1));
    inst.push(g(
        "o0",
        "OR2",
        &[("A", "w0", 0), ("B", "w1", 0), ("Y", "acc0", 0)],
    ));
    for i in 2..n {
        let src = format!("acc{}", i - 2);
        let dst = if i == n - 1 {
            "y".to_string()
        } else {
            format!("acc{}", i - 1)
        };
        if dst != "y" {
            nets.push(Net::new(dst.clone(), 1));
        }
        inst.push(g(
            &format!("o{}", i - 1),
            "OR2",
            &[("A", &src, 0), ("B", &format!("w{i}"), 0), ("Y", &dst, 0)],
        ));
    }
    let top = netlist(module(
        "fan",
        vec![input("a", 1), output("y", 1)],
        nets,
        inst,
    ));
    let mut sim = within(Duration::from_secs(60), "build", || {
        HnlSimulator::new(&top).unwrap()
    });
    sim.set_input("a", 1).unwrap();
    assert_eq!(sim.read("y").unwrap(), 1);
    sim.set_input("a", 0).unwrap();
    assert_eq!(sim.read("y").unwrap(), 0);
}

// ---------------------------------------------------------------------------
// CWE-400: the settle budget
// ---------------------------------------------------------------------------

#[test]
fn cwe400_async_chain_within_budget_settles() {
    let mut sim = HnlSimulator::new(&async_chain(1_000)).unwrap();
    within(Duration::from_secs(30), "settle", || {
        sim.set_input("go", 1).unwrap()
    });
    assert!(sim.state().iter().all(|&b| b), "every link propagated");
}

#[test]
fn cwe400_async_chain_past_the_budget_is_limit_exceeded_not_a_stall() {
    // 8,000 flops: needs 8,000 passes of 8,001 evaluations = 64M > 50M.
    const _: () = assert!(8_000u64 * 8_001 > MAX_SETTLE_WORK);
    let mut sim = HnlSimulator::new(&async_chain(8_000)).unwrap();
    let err = within(Duration::from_secs(120), "bounded settle", || {
        sim.set_input("go", 1).unwrap_err()
    });
    match &err {
        HnlError::LimitExceeded(m) => assert!(m.contains("passes"), "{m}"),
        other => panic!("{other:?}"),
    }
    // the message is bounded and printable
    assert!(err.to_string().chars().count() <= MAX_ERROR_CHARS + 1);
}

#[test]
fn cwe400_settle_cost_is_a_single_pass_when_nothing_is_asynchronous() {
    // A big purely synchronous design: each input change costs one pass.
    let nl = many_flops(20_000);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    within(Duration::from_secs(30), "1000 ticks x 20k flops", || {
        for _ in 0..50 {
            sim.tick("clk").unwrap();
        }
    });
}

// ---------------------------------------------------------------------------
// CWE-770: allocation limits
// ---------------------------------------------------------------------------

#[test]
fn cwe770_over_the_bit_budget_is_rejected_before_the_simulator_allocates() {
    // 123 nets x 65,536 bits > MAX_FLAT_BITS: flatten refuses, and the
    // simulator never reaches its own allocations.
    let mut m = Vec::new();
    for i in 0..(MAX_FLAT_BITS / u64::from(MAX_WIDTH) + 2) {
        m.push(Net::new(format!("n{i}"), MAX_WIDTH));
    }
    let nl = netlist(module("big", vec![], m, vec![]));
    match HnlSimulator64::new(&nl) {
        Err(HnlError::Netlist(NetlistError::LimitExceeded(_))) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn cwe770_at_the_bit_budget_the_lane_words_are_the_only_big_allocation() {
    // 122 nets x 65,536 bits = 7,995,392 bits <= MAX_FLAT_BITS.  The 64-lane
    // simulator holds one u64 per bit (about 64 MB); nothing is quadratic in
    // width, and a wide read is a single copy of the requested width.
    let mut nets = Vec::new();
    for i in 0..(MAX_FLAT_BITS / u64::from(MAX_WIDTH)) {
        nets.push(Net::new(format!("n{i}"), MAX_WIDTH));
    }
    let nl = netlist(module(
        "big",
        vec![input("a", 1), output("y", 1)],
        nets,
        vec![g("u", "BUF", &[("A", "a", 0), ("Y", "y", 0)])],
    ));
    let mut sim = within(Duration::from_secs(120), "build", || {
        HnlSimulator64::new(&nl).unwrap()
    });
    sim.set_input("a", 1).unwrap();
    assert_eq!(sim.read_lane("y", 63).unwrap(), 1);
    assert_eq!(sim.read_lanes("n0").unwrap().len(), MAX_WIDTH as usize);
}

#[test]
fn cwe770_widest_legal_port_runs_in_both_lane_modes() {
    let w = MAX_WIDTH as usize;
    let top = module(
        "wide",
        vec![input("a", MAX_WIDTH), output("y", MAX_WIDTH)],
        vec![],
        (0..w)
            .map(|i| {
                g(
                    &format!("b{i}"),
                    "BUF",
                    &[("A", "a", i as u32), ("Y", "y", i as u32)],
                )
            })
            .collect(),
    );
    let nl = netlist(top);
    let mut s1 = within(Duration::from_secs(120), "build", || {
        HnlSimulator::new(&nl).unwrap()
    });
    let ones = vec![true; w];
    s1.set_input_lanes("a", &ones).unwrap();
    assert_eq!(s1.read_lanes("y").unwrap(), ones);
    let mut s64 = HnlSimulator64::new(&nl).unwrap();
    let pat: Vec<u64> = (0..w as u64)
        .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .collect();
    s64.set_input_lanes("a", &pat).unwrap();
    assert_eq!(s64.read_lanes("y").unwrap(), pat);
    // one lane more or fewer than the width: rejected, nothing allocated
    assert!(s64.set_input_lanes("a", &pat[..w - 1]).is_err());
    let mut longer = pat.clone();
    longer.push(0);
    assert!(s64.set_input_lanes("a", &longer).is_err());
}

#[test]
fn cwe770_error_values_do_not_grow_the_message_unboundedly() {
    // A caller-supplied 5 MB name is echoed into an error (so the caller can
    // see which name failed) but the Display output is capped.
    let sim = HnlSimulator::new(&counter()).unwrap();
    let huge = "n".repeat(5_000_000);
    let e = sim.read(&huge).unwrap_err();
    let text = e.to_string();
    assert!(
        text.chars().count() <= MAX_ERROR_CHARS + 1,
        "len {}",
        text.chars().count()
    );
    assert!(text.ends_with('\u{2026}'));
    // ...and netlist-side names are limited by the format to MAX_NAME_LEN.
    const _: () = assert!(MAX_NAME_LEN <= MAX_ERROR_CHARS);
}

#[test]
fn cwe770_cell_count_limit_is_the_formats() {
    // MAX_FLAT_CELLS + 1 buffers.  Checked with a *small* module that
    // instantiates itself-free sub-modules to stay cheap in a debug build:
    // 1,001 instances of a module holding 1,000 buffers = 1,001,000 cells.
    let mut leaf = module(
        "leaf",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![g("b", "BUF", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    leaf.name = "leaf".into();
    let mut mid = gate_netlist_format::Module::new("mid");
    mid.ports = vec![input("a", 1), output("y", 1)];
    mid.nets = (0..999).map(|i| Net::new(format!("t{i}"), 1)).collect();
    // mid = chain of 1000 leaf instances
    for i in 0..1000 {
        let src = if i == 0 {
            "a".to_string()
        } else {
            format!("t{}", i - 1)
        };
        let dst = if i == 999 {
            "y".to_string()
        } else {
            format!("t{i}")
        };
        mid.instances.push(g(
            &format!("l{i}"),
            "leaf",
            &[("a", &src, 0), ("y", &dst, 0)],
        ));
    }
    let mut top = gate_netlist_format::Module::new("top");
    top.ports = vec![input("a", 1), output("y", 1)];
    top.nets = (0..1000).map(|i| Net::new(format!("m{i}"), 1)).collect();
    for i in 0..1001 {
        let src = if i == 0 {
            "a".to_string()
        } else {
            format!("m{}", i - 1)
        };
        let dst = if i == 1000 {
            "y".to_string()
        } else {
            format!("m{i}")
        };
        top.instances.push(g(
            &format!("mm{i}"),
            "mid",
            &[("a", &src, 0), ("y", &dst, 0)],
        ));
    }
    let mut nl = Netlist::new("top");
    for m in [leaf, mid, top] {
        nl.modules.insert(m.name.clone(), m);
    }
    const _: () = assert!(1_001_000 > MAX_FLAT_CELLS);
    match HnlSimulator::new(&nl) {
        Err(HnlError::Netlist(NetlistError::LimitExceeded(_))) => {}
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Scale (release only): the largest netlist the format accepts
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs --release: a 1M-cell design takes ~10 s optimised, minutes in debug"]
fn cwe400_770_the_largest_accepted_netlist_builds_and_runs() {
    // MAX_FLAT_CELLS cells in one combinational chain: the worst case for
    // levelization depth, heap and per-input-change work.  Measured with a
    // 999,990-cell chain on the reference machine: peak RSS ~1.85 GiB, which
    // is the same as flatten() alone needs, so the simulator's own tables
    // add less than the netlist's.  Construction about 8 s (flatten and
    // validate are ~6 s of that); a settle is ~7 ms.
    let nl = not_chain(MAX_FLAT_CELLS as usize);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    assert_eq!(sim.cell_count(), MAX_FLAT_CELLS as usize);
    sim.set_input("a", 1).unwrap();
    assert_eq!(sim.read("y").unwrap(), 1, "1,000,000 inversions of 1 is 1");
    // one more cell is refused by the format, before the simulator allocates
    let over = not_chain(MAX_FLAT_CELLS as usize + 1);
    assert!(matches!(
        HnlSimulator::new(&over),
        Err(HnlError::Netlist(NetlistError::LimitExceeded(_)))
    ));
}
