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
//!   precomputed flop-name index, a single-pass settle): tested with
//!   deterministic *operation counts* (`HnlSimulatorG::work`) where the cost
//!   is an evaluation count, and with a *scaling ratio* (time for 2n over
//!   time for n, best of several runs, must stay well under the 4x of a
//!   quadratic) where it is construction time.  There are no absolute
//!   wall-clock bounds.
//!
//! The asynchronous R/S fixed point that used to need a work budget is gone:
//! controls are state independent, so `settle` is one pass (tested by exact
//! counts), and a design with state-dependent controls is refused at
//! construction.
//!
//! The largest-netlist scale test is `#[ignore]`d (it needs a release build to
//! run in about a second); `BUILD` runs it with `cargo test --release -- --ignored`.

mod common;

use common::*;
use gate_netlist_format::{
    Net, Netlist, NetlistError, MAX_FLAT_BITS, MAX_FLAT_CELLS, MAX_NAME_LEN, MAX_WIDTH,
};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64, MAX_ERROR_CHARS};
use std::time::{Duration, Instant};

/// Best (minimum) wall time of `runs` executions of `f`: the minimum filters
/// out scheduler noise, which only ever adds time.
fn best_of(runs: usize, mut f: impl FnMut()) -> Duration {
    (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .min()
        .unwrap()
}

/// Fail unless `f(2n)` takes less than `3.0 x` as long as `f(n)`: linear
/// work gives about 2x, quadratic about 4x, so 3x separates them.
///
/// ## Why up to three attempts
///
/// Wall time on a shared machine is noisy: with other test binaries on every
/// core, a linear step was measured at x3.1 to x5.1 (review round 2).  Noise
/// only ever *adds* time, and it rarely hits the same measurement three
/// times running, while a genuinely quadratic step is about x4 on *every*
/// attempt.  So the check passes as soon as one attempt shows the linear
/// ratio, and fails only if all three are super-linear.  The exact,
/// deterministic `work()` assertions in this file are the hard check;
/// this one guards the parts `work()` does not count (hashing, allocation).
fn assert_scales_linearly(what: &str, n: usize, mut f: impl FnMut(usize)) {
    let mut seen = Vec::new();
    for _ in 0..3 {
        let t1 = best_of(5, || f(n));
        let t2 = best_of(5, || f(2 * n));
        let ratio = t2.as_secs_f64() / t1.as_secs_f64();
        if ratio < 3.0 {
            return;
        }
        seen.push(format!("{t1:?} -> {t2:?} (x{ratio:.2})"));
    }
    panic!(
        "{what}: {n} -> {} was super-linear on every attempt: {}",
        2 * n,
        seen.join("; ")
    );
}

/// `n` DFF_RS flops whose R and S come from the input ports `r` and `s`
/// (state independent: accepted), each with its own Q net.
fn async_fan(n: usize) -> Netlist {
    let mut nets = Vec::with_capacity(n);
    let mut inst = Vec::with_capacity(n);
    for i in 0..n {
        nets.push(Net::new(format!("q{i}"), 1));
        inst.push(g(
            &format!("f{i}"),
            "DFF_RS",
            &[
                ("D", "d", 0),
                ("CLK", "clk", 0),
                ("R", "r", 0),
                ("S", "s", 0),
                ("Q", &format!("q{i}"), 0),
            ],
        ));
    }
    netlist(module(
        "fan",
        vec![input("clk", 1), input("d", 1), input("r", 1), input("s", 1)],
        nets,
        inst,
    ))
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
    // many flops and as many nets.  The old check scanned every signal for
    // every flop (quadratic); the input-bit table makes it one lookup per
    // flop.  Construction time must double when the design doubles...
    assert_scales_linearly("construction", 10_000, |n| {
        let nl = many_flops(n);
        HnlSimulator::new(&nl).unwrap();
    });
    // ...and a tick costs exactly three clock-port updates, each visiting
    // every flop once and the (empty) combinational list: 3 * flops.
    for n in [10_000usize, 20_000] {
        let mut sim = HnlSimulator::new(&many_flops(n)).unwrap();
        assert_eq!(sim.flop_count(), n);
        sim.set_input("d", 1).unwrap();
        let w0 = sim.work();
        sim.tick("clk").unwrap();
        assert_eq!(sim.work() - w0, 3 * n as u64);
        assert!(sim.state().iter().all(|&b| b));
    }
}

#[test]
fn cwe407_load_state_named_is_linear_in_flops_plus_names() {
    // every flop named once, last-to-first (worst case for a linear scan)
    let run = |n: usize, sim: &mut HnlSimulator| {
        let names: Vec<String> = (0..n).map(|i| format!("f{i}")).collect();
        let pairs: Vec<(&str, bool)> = names.iter().rev().map(|n| (n.as_str(), true)).collect();
        sim.load_state_named(&pairs).unwrap();
    };
    assert_scales_linearly("load_state_named", 10_000, |n| {
        let mut sim = HnlSimulator::new(&many_flops(n)).unwrap();
        run(n, &mut sim);
        assert!(sim.state().iter().all(|&b| b));
    });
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
    // seed, but we can check that names sharing a long prefix construct and
    // look up in linear time.
    let prefix = "x".repeat(200);
    assert_scales_linearly("build + lookups of similar names", 5_000, |n| {
        let nets: Vec<Net> = (0..n)
            .map(|i| Net::new(format!("{prefix}{i}"), 1))
            .collect();
        let top = module(
            "m",
            vec![input("a", 1), output("y", 1)],
            nets,
            vec![g("u", "BUF", &[("A", "a", 0), ("Y", "y", 0)])],
        );
        let sim = HnlSimulator::new(&netlist(top)).unwrap();
        for i in 0..n {
            assert_eq!(sim.read(&format!("{prefix}{i}")).unwrap(), 0);
        }
    });
}

#[test]
fn cwe407_levelization_is_linear_for_wide_fanout_and_diamonds() {
    // One input fanning out to n gates that all feed one OR2 fold: a dense
    // graph shape (high out-degree, high in-degree on the join) that breaks
    // naive "find the next ready cell" scans.
    let build = |n: usize| {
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
        netlist(module(
            "fan",
            vec![input("a", 1), output("y", 1)],
            nets,
            inst,
        ))
    };
    assert_scales_linearly("levelization", 10_000, |n| {
        HnlSimulator::new(&build(n)).unwrap();
    });
    let mut sim = HnlSimulator::new(&build(20_000)).unwrap();
    // one input change = exactly one pass over the combinational cells
    let w0 = sim.work();
    sim.set_input("a", 1).unwrap();
    assert_eq!(sim.work() - w0, sim.cell_count() as u64);
    assert_eq!(sim.read("y").unwrap(), 1);
    sim.set_input("a", 0).unwrap();
    assert_eq!(sim.read("y").unwrap(), 0);
}

// ---------------------------------------------------------------------------
// CWE-400: settling is one pass
// ---------------------------------------------------------------------------

#[test]
fn cwe400_async_chain_is_rejected_in_one_pass_not_iterated() {
    // Each flop's S is the previous flop's Q: state-dependent controls.  The
    // worst case for the old fixed-point loop (n passes of n cells) is now a
    // construction-time error found by one linear sweep.
    for n in [1_000usize, 8_000] {
        match HnlSimulator::new(&async_chain(n)) {
            Err(HnlError::Unsupported(m)) => assert!(m.contains("depends on flop state"), "{m}"),
            other => panic!("{other:?}"),
        }
    }
    assert_scales_linearly("async-chain rejection", 2_000, |n| {
        assert!(HnlSimulator::new(&async_chain(n)).is_err());
    });
}

#[test]
fn cwe400_many_async_flops_settle_with_exactly_one_pass() {
    // n flops controlled by input ports.  Changing R re-evaluates the
    // (empty) logic, forces n flops once, and re-evaluates: work = n
    // regardless of n's size, never n * n.
    for n in [1_000usize, 2_000, 4_000] {
        let mut sim = HnlSimulator::new(&async_fan(n)).unwrap();
        sim.set_input("d", 1).unwrap();
        sim.tick("clk").unwrap();
        assert!(sim.state().iter().all(|&b| b));
        let w0 = sim.work();
        sim.set_input("r", 1).unwrap();
        assert_eq!(sim.work() - w0, n as u64, "one pass over {n} async flops");
        assert!(sim.state().iter().all(|&b| !b), "reset reached every flop");
        // held in reset: an edge with D=1 leaks nothing
        sim.tick("clk").unwrap();
        assert!(sim.state().iter().all(|&b| !b));
    }
}

#[test]
fn cwe400_settle_cost_is_a_single_pass_when_nothing_is_asynchronous() {
    // A big purely synchronous design: each tick costs 3 * flops, always.
    let nl = many_flops(20_000);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    let w0 = sim.work();
    for _ in 0..50 {
        sim.tick("clk").unwrap();
    }
    assert_eq!(sim.work() - w0, 50 * 3 * 20_000);
}

// ---------------------------------------------------------------------------
// CWE-770: allocation limits
// ---------------------------------------------------------------------------

#[test]
fn cwe770_over_the_bit_budget_is_rejected_before_the_simulator_allocates() {
    // 246 nets x 4,096 bits = 1,007,616 > MAX_FLAT_BITS (1,000,000): flatten
    // refuses, and the simulator never reaches its own allocations.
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
    // 244 nets x 4,096 bits = 999,424 bits <= MAX_FLAT_BITS.  The 64-lane
    // simulator holds one u64 per bit (about 8 MB); nothing is quadratic in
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
    let mut sim = HnlSimulator64::new(&nl).unwrap();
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
    let mut s1 = HnlSimulator::new(&nl).unwrap();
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
        text.chars().count() <= MAX_ERROR_CHARS,
        "len {}",
        text.chars().count()
    );
    assert!(text.ends_with("..."));
    // ...and netlist-side names are limited by the format to MAX_NAME_LEN.
    const _: () = assert!(MAX_NAME_LEN <= MAX_ERROR_CHARS);
}

#[test]
fn cwe770_cell_count_limit_is_the_formats() {
    // MAX_FLAT_CELLS + 1 or more buffers.  Checked with a *small* module that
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
#[ignore = "needs --release: a 100k-cell design takes about a second optimised, much longer in debug"]
fn cwe400_770_the_largest_accepted_netlist_builds_and_runs() {
    // MAX_FLAT_CELLS (100,000) cells in one combinational chain: the worst
    // case for levelization depth, heap and per-input-change work.  The
    // numbers measured for this test are in the README ("Measured at the
    // format's maximum").
    let nl = not_chain(MAX_FLAT_CELLS as usize);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    assert_eq!(sim.cell_count(), MAX_FLAT_CELLS as usize);
    sim.set_input("a", 1).unwrap();
    assert_eq!(sim.read("y").unwrap(), 1, "100,000 inversions of 1 is 1");
    // Free the first design before building the second, so the peak memory
    // of this test is one netlist plus one simulator, not two of each.
    drop(sim);
    drop(nl);
    // one more cell is refused by the format, before the simulator allocates
    let over = not_chain(MAX_FLAT_CELLS as usize + 1);
    assert!(matches!(
        HnlSimulator::new(&over),
        Err(HnlError::Netlist(NetlistError::LimitExceeded(_)))
    ));
}
