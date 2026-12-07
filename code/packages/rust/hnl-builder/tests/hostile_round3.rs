//! Security review, round 3: the findings of round 2, each as an attack
//! that used to work.
//!
//! * HIGH 1: instance pins were capped per module at 5 million and cost up
//!   to 740 bytes each; output pins were free.
//! * HIGH 2: every budget except total net bits was per module, and 4095
//!   sibling modules each got a fresh one.
//! * MEDIUM: `Ok` from `finish()` did not mean `flatten()` would succeed
//!   (deep instance chains, a wide leaf instantiated many times).
//! * LOW 1: three error messages echoed their label raw; `output_bus`
//!   checked the width before the name.
//! * LOW 2: builder ids wrapped after 2^32 builders (unit tests in
//!   `src/builder.rs` cover the counter itself).
//! * INFO: `max_modules` did not count the top; a panicking `define_module`
//!   closure left the parent with no modules and no error.
//!
//! The full-size versions (seconds and megabytes) are in
//! `tests/hostile_release.rs`; here the same mechanisms are exercised with
//! small limits so that they run in a debug build on every platform.
//!
//! The second half is the evidence for the flat ledger: a **replay** of the
//! accounting in `gate-netlist-format/src/flatten.rs`, run on netlists the
//! builder produced, compared with what the builder charged.

use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use gate_netlist_format::{
    Module, Netlist, BUILTIN_CELL_TYPES, MAX_FLAT_BYTES, MAX_FLAT_WORK, MAX_HIER_DEPTH,
};
use hnl_builder::{BuildError, Bus, Limits, NetlistBuilder, Sig};

mod common;
use common::Rng;

fn with(f: impl FnOnce(&mut Limits)) -> Limits {
    let mut l = Limits::DEFAULT;
    f(&mut l);
    l
}

/// A module `name` of `cells` chained NOT cells, `a` in, `y` out.
fn chain(b: &mut NetlistBuilder, name: &str, cells: usize) {
    b.define_module(name, |m| {
        let mut x = m.input_bit("a");
        for _ in 0..cells {
            x = m.not(x);
        }
        m.output_sig("y", x);
    });
}

// ------------------------------------------------------------------ HIGH 1

#[test]
fn high1_input_and_output_pins_are_both_charged_to_the_storage_ledger() {
    // Two modules with 50 one-bit ports each, one all inputs, one all
    // outputs.  An instance of either stores 50 connections; before round 3
    // the outputs were not charged at all.
    let mut b = NetlistBuilder::new("top");
    b.define_module("ins", |m| {
        for p in 0..50 {
            m.input(&format!("i{p}"), 1);
        }
    });
    b.define_module("outs", |m| {
        for p in 0..50 {
            m.output(&format!("o{p}"), 1);
        }
    });
    let x = b.input("x", 1);
    let names: Vec<String> = (0..50).map(|p| format!("i{p}")).collect();
    let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();

    let s0 = b.usage().stored_bytes;
    let _ = b.instance("u_in", "ins", &conns);
    let s1 = b.usage().stored_bytes;
    let _ = b.instance("u_out", "outs", &[]);
    let s2 = b.usage().stored_bytes;
    assert!(b.is_ok());
    // a connection is at least its map entry (176 bytes) and two names
    assert!(s1 - s0 >= 50 * (176 + 16 + 16), "inputs: {}", s1 - s0);
    // outputs cost the same connections plus the 50 fresh nets
    assert!(s2 - s1 >= s1 - s0, "outputs: {} < {}", s2 - s1, s1 - s0);
    assert!(b.finish().is_ok());
}

#[test]
fn high1_long_port_names_are_charged_per_pin() {
    // The port name is copied into every instance's connection map in the
    // finished netlist, so a 100-byte port name costs 100 bytes per pin.
    let cost_of = |name: &str| {
        let mut b = NetlistBuilder::new("top");
        b.define_module("m", |m| {
            m.input(name, 1);
        });
        let x = b.input("x", 1);
        let s0 = b.usage().stored_bytes;
        let _ = b.instance("u", "m", &[(name, &x)]);
        assert!(b.is_ok());
        b.usage().stored_bytes - s0
    };
    let short = cost_of("p");
    let long = cost_of(&"p".repeat(100));
    assert_eq!(long - short, 112 - 16, "r16(100) - r16(1)");
}

#[test]
fn high1_pin_storm_is_refused_by_the_storage_ledger() {
    // Small-scale `pins_mem`: a module with 40 long-named inputs,
    // instantiated until the ledger says stop.  The count is the ledger
    // divided by the price of one instance, not 5 million pins.
    let limit = 1 << 20;
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_stored_bytes = limit));
    let pad = "p".repeat(100);
    b.define_module("wide", |m| {
        for p in 0..40 {
            m.input(&format!("{pad}{p}"), 1);
        }
    });
    let x = b.input("x", 1);
    let names: Vec<String> = (0..40).map(|p| format!("{pad}{p}")).collect();
    let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
    let s0 = b.usage().stored_bytes;
    let _ = b.instance("u", "wide", &conns);
    let each = b.usage().stored_bytes - s0;
    let mut made = 1u64;
    while b.is_ok() {
        let _ = b.instance("u", "wide", &conns);
        made += u64::from(b.is_ok());
    }
    assert_eq!(b.error(), Some(&BuildError::TooMuchStorage { limit }));
    // within one instance of ledger / price (the price grows by a few bytes
    // with the `_k` suffix of the instance name)
    let expect = (limit as u64 - s0) / each;
    assert!(made <= expect && made + 2 >= expect, "{made} vs {expect}");
    // the refused instance stored nothing
    assert!(b.usage().stored_bytes <= limit as u64);
}

#[test]
fn high1_instout_shares_the_port_table() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        let a = m.input("a", 2);
        let n = m.not_bus(&a);
        m.output_bus("y", &n);
        m.output_bus("z", &a);
    });
    let x = b.input("x", 2);
    let o = b.instance("u", "m", &[("a", &x)]);
    assert_eq!(o.get("y").map(Vec::len), Some(2));
    assert_eq!(o.get("z").map(Vec::len), Some(2));
    // an input, an unknown port, and the default value have no bus
    assert!(o.get("a").is_none() && o.get("nope").is_none());
    assert!(hnl_builder::InstOut::default().get("y").is_none());
    let o2 = o.clone();
    assert_eq!(b.out_bus(&o2, "z"), b.out_bus(&o, "z"));
}

// ------------------------------------------------------------------ HIGH 2

#[test]
fn high2_sibling_modules_share_the_storage_ledger() {
    // Each module is small; the fourth does not fit what the first three
    // left.  Before round 3 every module had its own budget.
    for kind in ["cells", "empty_instances", "wires"] {
        let limit = 256 * 1024;
        let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_stored_bytes = limit));
        b.define_module("e", |_| {});
        let mut made = 0;
        let mut last = b.usage().stored_bytes;
        for i in 0..100 {
            b.define_module(&format!("m{i}"), |m| match kind {
                "cells" => {
                    let mut x = m.input_bit("a");
                    for _ in 0..50 {
                        x = m.not(x);
                    }
                }
                "empty_instances" => {
                    for _ in 0..150 {
                        let _ = m.instance("u", "e", &[]);
                    }
                }
                _ => {
                    let _ = m.wires("w", 200);
                }
            });
            if !b.is_ok() {
                break;
            }
            // the ledger only ever grows: a new module does not reset it
            assert!(b.usage().stored_bytes > last, "{kind}");
            last = b.usage().stored_bytes;
            made += 1;
        }
        assert_eq!(
            b.error(),
            Some(&BuildError::TooMuchStorage { limit }),
            "{kind}"
        );
        assert!((2..100).contains(&made), "{kind}: {made} modules");
        assert_eq!(
            b.finish().unwrap_err(),
            BuildError::TooMuchStorage { limit }
        );
    }
}

#[test]
fn high2_nested_modules_share_the_storage_ledger_too() {
    // The ledger travels down into nested definitions and back up.
    let mut b = NetlistBuilder::new("top");
    let s0 = b.usage().stored_bytes;
    let mut inner_seen = 0;
    b.define_module("outer", |o| {
        let s1 = o.usage().stored_bytes;
        assert!(s1 > s0, "the child sees what the parent stored");
        o.define_module("inner", |i| {
            let _ = i.wires("w", 10);
            inner_seen = i.usage().stored_bytes;
        });
        assert!(o.usage().stored_bytes >= inner_seen && inner_seen > s1);
    });
    assert!(b.usage().stored_bytes >= inner_seen);
    assert!(b.finish().is_ok());
}

#[test]
fn high2_empty_instances_cost_storage_even_though_they_have_no_bits() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("e", |_| {});
    let s0 = b.usage();
    let _ = b.instance("u", "e", &[]);
    let s1 = b.usage();
    assert_eq!(s1.total_bits, s0.total_bits);
    // an instance record in the netlist plus the builder's own
    assert!(s1.stored_bytes - s0.stored_bytes >= 192 + 112);
    assert_eq!(s1.flat_cells, s0.flat_cells + 1);
}

#[test]
fn high2_the_top_module_and_every_child_are_charged_as_modules() {
    let mut b = NetlistBuilder::new("top");
    let top = b.usage().stored_bytes;
    assert!(top >= 1280, "the top module record: {top}");
    b.define_module("m", |_| {});
    assert!(b.usage().stored_bytes - top >= 1280);
    // a ledger too small for the top module itself: born failed
    let b = NetlistBuilder::with_limits("top", with(|l| l.max_stored_bytes = 100));
    assert_eq!(b.error(), Some(&BuildError::TooMuchStorage { limit: 100 }));
    // ... or for a child module record
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_stored_bytes = 2000));
    b.define_module("m", |m| assert!(!m.is_ok()));
    assert_eq!(b.error(), Some(&BuildError::TooMuchStorage { limit: 2000 }));
}

#[test]
fn high2_names_are_charged() {
    // The same 100 wires cost more with 100-byte names.
    let cost_of = |hint: &str| {
        let mut b = NetlistBuilder::new("top");
        let s0 = b.usage().stored_bytes;
        let _ = b.wires(hint, 100);
        b.usage().stored_bytes - s0
    };
    let long = "n".repeat(100);
    assert!(cost_of(&long) >= cost_of("n") + 100 * 4 * 96);
}

// ------------------------------------------------------------------ MEDIUM

/// `levels` modules below the top, each instantiating the previous one.
fn deep_chain(levels: usize) -> NetlistBuilder {
    let mut b = NetlistBuilder::new("top");
    chain(&mut b, "m0", 1);
    for i in 1..levels {
        let prev = format!("m{}", i - 1);
        b.define_module(&format!("m{i}"), |m| {
            let a = m.input("a", 1);
            let o = m.instance("u", &prev, &[("a", &a)]);
            let y = m.out_bus(&o, "y");
            m.output_bus("y", &y);
        });
    }
    let a = b.input("a", 1);
    let o = b.instance("u", &format!("m{}", levels - 1), &[("a", &a)]);
    let y = b.out_bus(&o, "y");
    b.output_bus("y", &y);
    b
}

#[test]
fn medium_instance_hierarchy_depth_is_the_formats() {
    // 63 modules below the top are 64 levels: the deepest `flatten()` takes.
    let b = deep_chain(MAX_HIER_DEPTH - 1);
    assert_eq!(b.usage().flat_depth, MAX_HIER_DEPTH);
    let nl = b.finish().expect("64 levels");
    assert!(nl.flatten().is_ok());
    // One more used to be `Ok` and then fail in `flatten()`.
    let b = deep_chain(MAX_HIER_DEPTH);
    assert_eq!(
        b.error(),
        Some(&BuildError::HierarchyTooDeep {
            limit: MAX_HIER_DEPTH
        })
    );
    // 100 siblings in a chain: the same error, long before finish()
    assert!(matches!(
        deep_chain(100).finish(),
        Err(BuildError::HierarchyTooDeep { .. })
    ));
}

#[test]
fn medium_flat_net_bits_are_inherited_through_instances() {
    // A leaf of 1000 undriven wires: 4 instances are 4000 flat net bits.
    let l = with(|l| l.max_nets = 3500);
    let mut b = NetlistBuilder::with_limits("top", l);
    b.define_module("leaf", |m| {
        let _ = m.wires("w", 1000);
    });
    for i in 0..3 {
        let _ = b.instance(&format!("u{i}"), "leaf", &[]);
    }
    assert!(b.is_ok());
    assert_eq!(b.usage().flat_bits, 3000);
    // inherited bits are flat bits of this module, but they were declared
    // (and counted towards the netlist total) in the leaf
    assert_eq!(b.usage().total_bits, 1000);
    let _ = b.instance("u3", "leaf", &[]);
    assert_eq!(b.error(), Some(&BuildError::TooManyNets { limit: 3500 }));

    // and through two levels
    let mut b = NetlistBuilder::with_limits("top", l);
    b.define_module("leaf", |m| {
        let _ = m.wires("w", 1000);
    });
    b.define_module("mid", |m| {
        for i in 0..3 {
            let _ = m.instance(&format!("u{i}"), "leaf", &[]);
        }
    });
    let _ = b.instance("a", "mid", &[]);
    assert!(b.is_ok());
    let _ = b.instance("b", "mid", &[]);
    assert_eq!(b.error(), Some(&BuildError::TooManyNets { limit: 3500 }));
}

#[test]
fn medium_flat_cells_count_the_instance_itself_as_flatten_does() {
    // `flatten()` counts an instance of a user module as one expansion plus
    // its contents.  The builder used to count max(contents, 1).
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_cells = 12));
    chain(&mut b, "c", 5);
    let a = b.input("a", 1);
    let _ = b.instance("u0", "c", &[("a", &a)]);
    assert_eq!(b.usage().flat_cells, 6);
    let _ = b.instance("u1", "c", &[("a", &a)]);
    assert_eq!(b.usage().flat_cells, 12);
    let nl = b.finish().expect("12 flat cells");
    // 10 cells survive flattening; 2 instances were expanded
    assert_eq!(common::cell_count(&nl.flatten().unwrap()), 10);
    assert_eq!(replay(&nl).cells, 12);

    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_cells = 11));
    chain(&mut b, "c", 5);
    let a = b.input("a", 1);
    let _ = b.instance("u0", "c", &[("a", &a)]);
    let _ = b.instance("u1", "c", &[("a", &a)]);
    assert_eq!(b.error(), Some(&BuildError::TooManyCells { limit: 11 }));

    // A module that is itself at the cell limit can be defined but not
    // instantiated: 1 + its cells is over.
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_cells = 5));
    b.define_module("c", |m| {
        let mut x = m.input_bit("a");
        for _ in 0..5 {
            x = m.not(x);
        }
    });
    assert!(b.is_ok());
    let a = b.input("a", 1);
    let _ = b.instance("u", "c", &[("a", &a)]);
    assert_eq!(b.error(), Some(&BuildError::TooManyCells { limit: 5 }));
}

#[test]
fn medium_flat_work_is_inherited_and_capped_at_the_formats() {
    // A 4096-bit port costs flatten 8194 steps per instance.
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        let _ = m.input("d", 4096);
    });
    let x = b.input("x", 4096);
    let _ = b.instance("u", "m", &[("d", &x)]);
    assert_eq!(b.usage().flat_work, 1 + 1 + 4096 + 4096);
    // a module of 600 of them is 4.9 million steps: two instances of THAT
    // module are over the format's 5 million
    b.define_module("many", |m| {
        let x = m.input("x", 4096);
        for i in 0..600 {
            let _ = m.instance(&format!("u{i}"), "m", &[("d", &x)]);
        }
    });
    assert!(b.is_ok());
    let _ = b.instance("a", "many", &[("x", &x)]);
    assert!(b.is_ok());
    let nl_work = b.usage().flat_work;
    assert!(nl_work > 600 * 8194 && nl_work <= MAX_FLAT_WORK);
    let _ = b.instance("b", "many", &[("x", &x)]);
    assert_eq!(
        b.error(),
        Some(&BuildError::TooMuchFlatWork {
            limit: MAX_FLAT_WORK
        })
    );
}

#[test]
fn medium_flat_bytes_are_refused_at_the_call_that_exceeds_them() {
    // cells: each NOT is at least 272 + 2 * 224 flat bytes
    let limit = 20_000;
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_flat_bytes = limit));
    let mut x = b.input_bit("a");
    let mut made = 0;
    while b.is_ok() {
        x = b.not(x);
        made += usize::from(b.is_ok());
    }
    assert_eq!(b.error(), Some(&BuildError::TooManyFlatBytes { limit }));
    assert_eq!(made, limit / 720);

    // instances: the module's whole flat cost, at the instance's prefix
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_flat_bytes = limit));
    chain(&mut b, "c", 10);
    let a = b.input("a", 1);
    let before = b.usage().flat_bytes;
    let _ = b.instance("u", "c", &[("a", &a)]);
    let short = b.usage().flat_bytes - before;
    let _ = b.instance(&"u".repeat(100), "c", &[("a", &a)]);
    assert_eq!(b.error(), Some(&BuildError::TooManyFlatBytes { limit }));
    // (a 100-byte instance name is a 101-byte prefix on every name below)
    assert!(short > 10 * 720 && short < limit as u64);
}

#[test]
fn medium_flat_bytes_are_checked_exactly_at_finish() {
    // Wires are not part of the running lower bound (their final names are
    // only known at finish), so a wires-only top is caught by the exact
    // check in finish(), before flatten() is tried.
    let limit = 10_000;
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_flat_bytes = limit));
    let _ = b.wires("w", 100);
    assert!(b.is_ok());
    assert_eq!(b.usage().flat_bytes, 0);
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooManyFlatBytes { limit }
    );
    // 100 one-bit wires charge 312 bytes each when flattened
    let ok = with(|l| l.max_flat_bytes = 100 * 312);
    let mut b = NetlistBuilder::with_limits("top", ok);
    let _ = b.wires("w", 100);
    assert!(b.finish().is_ok());
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_flat_bytes = 100 * 312 - 1));
    let _ = b.wires("w", 100);
    assert!(b.finish().is_err());
}

#[test]
fn medium_a_leaf_of_wires_instantiated_many_times_is_refused() {
    // Small-scale `bits_amp3`: used to be `Ok`, then `flatten()` refused.
    let l = with(|l| {
        l.max_nets = 100_000;
        l.max_flat_bytes = 1 << 20;
    });
    let mut b = NetlistBuilder::with_limits("top", l);
    b.define_module("leaf", |m| {
        let _ = m.wires("w", 500);
    });
    let mut made = 0;
    while b.is_ok() && made < 100 {
        let _ = b.instance(&format!("u{made}"), "leaf", &[]);
        made += usize::from(b.is_ok());
    }
    assert_eq!(
        b.error(),
        Some(&BuildError::TooManyFlatBytes { limit: 1 << 20 })
    );
    assert!((2..10).contains(&made), "{made}");
}

/// A design whose flattened names collide: instance `x{i}` of a module
/// whose inner names start with `u_`, next to instance `x{i}_u` of a module
/// with the same names without it.  Under a long instance path every name
/// is several kilobytes, so a megabyte-scale ledger is filled by a handful
/// of cells.
fn clash_towers(limits: Limits, pairs: usize) -> NetlistBuilder {
    let long = "i".repeat(120);
    let mut b = NetlistBuilder::with_limits("top", limits);
    b.define_module("t0", |m| {
        let a = m.input_bit("a");
        let w = m.wire("w");
        m.cell_into("NOT", &[a], w);
        m.output_sig("y", w);
    });
    for i in 1..40 {
        let prev = format!("t{}", i - 1);
        b.define_module(&format!("t{i}"), |m| {
            let a = m.input("a", 1);
            let o = m.instance(&long, &prev, &[("a", &a)]);
            let y = m.out_bus(&o, "y");
            m.output_bus("y", &y);
        });
    }
    // m1 calls the tower `iii...`, m2 calls it `u_iii...`
    for (name, inst) in [("m1", long.clone()), ("m2", format!("u_{long}"))] {
        b.define_module(name, |m| {
            let a = m.input("a", 1);
            let o = m.instance(&inst, "t39", &[("a", &a)]);
            let y = m.out_bus(&o, "y");
            m.output_bus("y", &y);
        });
    }
    let a = b.input("a", 1);
    for i in 0..pairs {
        let _ = b.instance(&format!("x{i}"), "m2", &[("a", &a)]);
        let _ = b.instance(&format!("x{i}_u"), "m1", &[("a", &a)]);
    }
    b
}

#[test]
fn medium_colliding_flat_names_are_caught_by_flatten_itself() {
    // The one thing the flat ledger does not model: `flatten()` charges a
    // little more when two flattened names collide.  With the flat limit
    // raised to the format's own ceiling a design can sit just under the
    // ledger and just over the format: finish() must then say so, with a
    // typed error, rather than return a netlist that cannot be flattened.
    let raised = with(|l| l.max_flat_bytes = MAX_FLAT_BYTES as usize);
    // find the most pairs the ledger accepts
    let mut probe = clash_towers(raised, 0);
    let a = probe.input("b", 1);
    let mut pairs = 0;
    while probe.is_ok() {
        let _ = probe.instance(&format!("x{pairs}"), "m2", &[("a", &a)]);
        let _ = probe.instance(&format!("x{pairs}_u"), "m1", &[("a", &a)]);
        pairs += usize::from(probe.is_ok());
    }
    assert!(matches!(
        probe.error(),
        Some(BuildError::TooManyFlatBytes { .. })
    ));
    assert!(pairs > 10, "{pairs}");
    // the running figure is a lower bound, so the exact check at finish may
    // refuse the last pair or two; step back until the ledger accepts
    let mut verdict = clash_towers(raised, pairs).finish();
    while matches!(verdict, Err(BuildError::TooManyFlatBytes { .. })) {
        pairs -= 1;
        verdict = clash_towers(raised, pairs).finish();
    }
    match verdict {
        Err(BuildError::Unflattenable(msg)) => {
            assert!(msg.contains("exceed"), "{msg}");
            let shown = BuildError::Unflattenable(msg).to_string();
            assert!(
                shown.starts_with("netlist cannot be flattened: "),
                "{shown}"
            );
        }
        other => panic!("expected Unflattenable, got {:?}", other.map(|_| ())),
    }
    // With the DEFAULT limit the same design, at the most pairs the ledger
    // accepts, flattens: the default leaves the format 28 MiB of slack for
    // exactly this.
    let mut verdict = clash_towers(Limits::DEFAULT, pairs).finish();
    while matches!(verdict, Err(BuildError::TooManyFlatBytes { .. })) {
        pairs -= 1;
        verdict = clash_towers(Limits::DEFAULT, pairs).finish();
    }
    let nl = verdict.expect("accepted by the ledger and by flatten()");
    assert!(replay(&nl).clashes > 0);
    assert!(nl.flatten().is_ok());
}

// ------------------------------------------------------------------- LOW 1

fn is_clean(s: &str) -> bool {
    s.chars().all(|c| c == ' ' || c.is_ascii_graphic())
}

#[test]
fn low1_every_error_message_escapes_every_string() {
    // Hostile text in every string field of every variant (the fields are
    // public, so a library block or a caller can put anything there).
    let evil = "\x1b]0;pwned\x07\x1b[2J\nFAKE LOG LINE\r\u{202e}\u{9b}31m";
    let e = || evil.to_string();
    let all = [
        BuildError::InvalidName(e()),
        BuildError::DuplicateName(e()),
        BuildError::ZeroWidth(e()),
        BuildError::WidthTooLarge {
            what: e(),
            width: 9,
            max: 8,
        },
        BuildError::WidthMismatch {
            what: e(),
            expected: 1,
            got: 2,
        },
        BuildError::UnknownPort(e()),
        BuildError::UnknownModule(e()),
        BuildError::UnknownCellKind(e()),
        BuildError::BadPinCount {
            kind: e(),
            expected: 1,
            got: 2,
        },
        BuildError::Unconnected {
            instance: e(),
            port: e(),
        },
        BuildError::NoSuchInput {
            instance: e(),
            port: e(),
        },
        BuildError::DrivenTwice(e()),
        BuildError::ModuleExists(e()),
        BuildError::BadParameter(e()),
        BuildError::ReservedName(e()),
        BuildError::Invalid(e()),
        BuildError::Unflattenable(e()),
    ];
    for err in all {
        let shown = err.to_string();
        assert!(is_clean(&shown), "{err:?} displays as {shown:?}");
        assert!(shown.contains("FAKE LOG LINE"), "{shown}");
        assert!(
            shown.contains("\\u{1b}") && shown.contains("\\n"),
            "{shown}"
        );
    }
    // the variants without strings
    for (err, needle) in [
        (BuildError::TooManyCells { limit: 3 }, "3 cells"),
        (BuildError::TooManyNets { limit: 4 }, "4 nets"),
        (BuildError::TooManyModules { limit: 5 }, "5 modules"),
        (BuildError::ModuleDepth { limit: 6 }, "deeper than 6"),
        (BuildError::Overflow("x"), "overflow computing x"),
        (BuildError::ForeignSignal, "does not belong"),
        (BuildError::TooManyTotalBits { limit: 7 }, "7 net bits"),
        (BuildError::TooMuchStorage { limit: 8 }, "8 bytes stored"),
        (BuildError::TooMuchFlatWork { limit: 9 }, "9 steps"),
        (BuildError::TooManyFlatBytes { limit: 10 }, "10 bytes"),
        (BuildError::HierarchyTooDeep { limit: 11 }, "11 levels"),
        (BuildError::Poisoned, "panicked"),
    ] {
        let shown = err.to_string();
        assert!(is_clean(&shown) && shown.contains(needle), "{shown}");
    }
}

#[test]
fn low1_width_errors_reached_through_the_public_api_are_escaped() {
    let evil = "\x1b]0;pwned\x07\x1b[2J\nFAKE LOG LINE";
    // the reviewer's probe: an empty bus on an output with a hostile name
    let mut b = NetlistBuilder::new("top");
    b.output_bus(evil, &Vec::new());
    let err = b.finish().unwrap_err();
    // the NAME is what is wrong, and it is reported as a name
    assert!(matches!(err, BuildError::InvalidName(_)), "{err:?}");
    assert!(is_clean(&err.to_string()));

    // check_width / check_eq are public and take any label
    let mut b = NetlistBuilder::new("top");
    assert!(!b.check_width(evil, 0));
    assert!(matches!(b.error(), Some(BuildError::ZeroWidth(_))));
    assert!(is_clean(&b.finish().unwrap_err().to_string()));
    let mut b = NetlistBuilder::new("top");
    assert!(!b.check_width(evil, usize::MAX));
    assert!(is_clean(&b.finish().unwrap_err().to_string()));
    let mut b = NetlistBuilder::new("top");
    assert!(!b.check_eq(evil, 1, 2));
    let shown = b.finish().unwrap_err().to_string();
    assert!(is_clean(&shown) && shown.contains("expected width 1, got 2"));
    // labels are clipped to 64 characters when stored
    let mut b = NetlistBuilder::new("top");
    b.check_eq(&"x".repeat(1000), 1, 2);
    assert!(b.finish().unwrap_err().to_string().len() < 120);
}

#[test]
fn low1_output_bus_checks_the_name_before_the_width() {
    // a valid name with a bad width is still a width error
    let mut b = NetlistBuilder::new("top");
    b.output_bus("y", &Vec::new());
    assert_eq!(b.error(), Some(&BuildError::ZeroWidth("y".to_string())));
    // a bad name with a good width is a name error
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 1);
    b.output_bus("bad name", &a);
    assert!(matches!(b.error(), Some(BuildError::InvalidName(_))));
}

#[test]
fn low1_width_mismatch_labels_name_the_port() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        m.input("d", 4);
    });
    let x = b.input("x", 3);
    let _ = b.instance("u", "m", &[("d", &x)]);
    assert_eq!(
        b.error(),
        Some(&BuildError::WidthMismatch {
            what: "instance u port d".to_string(),
            expected: 4,
            got: 3
        })
    );
    let mut b = NetlistBuilder::new("top");
    let x = b.input("x", 3);
    b.output("y", 4);
    b.drive_output("y", &x);
    assert_eq!(
        b.error(),
        Some(&BuildError::WidthMismatch {
            what: "output y".to_string(),
            expected: 4,
            got: 3
        })
    );
}

// ------------------------------------------------------------------- LOW 2

#[test]
fn low2_signals_of_other_builders_stay_foreign() {
    // (The counter itself is unit-tested in src/builder.rs: it is 64 bits
    // wide and refuses instead of wrapping.)  Many builders later, an old
    // handle is still foreign.
    let mut first = NetlistBuilder::new("first");
    let old = first.input_bit("a");
    for _ in 0..10_000 {
        let mut b = NetlistBuilder::new("t");
        let _ = b.input_bit("a");
    }
    let mut b = NetlistBuilder::new("t");
    let _ = b.input_bit("a");
    let _ = b.not(old);
    assert_eq!(b.error(), Some(&BuildError::ForeignSignal));
}

// -------------------------------------------------------------------- INFO

#[test]
fn info_max_modules_counts_the_top() {
    // 4 modules in all: the top and three children.
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_modules = 4));
    for i in 0..3 {
        b.define_module(&format!("m{i}"), |_| {});
    }
    assert!(b.is_ok());
    b.define_module("m3", |_| {
        panic!("the closure of a refused module never runs")
    });
    assert_eq!(b.error(), Some(&BuildError::TooManyModules { limit: 4 }));

    // modules still being defined count as well
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_modules = 3));
    b.define_module("a", |a| {
        a.define_module("b", |b| {
            b.define_module("c", |_| panic!("never runs"));
            assert_eq!(b.error(), Some(&BuildError::TooManyModules { limit: 3 }));
        });
    });
    assert_eq!(b.error(), Some(&BuildError::TooManyModules { limit: 3 }));

    // exactly at the limit, finish() agrees with the format
    let mut b = NetlistBuilder::with_limits("top", with(|l| l.max_modules = 3));
    b.define_module("a", |a| a.define_module("b", |_| {}));
    assert_eq!(b.finish().expect("3 modules").modules.len(), 3);
}

#[test]
fn info_the_default_module_limit_is_never_reported_as_invalid() {
    let mut b = NetlistBuilder::new("top");
    for i in 0..4095 {
        b.define_module(&format!("m{i}"), |_| {});
    }
    assert!(b.is_ok());
    b.define_module("one_too_many", |_| {});
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooManyModules { limit: 4096 }
    );
}

#[test]
fn info_a_panicking_closure_poisons_the_builder() {
    let mut b = NetlistBuilder::new("top");
    chain(&mut b, "first", 3);
    let stored = b.usage().stored_bytes;
    let caught = catch_unwind(AssertUnwindSafe(|| {
        b.define_module("boom", |m| {
            let _ = m.wires("w", 8);
            panic!("closure failed");
        });
    }));
    assert!(caught.is_err());
    // The parent knows: it is poisoned, not silently emptied.
    assert_eq!(b.error(), Some(&BuildError::Poisoned));
    assert!(!b.is_ok());
    // What was defined before is still there, and the ledger was not reset.
    assert!(b.has_module("first") && !b.has_module("boom"));
    assert!(b.usage().stored_bytes >= stored);
    // Every later call is inert.
    assert!(b.input("a", 1).is_empty());
    assert_eq!(b.wire("w"), b.placeholder());
    b.define_module("later", |_| panic!("an inert builder never runs a closure"));
    let x = Vec::new();
    assert!(b.instance("u", "first", &[("a", &x)]).get("y").is_none());
    assert_eq!(b.finish().unwrap_err(), BuildError::Poisoned);
}

#[test]
fn info_a_panic_two_levels_down_poisons_every_level() {
    let mut b = NetlistBuilder::new("top");
    let caught = catch_unwind(AssertUnwindSafe(|| {
        b.define_module("outer", |o| {
            o.define_module("inner", |_| panic!("deep"));
        });
    }));
    assert!(caught.is_err());
    assert_eq!(b.finish().unwrap_err(), BuildError::Poisoned);

    // caught INSIDE the outer closure: the outer module is poisoned, and
    // that error travels up like any other child error
    let mut b = NetlistBuilder::new("top");
    b.define_module("outer", |o| {
        let caught = catch_unwind(AssertUnwindSafe(|| {
            o.define_module("inner", |_| panic!("deep"));
        }));
        assert!(caught.is_err());
        assert_eq!(o.error(), Some(&BuildError::Poisoned));
    });
    assert_eq!(b.finish().unwrap_err(), BuildError::Poisoned);
}

// --------------------------------------------- storage ledger: fine print

#[test]
fn renaming_a_wire_to_a_long_output_name_is_charged_at_finish() {
    // A pin is charged for the name of the net it is on.  finish() renames
    // a wire that feeds an output to the output's name; if that name is
    // longer, every pin on the wire grows.  Build once to learn the ledger,
    // then again with exactly that much: the growth must be refused.
    let build = |limits: Limits, out: &str| {
        let mut b = NetlistBuilder::with_limits("top", limits);
        let a = b.input_bit("a");
        let w = b.not(a);
        for _ in 0..50 {
            let _ = b.not(w);
        }
        b.define_module("sink", |m| {
            m.input("d", 1);
        });
        let _ = b.instance("u", "sink", &[("d", &vec![w])]);
        b.output_sig(out, w);
        b
    };
    let long = "o".repeat(100);
    let stored = build(Limits::DEFAULT, &long).usage().stored_bytes as usize;
    let exact = with(|l| l.max_stored_bytes = stored);
    let b = build(exact, &long);
    assert!(b.is_ok(), "building fits exactly");
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooMuchStorage { limit: stored },
        "51 cell pins and one instance pin grew by 96 bytes each"
    );
    // 52 pins x (r16(100) - r16(5)) more is enough
    let room = with(|l| l.max_stored_bytes = stored + 52 * 96);
    assert!(build(room, &long).finish().is_ok());
    let tight = with(|l| l.max_stored_bytes = stored + 52 * 96 - 1);
    assert!(build(tight, &long).finish().is_err());
    // a short output name grows nothing
    let stored = build(Limits::DEFAULT, "y").usage().stored_bytes as usize;
    let exact = with(|l| l.max_stored_bytes = stored);
    assert!(build(exact, "y").finish().is_ok());
}

#[test]
fn gather_nets_and_buffers_are_charged_when_the_instance_is_made() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("sink", |m| {
        m.input("d", 8);
    });
    let a = b.input("a", 8);
    let one_net = b.usage();
    let _ = b.instance("u0", "sink", &[("d", &a)]);
    let plain = b.usage();
    let spread = b.not_bus(&a); // eight one-bit nets
    let before = b.usage();
    let _ = b.instance("u1", "sink", &[("d", &spread)]);
    let after = b.usage();
    // no gather: one flat cell, no net bits
    assert_eq!(plain.flat_cells - one_net.flat_cells, 1);
    assert_eq!(plain.flat_bits, one_net.flat_bits);
    // gather: 8 BUFs and an 8-bit net on top
    assert_eq!(after.flat_cells - before.flat_cells, 1 + 8);
    assert_eq!(after.flat_bits - before.flat_bits, 8);
    assert_eq!(after.total_bits - before.total_bits, 8);
    assert!(
        after.stored_bytes - before.stored_bytes
            > plain.stored_bytes - one_net.stored_bytes + 8 * 500
    );
    let nl = b.finish().expect("gathered");
    let r = replay(&nl);
    assert_eq!(r.cells, after.flat_cells as u64);
}

#[test]
fn usage_reports_every_ledger() {
    let mut b = NetlistBuilder::new("top");
    let u = b.usage();
    assert_eq!(
        (u.flat_cells, u.flat_bits, u.flat_work, u.flat_bytes),
        (0, 0, 0, 0)
    );
    assert_eq!((u.flat_depth, u.total_bits), (1, 0));
    let a = b.input_bit("a");
    let y = b.and(a, a);
    b.output_sig("y", y);
    let u = b.usage();
    // one AND2 (3 pins: 1 + 2 * 3 steps) and one potential output BUF
    assert_eq!(u.flat_cells, 2);
    assert_eq!(u.flat_work, 7 + 5);
    assert_eq!(u.flat_bytes, 272 + 3 * 224);
    assert_eq!((u.flat_bits, u.total_bits), (3, 3));
    assert_eq!(format!("{u:?}").matches("flat_").count(), 5);
    assert_eq!(u, u.clone());
}

// ------------------------------------------------------------------ replay
//
// A re-implementation of the ACCOUNTING of `Netlist::flatten()`
// (gate-netlist-format/src/flatten.rs): no netlist is produced, only the
// counters the format checks against its limits.  It walks the real
// hierarchy with real name sets, so unlike the builder's ledger it sees
// name collisions.  Two things tie it to the real `flatten()`: the number of
// cells and net bits it predicts are compared with the flattened netlist,
// and `tests/hostile_release.rs` checks the byte limit at the format's own
// boundary.

#[derive(Debug, Default)]
struct Replay {
    cells: u64,
    user_instances: u64,
    bits: u64,
    work: u64,
    depth: usize,
    bytes: u64,
    peak: u64,
    clashes: u64,
    /// modules reached from the top (the top included)
    reached: HashSet<String>,
}

fn r16(n: usize) -> u64 {
    (n as u64).div_ceil(16) * 16
}

#[derive(Default)]
struct Names {
    used: HashSet<String>,
    next: HashMap<String, u32>,
}

impl Names {
    fn unique(&mut self, wanted: String, r: &mut Replay) -> String {
        if self.used.insert(wanted.clone()) {
            return wanted;
        }
        r.clashes += 1;
        if !self.next.contains_key(&wanted) {
            r.charge(48 + r16(wanted.len()));
        }
        let counter = self.next.entry(wanted.clone()).or_insert(1);
        loop {
            let cand = format!("{wanted}_{counter}");
            *counter += 1;
            if self.used.insert(cand.clone()) {
                return cand;
            }
        }
    }
}

impl Replay {
    fn charge(&mut self, n: u64) {
        self.bytes += n;
        self.peak = self.peak.max(self.bytes);
    }
}

struct Walk<'a> {
    nl: &'a Netlist,
    nets: Names,
    insts: Names,
    r: Replay,
    level: usize,
}

/// local net name -> flat net name of each bit
type Scope = HashMap<String, Vec<String>>;

impl Walk<'_> {
    fn fresh_net(&mut self, name: String, width: u32, frame: &mut u64) -> Vec<String> {
        self.r.bits += u64::from(width);
        self.r.work += u64::from(width);
        self.r.charge(128 + 48 + 2 * r16(name.len()));
        let scope = 64 + r16(name.len()) + 24 * u64::from(width);
        self.r.charge(scope);
        *frame += scope;
        let name = self.nets.unique(name, &mut self.r);
        vec![name; width as usize]
    }

    fn expand(&mut self, module: &Module, prefix: &str, scope: &Scope) {
        for inst in &module.instances {
            self.r.cells += 1;
            self.r.work += 1 + inst.connections.len() as u64;
            let mut pins: Vec<&String> = inst.connections.keys().collect();
            pins.sort();
            let mut resolved: HashMap<&str, Vec<String>> = HashMap::new();
            let mut held = 0u64;
            for pin in pins {
                let slice = &inst.connections[pin];
                self.r.work += slice.bits.len() as u64;
                held += 24 * slice.bits.len() as u64;
                self.r.charge(24 * slice.bits.len() as u64);
                let bits = &scope[&slice.net];
                resolved.insert(
                    pin.as_str(),
                    slice
                        .bits
                        .iter()
                        .map(|&b| bits[b as usize].clone())
                        .collect(),
                );
            }
            let child = if BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) {
                None
            } else {
                self.nl.modules.get(&inst.cell_type)
            };
            if let Some(child) = child {
                self.r.user_instances += 1;
                self.r.reached.insert(inst.cell_type.clone());
                let child_prefix = format!("{prefix}{}_", inst.name);
                self.r.charge(child_prefix.len() as u64);
                let mut frame = held;
                let mut child_scope: Scope = HashMap::new();
                for port in &child.ports {
                    self.r.work += u64::from(port.width);
                    let bits = match resolved.remove(port.name.as_str()) {
                        Some(b) => b,
                        None => self.fresh_net(
                            format!("{child_prefix}{}", port.name),
                            port.width,
                            &mut frame,
                        ),
                    };
                    let entry = 64 + r16(port.name.len());
                    self.r.charge(entry);
                    frame += entry;
                    child_scope.entry(port.name.clone()).or_insert(bits);
                }
                for net in &child.nets {
                    self.r.work += 1;
                    if child_scope.contains_key(&net.name) {
                        continue;
                    }
                    let bits = self.fresh_net(
                        format!("{child_prefix}{}", net.name),
                        net.width,
                        &mut frame,
                    );
                    child_scope.insert(net.name.clone(), bits);
                }
                self.level += 1;
                self.r.depth = self.r.depth.max(self.level);
                self.expand(child, &child_prefix, &child_scope);
                self.level -= 1;
                self.r.bytes -= frame;
            } else {
                let full = prefix.len() + inst.name.len();
                let mut copy = 192 + r16(full);
                if !prefix.is_empty() {
                    copy += 48 + r16(full);
                }
                for (k, c) in &inst.connections {
                    let flat_net = resolved[k.as_str()][0].len();
                    copy += 176 + r16(k.len()) + r16(flat_net) + r16(4 * c.bits.len());
                }
                self.r.charge(copy);
                if !prefix.is_empty() {
                    self.insts
                        .unique(format!("{prefix}{}", inst.name), &mut self.r);
                }
                self.r.bytes -= held;
            }
        }
    }
}

fn replay(nl: &Netlist) -> Replay {
    let top = &nl.modules[&nl.top];
    let mut w = Walk {
        nl,
        nets: Names::default(),
        insts: Names::default(),
        r: Replay::default(),
        level: 1,
    };
    w.r.depth = 1;
    w.r.reached.insert(nl.top.clone());
    w.r.bits = top.nets.iter().map(|n| u64::from(n.width)).sum();
    let mut scope: Scope = HashMap::new();
    let named = top
        .ports
        .iter()
        .map(|p| (&p.name, p.width))
        .chain(top.nets.iter().map(|n| (&n.name, n.width)));
    for (name, width) in named {
        w.r.charge(64 + r16(name.len()) + 24 * u64::from(width));
        w.nets.used.insert(name.clone());
        scope.insert(name.clone(), vec![name.clone(); width as usize]);
    }
    for p in &top.ports {
        w.r.charge(48 + r16(p.name.len()));
    }
    for n in &top.nets {
        w.r.charge(128 + 48 + 2 * r16(n.name.len()));
    }
    for i in &top.instances {
        w.r.charge(48 + r16(i.name.len()));
        w.insts.used.insert(i.name.clone());
    }
    w.expand(top, "", &scope);
    w.r
}

/// The exact flat bytes the builder computes for the design `build` makes:
/// the smallest `max_flat_bytes` that `finish()` does not refuse for bytes.
fn ledger_bytes(build: &dyn Fn(Limits) -> NetlistBuilder) -> u64 {
    let refused = |limit: usize| {
        matches!(
            build(with(|l| l.max_flat_bytes = limit)).finish(),
            Err(BuildError::TooManyFlatBytes { .. })
        )
    };
    let (mut lo, mut hi) = (0usize, MAX_FLAT_BYTES as usize);
    assert!(refused(lo) && !refused(hi));
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if refused(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi as u64
}

/// Names that provoke collisions once flattened (`u` + `u_w_0` is
/// `u_u_w_0`, and so is `u_u` + `w_0`).
const HINTS: &[&str] = &["w", "u_w", "y", "u", "q_0", "x_u"];
const INSTS: &[&str] = &["u", "u_u", "x", "x_u", "i", "y"];

/// A random module body: input ports of the given widths, cells, wires,
/// instances of earlier modules (some fed from several nets, so gathered),
/// outputs fed by inputs, wires and instance outputs (so renamed or
/// buffered).
fn random_body(
    m: &mut NetlistBuilder,
    rng: &mut Rng,
    widths: &[usize],
    modules: &[(String, Vec<usize>)],
) {
    let mut pool: Vec<Sig> = Vec::new();
    let mut buses: Vec<Bus> = Vec::new();
    for (p, &w) in widths.iter().enumerate() {
        let bus = m.input(&format!("i{p}"), w);
        pool.extend(&bus);
        buses.push(bus);
    }
    if pool.is_empty() {
        return; // the builder already failed (tight limits): nothing to wire
    }
    for _ in 0..rng.below(8) {
        let a = pool[rng.below(pool.len() as u64) as usize];
        let c = pool[rng.below(pool.len() as u64) as usize];
        let hint = HINTS[rng.below(HINTS.len() as u64) as usize];
        let s = match rng.below(4) {
            0 => m.and(a, c),
            1 => m.mux(a, c, a),
            2 => {
                let w = m.wire(hint);
                m.cell_into("NOT", &[a], w);
                w
            }
            _ => m.wire(hint),
        };
        pool.push(s);
    }
    for _ in 0..rng.below(5) {
        if modules.is_empty() {
            break;
        }
        let (name, widths) = &modules[rng.below(modules.len() as u64) as usize];
        let ins: Vec<Bus> = widths
            .iter()
            .map(|&w| {
                let whole = buses.iter().find(|b| b.len() == w);
                match whole {
                    Some(b) if rng.below(2) == 0 => b.clone(),
                    _ => (0..w)
                        .map(|_| pool[rng.below(pool.len() as u64) as usize])
                        .collect(),
                }
            })
            .collect();
        let names: Vec<String> = (0..widths.len()).map(|p| format!("i{p}")).collect();
        let conns: Vec<(&str, &Bus)> = names.iter().map(String::as_str).zip(&ins).collect();
        let inst = INSTS[rng.below(INSTS.len() as u64) as usize];
        let o = m.instance(inst, name, &conns);
        if let Some(y) = o.get("o0") {
            pool.extend(y);
            buses.push(y.clone());
        }
    }
    for p in 0..1 + rng.below(2) {
        let bus = match rng.below(3) {
            0 => buses[rng.below(buses.len() as u64) as usize].clone(),
            _ => (0..1 + rng.below(3))
                .map(|_| pool[rng.below(pool.len() as u64) as usize])
                .collect(),
        };
        m.output_bus(&format!("o{p}"), &bus);
    }
}

fn random_widths(rng: &mut Rng) -> Vec<usize> {
    (0..1 + rng.below(3))
        .map(|_| 1 + rng.below(4) as usize)
        .collect()
}

/// A random hierarchical design, the same for the same seed: up to five
/// modules, each free to instantiate the ones before it, and a top.
fn random_design(seed: u64, limits: Limits) -> NetlistBuilder {
    let mut rng = Rng::new(seed);
    let mut b = NetlistBuilder::with_limits("top", limits);
    let mut modules: Vec<(String, Vec<usize>)> = Vec::new();
    for k in 0..rng.below(6) {
        let name = format!("m{k}");
        let widths = random_widths(&mut rng);
        b.define_module(&name, |m| random_body(m, &mut rng, &widths, &modules));
        modules.push((name, widths));
    }
    let widths = random_widths(&mut rng);
    random_body(&mut b, &mut rng, &widths, &modules);
    b
}

#[test]
fn replay_matches_the_builders_ledgers_on_random_designs() {
    let mut accepted = 0;
    let mut hierarchical = 0;
    let mut flat = 0;
    let mut with_clashes = 0;
    let mut worst_slack = 0;
    for seed in 0..1500u64 {
        let b = random_design(seed, Limits::DEFAULT);
        let usage = b.usage();
        let Ok(nl) = b.finish() else {
            continue; // e.g. an output driven twice, a cycle: not this test
        };
        accepted += 1;
        let r = replay(&nl);
        let flattened = nl.flatten().expect("finish() promised");
        // 1. the replay agrees with the real flatten() on what it can see
        let flat_top = &flattened.modules[&flattened.top];
        assert_eq!(
            flat_top.instances.len() as u64,
            r.cells - r.user_instances,
            "seed {seed}: cells"
        );
        let flat_bits: u64 = flat_top.nets.iter().map(|n| u64::from(n.width)).sum();
        assert_eq!(flat_bits, r.bits, "seed {seed}: net bits");
        // 2. the builder's running figures never under-state flatten()
        assert!(usage.flat_cells as u64 >= r.cells, "seed {seed}: cells");
        assert!(usage.flat_bits as u64 >= r.bits, "seed {seed}: bits");
        assert!(usage.flat_work >= r.work, "seed {seed}: work");
        assert_eq!(usage.flat_depth, r.depth, "seed {seed}: depth");
        // ... and the running byte figure is a lower bound
        assert!(usage.flat_bytes <= r.peak, "seed {seed}: bytes lower bound");
        // 3. the exact byte figure of finish().  (Every module must also
        //    fit the flat limit on its own, so the comparison is made on
        //    designs whose modules are all instantiated; an unused module
        //    bigger than the top would be what the search finds.)
        if r.reached.len() != nl.modules.len() {
            continue;
        }
        let exact = ledger_bytes(&|l| random_design(seed, l));
        if r.user_instances == 0 {
            // flat: equal, up to the bits one cell holds for a moment
            flat += 1;
            assert!(
                exact >= r.peak && exact - r.peak <= 24 * 5,
                "seed {seed}: flat design, ledger {exact} vs flatten {}",
                r.peak
            );
        } else if r.clashes == 0 {
            // never under: names under a prefix are rounded up by 15 bytes
            // instead of to the next 16, and the deepest scope is assumed
            // to be open at the very end
            hierarchical += 1;
            assert!(
                exact >= r.peak,
                "seed {seed}: ledger {exact} under-states flatten {}",
                r.peak
            );
            assert!(
                exact <= r.peak + r.peak / 4,
                "seed {seed}: ledger {exact} far above flatten {}",
                r.peak
            );
            worst_slack = worst_slack.max((exact - r.peak) * 1000 / r.peak);
        } else {
            // colliding names: the format charges more than the ledger
            // models, by at most the collision charges
            with_clashes += 1;
            assert!(
                exact + r.clashes * (48 + 256 + 16 * 64) >= r.peak,
                "seed {seed}: ledger {exact}, flatten {}, {} clashes",
                r.peak,
                r.clashes
            );
        }
    }
    // the ledger over-states a clash-free hierarchical design by a few
    // percent at most (printed with --nocapture)
    println!(
        "worst over-statement: {}.{}%",
        worst_slack / 10,
        worst_slack % 10
    );
    assert!(worst_slack <= 150, "{worst_slack} per mille");
    assert!(accepted >= 100, "{accepted} designs accepted");
    assert!(
        flat >= 10 && hierarchical >= 50,
        "{flat} flat, {hierarchical} hier"
    );
    assert!(
        with_clashes >= 5,
        "{with_clashes} designs with colliding names"
    );
}

// -------------------------------------------------- finish Ok => flatten Ok

/// What one generated design looks like.
struct Shape {
    /// modules in the chain below the top (each instantiates the previous)
    levels: usize,
    /// instances of the previous module in each level
    fanout: usize,
    /// cells and undriven wires in the leaf
    leaf_cells: usize,
    leaf_wires: usize,
    /// width of the leaf's data port
    port: usize,
    /// unused sibling modules
    siblings: usize,
    /// instance name used at every level
    inst: &'static str,
    /// does data come back out (`q`), or is every module a sink?
    outputs: bool,
}

fn shaped(s: &Shape, limits: Limits) -> NetlistBuilder {
    let mut b = NetlistBuilder::with_limits("top", limits);
    for k in 0..s.siblings {
        b.define_module(&format!("s{k}"), |m| {
            let a = m.input_bit("a");
            let y = m.not(a);
            m.output_sig("y", y);
        });
    }
    b.define_module("l0", |m| {
        let d = m.input("d", s.port);
        let mut x = d[0];
        for _ in 0..s.leaf_cells {
            x = m.not(x);
        }
        let mut left = s.leaf_wires;
        while left > 0 {
            let w = left.min(1024);
            let _ = m.wires("w", w);
            left -= w;
        }
        if s.outputs {
            let q: Bus = d.iter().map(|_| x).collect();
            m.output_bus("q", &q);
        }
    });
    for i in 1..s.levels {
        let prev = format!("l{}", i - 1);
        b.define_module(&format!("l{i}"), |m| {
            let d = m.input("d", s.port);
            let mut q = d.clone();
            for _ in 0..s.fanout {
                let o = m.instance(s.inst, &prev, &[("d", &q)]);
                if s.outputs {
                    q = m.out_bus(&o, "q");
                }
            }
            if s.outputs {
                m.output_bus("q", &q);
            }
        });
    }
    let d = b.input("d", s.port);
    let mut q = d.clone();
    for _ in 0..s.fanout {
        let o = b.instance(s.inst, &format!("l{}", s.levels - 1), &[("d", &q)]);
        if s.outputs {
            q = b.out_bus(&o, "q");
        }
    }
    if s.outputs {
        b.output_bus("q", &q);
    }
    b
}

#[test]
fn finish_ok_implies_flatten_ok_on_generated_hierarchies() {
    // Deep chains, wide leaves, multi-instance fan-out, many modules, in
    // random combination, against the default limits and against tight
    // ones (so that every ledger gets to refuse something).
    let tight = with(|l| {
        l.max_cells = 3_000;
        l.max_nets = 6_000;
        l.max_flat_bytes = 3 << 20;
        l.max_stored_bytes = 3 << 20;
    });
    let mut rng = Rng::new(0x5eed_0003);
    let mut ok = 0;
    let mut refusals: HashMap<&'static str, usize> = HashMap::new();
    for case in 0..500 {
        let mut s = Shape {
            levels: [1, 1, 2, 3, 4, 5, 9, 20, 62, 63, 64, 70][rng.below(12) as usize],
            fanout: [1, 1, 1, 2, 2, 3, 7][rng.below(7) as usize],
            leaf_cells: [0, 1, 3, 20, 300][rng.below(5) as usize],
            leaf_wires: [0, 0, 5, 200, 5_000][rng.below(5) as usize],
            port: [1, 1, 2, 8, 64, 1024, 4096][rng.below(7) as usize],
            siblings: [0, 0, 3, 40, 400][rng.below(5) as usize],
            inst: INSTS[rng.below(INSTS.len() as u64) as usize],
            outputs: rng.below(2) == 0,
        };
        if case == 1 {
            // one shape picked by hand, because random draws rarely find
            // it: 2800 sinks binding 4096 bits each is 23 million flatten
            // steps with only 2800 flat cells and no net bits
            (s.levels, s.fanout, s.leaf_cells, s.leaf_wires) = (4, 7, 0, 0);
            (s.port, s.siblings, s.outputs) = (4096, 0, false);
        }
        // keep the debug-build flatten() of accepted designs small
        let limits = if case % 4 == 0 {
            with(|l| l.max_cells = 20_000)
        } else {
            tight
        };
        match shaped(&s, limits).finish() {
            Ok(nl) => {
                ok += 1;
                assert!(nl.validate().ok(), "case {case}");
                let flat = nl.flatten();
                assert!(flat.is_ok(), "case {case}: {:?}", flat.err());
            }
            Err(e) => {
                let kind = match e {
                    BuildError::TooManyCells { .. } => "cells",
                    BuildError::TooManyNets { .. } => "nets",
                    BuildError::TooMuchFlatWork { .. } => "work",
                    BuildError::TooManyFlatBytes { .. } => "flat bytes",
                    BuildError::TooMuchStorage { .. } => "storage",
                    BuildError::HierarchyTooDeep { .. } => "depth",
                    other => panic!("case {case}: untyped refusal {other:?}"),
                };
                *refusals.entry(kind).or_default() += 1;
            }
        }
    }
    assert!(ok >= 60, "{ok} accepted, {refusals:?}");
    for kind in ["cells", "nets", "work", "flat bytes", "storage", "depth"] {
        assert!(
            refusals.contains_key(kind),
            "no {kind} refusal: {refusals:?}"
        );
    }
}

#[test]
fn finish_ok_implies_flatten_ok_on_random_designs() {
    // The random designs of the replay test, under limits small enough that
    // many are refused: whatever is accepted flattens.
    let mut ok = 0;
    for seed in 1000..1600u64 {
        let l = with(|l| {
            l.max_cells = 40 + (seed % 7) as usize * 30;
            l.max_flat_bytes = 30_000 + (seed % 11) as usize * 20_000;
            l.max_stored_bytes = 40_000 + (seed % 13) as usize * 20_000;
        });
        if let Ok(nl) = random_design(seed, l).finish() {
            ok += 1;
            assert!(nl.validate().ok() && nl.flatten().is_ok(), "seed {seed}");
        }
    }
    assert!(ok >= 50, "{ok}");
}
