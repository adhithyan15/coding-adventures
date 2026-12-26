//! Attack tests, classes CWE-400/409/674/407/190: resource exhaustion through
//! this crate's blocks.  Budgets are reserved *before* anything is emitted, and
//! hierarchy amplification (many instances of a module) is counted, not
//! expanded.

use hnl_builder::{BuildError, Limits, NetlistBuilder};
use ingot4_netlist::*;

fn tiny(max_cells: usize) -> NetlistBuilder {
    NetlistBuilder::with_limits(
        "top",
        Limits {
            max_cells,
            ..Limits::DEFAULT
        },
    )
}

type Build =
    fn(&mut NetlistBuilder, hnl_builder::Sig, &hnl_builder::Bus, &hnl_builder::Bus, &RegWrite);

#[test]
fn hostile_every_block_refuses_before_emitting_when_the_budget_is_too_small() {
    // 4 cells is less than any block here needs (jcn_taken needs exactly 5).
    let blocks: [(&str, Build); 7] = [
        ("alu", |b, s, d4, _, _| {
            alu(b, d4, d4, d4, s);
        }),
        ("acc_cy", |b, s, d4, _, _| {
            acc_cy(b, d4, s, s, s, s, s);
        }),
        ("regfile", |b, s, d4, _, w| {
            regfile(b, s, s, w, w, d4);
        }),
        ("pc", |b, s, _, d8, _| {
            pc(b, d8, s, s, s, s);
        }),
        ("return_stack", |b, s, _, d8, _| {
            return_stack(b, s, s, d8, s, s);
        }),
        ("decode", |b, s, _, d8, _| {
            decode(b, d8, s);
        }),
        ("jcn_taken", |b, s, d4, _, _| {
            jcn_taken(b, d4, s, s, s);
        }),
    ];
    for (name, build) in blocks {
        let mut b = tiny(4);
        let s = b.input_bit("s");
        let d4 = b.input("d4", 4);
        let d8 = b.input("d8", 8);
        let w = RegWrite {
            we: s,
            addr: d4.clone(),
            data: d4.clone(),
        };
        build(&mut b, s, &d4, &d8, &w);
        assert!(
            matches!(b.error(), Some(BuildError::TooManyCells { limit: 4 })),
            "{name}: {:?}",
            b.error()
        );
    }
}

/// Build `count` ALU instances (`u0`, `u1`, ...) into a fresh builder.
fn alu_farm(limits: Limits, count: usize) -> NetlistBuilder {
    let mut b = NetlistBuilder::with_limits("top", limits);
    let s = b.input_bit("s");
    let d4 = b.input("d4", 4);
    for i in 0..count {
        alu_inst(&mut b, &format!("u{i}"), &d4, &d4, &d4, s);
        if !b.is_ok() {
            break;
        }
    }
    b
}

#[test]
fn hostile_hierarchy_amplification_is_counted_not_expanded() {
    // Many instances of one module are *counted*, never expanded, and the
    // builder stops after exactly as many ALUs as its tightest ledger allows.
    //
    // Which ledger is tightest is not obvious, so derive it instead of
    // assuming.  Three of the builder's budgets grow with every ALU instance:
    //
    //   1. cells:  an instance counts as itself plus everything its module
    //      flattens to, so one ALU costs 1 + 109 = 110 against
    //      `max_cells` (100 000)           -> at most 909 ALUs;
    //   2. stored bytes (`max_stored_bytes`, 112 MiB): about 2.5 KB per
    //      instance (its record, its 14 pin connections and its output
    //      nets)                           -> thousands of ALUs;
    //   3. flat bytes (`max_flat_bytes`, 120 MiB): what `flatten()` will
    //      charge (and really allocate) for the instance's cloned cells and
    //      prefixed names, well over 100 KB per ALU -> several hundred
    //      ALUs; the exact figure moves with the builder's cost model, so
    //      it is derived below, never written down.
    //
    // So the *flat-byte* ledger binds first (and the test asserts it),
    // which is why the old "max_cells / 109" figure (917) was wrong.  The
    // exact boundary is read off the builder's own published figure,
    // `NetlistBuilder::usage().flat_bytes`: it is cumulative and an instance
    // is refused when adding its price would pass `max_flat_bytes`.  The
    // price is not constant (the flattened names carry the instance name, so
    // `u10` costs more than `u9`), hence the oracle: a second builder with the
    // flat-byte limit lifted to its hard ceiling records the running total
    // after each ALU, and N is the largest count whose total fits the default.
    let limits = Limits::DEFAULT;
    let cells_per_alu = 1 + 109; // an instance plus the cells of its module
    let by_cells = limits.max_cells / cells_per_alu;

    let mut oracle = NetlistBuilder::with_limits(
        "top",
        Limits {
            max_flat_bytes: hnl_builder::HARD_MAX_FLAT_BYTES,
            ..limits
        },
    );
    let s = oracle.input_bit("s");
    let d4 = oracle.input("d4", 4);
    let mut fit = 0usize;
    for i in 0.. {
        alu_inst(&mut oracle, &format!("u{i}"), &d4, &d4, &d4, s);
        assert!(
            oracle.is_ok(),
            "oracle refused ALU {i}: {:?}",
            oracle.error()
        );
        let u = oracle.usage();
        if u.flat_bytes > limits.max_flat_bytes as u64 {
            break; // ALU number i (0-based) is the first that does not fit
        }
        // While the flat-byte ledger still has room, the other two must too:
        // that is what makes it the binding one.
        assert!(u.flat_cells <= limits.max_cells, "cells bind first");
        assert!(
            u.stored_bytes <= limits.max_stored_bytes as u64,
            "storage binds first"
        );
        fit = i + 1;
    }
    assert!(
        fit < by_cells,
        "flat bytes must bind before cells: {fit} vs {by_cells}"
    );
    assert!(fit > 100, "sanity: the cap is not absurdly small ({fit})");

    // The real builder, default limits: N fit (accepted at instance time;
    // `finish()` re-prices with the final names and may still refuse,
    // which fails closed), N + 1 is refused with the
    // typed flat-byte error naming the limit.
    let b = alu_farm(limits, fit);
    assert!(b.is_ok(), "{fit} ALUs must fit: {:?}", b.error());
    assert_eq!(b.usage().flat_cells, fit * cells_per_alu);
    let b = alu_farm(limits, fit + 1);
    assert!(
        matches!(
            b.error(),
            Some(BuildError::TooManyFlatBytes { limit }) if *limit == limits.max_flat_bytes
        ),
        "{:?}",
        b.error()
    );
    // ... and a runaway loop is cut at the same place, quickly.
    let b = alu_farm(limits, 10_000);
    assert_eq!(
        b.usage().flat_cells,
        fit * cells_per_alu,
        "stopped after exactly {fit}"
    );
    assert!(matches!(
        b.finish(),
        Err(BuildError::TooManyFlatBytes { .. })
    ));
}

#[test]
fn hostile_the_maximum_accepted_blocks_stay_small() {
    // The widest accepted stack and PC are bounded by MAX_PC_WIDTH, MAX_STACK_DEPTH.
    let mut b = NetlistBuilder::new("top");
    let (s, clk, rst) = (b.input_bit("s"), b.input_bit("clk"), b.input_bit("rst"));
    let din = b.input("din", MAX_PC_WIDTH);
    let o = return_stack_n(&mut b, MAX_STACK_DEPTH, s, s, &din, clk, rst);
    assert_eq!(o.top.len(), MAX_PC_WIDTH);
    let nl = b.finish().expect("largest legal stack builds");
    assert!(nl.flatten().unwrap().stats().total_cells < 2_000);
}

/// The four module helpers, asked for once each.
fn all_four(b: &mut NetlistBuilder) {
    assert_eq!(alu_module(b), "ingot4_alu");
    decode_module(b);
    acc_cy_module(b);
    jcn_taken_module(b);
}

#[test]
fn hostile_repeated_module_definitions_are_idempotent() {
    // Repeated requests for the same module define it once: the netlist gains
    // no module, cell or byte (CWE-407: no quadratic or unbounded growth).
    //
    // A request for a name that is taken is not free.  `define_once` rebuilds
    // the module to check that it is the same circuit, and charges that work
    // to a budget of `Limits::max_reuse_bytes` (four times the storage limit).
    // So the number of repeats that are accepted is finite, about 1 200
    // rounds of these four at the default limits.  Idempotence is checked
    // inside that, and the second half checks that a runaway loop is refused
    // with the typed error instead of running for as long as the caller asks
    // (100 000 rounds used to take about 30 s).
    let mut b = NetlistBuilder::new("top");
    all_four(&mut b);
    let once = b.usage();
    for _ in 0..500 {
        all_four(&mut b);
    }
    assert_eq!(b.usage(), once, "reuse adds nothing to the netlist");
    let nl = b.finish().expect("builds");
    assert_eq!(nl.modules.len(), 5, "4 module kinds + top");

    // The bound is counted in requests, not seconds: the loop below stops at
    // the refusal, and the refusal must arrive within a few thousand rounds.
    let mut b = NetlistBuilder::new("top");
    let mut rounds = 0;
    while b.is_ok() && rounds < 100_000 {
        // Each helper returns its module's name whether or not it was refused.
        assert_eq!(alu_module(&mut b), "ingot4_alu", "round {rounds}");
        assert_eq!(decode_module(&mut b), "ingot4_decoder", "round {rounds}");
        assert_eq!(acc_cy_module(&mut b), "ingot4_acc_cy", "round {rounds}");
        assert_eq!(
            jcn_taken_module(&mut b),
            "ingot4_jcn_taken",
            "round {rounds}"
        );
        rounds += 1;
    }
    assert!((500..5_000).contains(&rounds), "{rounds}");
    let limit = Limits::DEFAULT.max_reuse_bytes();
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooMuchReuseWork { limit }
    );
}

#[test]
fn hostile_no_recursion_in_any_generator() {
    // The blocks are loops over fixed ranges; a deep module nest through the
    // kit is cut by its own depth limit rather than by stack overflow.
    let mut b = NetlistBuilder::with_limits(
        "top",
        Limits {
            max_module_depth: 2,
            ..Limits::DEFAULT
        },
    );
    b.define_module("outer", |m| {
        m.define_module("mid", |m2| {
            m2.define_module("inner", |m3| {
                let s = m3.input_bit("s");
                let d = m3.input("d", 4);
                alu(m3, &d, &d, &d, s);
            });
        });
    });
    assert!(matches!(b.finish(), Err(BuildError::ModuleDepth { .. })));
}
