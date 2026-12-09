//! Regression tests for the security review of round 2.  Each test is a
//! scaled-down version of a reviewer proof-of-concept (the full-size runs are
//! in `hostile_release.rs`, release builds only) and asserts what the README
//! weakness-matrix row claims.
//!
//! Findings: HIGH-1 uncharged cells (finish BUFs, instances), HIGH-2
//! uncharged instance output bits, HIGH-3 no bit cap across modules,
//! MEDIUM-4 quadratic port matching, MEDIUM-5 aliasing foreign signals and
//! the placeholder, MEDIUM-6 silent module overwrite, MEDIUM-7 built-in name
//! shadowing, L1 composed name length, L2 clamps, L3 replaced child builder,
//! INFO fail-closed `finish()`.

use gate_netlist_format::{
    MAX_FLAT_BITS, MAX_FLAT_BYTES, MAX_FLAT_CELLS, MAX_FLAT_WORK, MAX_HIER_DEPTH, MAX_MODULES,
    MAX_NAME_LEN, MAX_WIDTH,
};
use hnl_builder::{BuildError, Bus, Limits, NetlistBuilder, Sig};

fn lim(max_cells: usize) -> Limits {
    Limits {
        max_cells,
        ..Limits::DEFAULT
    }
}

fn top_cells(nl: &gate_netlist_format::Netlist) -> usize {
    nl.modules[&nl.top].instances.len()
}

// ---------------------------------------------------------------- HIGH-1

#[test]
fn high1_output_bufs_are_charged() {
    // p1_outbufs: one input fanned out to many outputs costs one BUF each.
    let mut b = NetlistBuilder::with_limits("top", lim(500));
    let a = b.input("a", 1);
    for i in 0..1000 {
        b.output_bus(&format!("o{i}"), &a);
    }
    assert!(matches!(
        b.finish(),
        Err(BuildError::TooManyCells { limit: 500 })
    ));
}

#[test]
fn high1_output_bufs_within_budget_are_exact() {
    let mut b = NetlistBuilder::with_limits("top", lim(500));
    let a = b.input("a", 1);
    for i in 0..400 {
        b.output_bus(&format!("o{i}"), &a);
    }
    let nl = b.finish().expect("within budget");
    assert_eq!(top_cells(&nl), 400);
    assert!(nl.validate().ok());
}

#[test]
fn high1_gather_bufs_are_charged() {
    // p8_gather: instances fed by 1-bit nets need one BUF per bit.
    let mut b = NetlistBuilder::with_limits("top", lim(1000));
    b.define_module("sink", |m| {
        let _ = m.input("d", 64);
    });
    let src = b.wires("w", 64);
    let mut made = 0;
    for i in 0..300 {
        let _ = b.instance(&format!("u{i}"), "sink", &[("d", &src)]);
        if !b.is_ok() {
            break;
        }
        made += 1;
    }
    // 65 cells per instance (64 gather BUFs + the instance): 15 fit in 1000.
    assert_eq!(made, 15);
    assert!(matches!(b.finish(), Err(BuildError::TooManyCells { .. })));
}

#[test]
fn high1_gather_within_budget_matches_the_charge() {
    let mut b = NetlistBuilder::with_limits("top", lim(1000));
    b.define_module("sink", |m| {
        let _ = m.input("d", 8);
    });
    let a = b.input("a", 8);
    let src = b.not_bus(&a);
    for i in 0..10 {
        let _ = b.instance(&format!("u{i}"), "sink", &[("d", &src)]);
    }
    let nl = b.finish().expect("fits");
    // 8 NOT cells + 10 instances + 10 * 8 gather BUFs.
    assert_eq!(top_cells(&nl), 98);
}

#[test]
fn high1_hierarchy_doubling_is_refused() {
    // p2_hier: 30 levels of "two instances of the child".
    let mut b = NetlistBuilder::new("top");
    b.define_module("m0", |m| {
        let a = m.input("a", 1);
        m.output_bus("y0", &a);
        m.output_bus("y1", &a);
    });
    let mut refused_at = None;
    for i in 1..=30usize {
        let prev = format!("m{}", i - 1);
        b.define_module(&format!("m{i}"), |m| {
            let a = m.input("a", 1);
            let o1 = m.instance("u1", &prev, &[("a", &a)]);
            let o2 = m.instance("u2", &prev, &[("a", &a)]);
            let y0 = m.out_bus(&o1, "y0");
            let y1 = m.out_bus(&o2, "y1");
            m.output_bus("y0", &y0);
            m.output_bus("y1", &y1);
        });
        if !b.is_ok() && refused_at.is_none() {
            refused_at = Some(i);
        }
    }
    // 2^k grows past 100 000 cells at k = 17; refused long before 2^31.
    let at = refused_at.expect("doubling must be refused");
    assert!(at <= 18, "refused too late: level {at}");
    assert!(matches!(
        b.finish(),
        Err(BuildError::TooManyCells { limit }) if limit == MAX_FLAT_CELLS as usize
    ));
}

#[test]
fn high1_empty_instances_are_charged() {
    // p10_misc: millions of instances of a cell-less module.
    let mut b = NetlistBuilder::new("top");
    b.define_module("e", |_| {});
    let mut made = 0usize;
    for _ in 0..(MAX_FLAT_CELLS as usize + 5) {
        let _ = b.instance("u", "e", &[]);
        if !b.is_ok() {
            break;
        }
        made += 1;
    }
    assert_eq!(made, MAX_FLAT_CELLS as usize);
    assert!(matches!(b.finish(), Err(BuildError::TooManyCells { .. })));
}

#[test]
fn high1_stored_flat_includes_finish_bufs() {
    // A child whose only cells are output BUFs still counts them when it is
    // instantiated: its 2 BUFs are 2 cells in the parent budget (limit 3: one fits, two do not).
    let mut b = NetlistBuilder::with_limits("top", lim(3));
    b.define_module("fan", |m| {
        let a = m.input("a", 1);
        m.output_bus("y0", &a);
        m.output_bus("y1", &a);
    });
    let a = b.input("a", 1);
    let _ = b.instance("u1", "fan", &[("a", &a)]);
    assert!(b.is_ok());
    let _ = b.instance("u2", "fan", &[("a", &a)]);
    assert!(matches!(b.error(), Some(BuildError::TooManyCells { .. })));
}

// ---------------------------------------------------------------- HIGH-2

#[test]
fn high2_instance_output_bits_are_charged() {
    // p3_instout: a 4096-bit output instantiated many times.
    let mut b = NetlistBuilder::new("top");
    b.define_module("e", |m| m.output("o", 4096));
    let mut made = 0usize;
    for i in 0..1000 {
        let _ = b.instance(&format!("u{i}"), "e", &[]);
        if !b.is_ok() {
            break;
        }
        made += 1;
    }
    // The default budget is 250 000 bits: 250 000 / 4096 = 61 instances fit.
    assert_eq!(made, Limits::DEFAULT.max_nets / 4096);
    assert_eq!(made, 61);
    assert!(matches!(b.finish(), Err(BuildError::TooManyNets { .. })));
}

#[test]
fn high2_max_nets_counts_bits_not_nets() {
    let l = Limits {
        max_nets: 100,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("t", l);
    let _ = b.input("a", 64);
    let _ = b.input("b", 36);
    assert!(b.is_ok());
    let _ = b.input("c", 1);
    assert!(matches!(
        b.error(),
        Some(BuildError::TooManyNets { limit: 100 })
    ));
}

// ---------------------------------------------------------------- HIGH-3

#[test]
fn high3_total_bits_are_capped_across_modules() {
    // p6_nets: each child alone is under its per-module cap.
    let mut b = NetlistBuilder::new("top");
    let mut defined = 0usize;
    for k in 0..20 {
        b.define_module(&format!("m{k}"), |m| {
            for p in 0..60 {
                m.output(&format!("o{p}"), 4096);
            }
        });
        if !b.is_ok() {
            break;
        }
        defined += 1;
    }
    assert_eq!(
        defined, 16,
        "16 x 245 760 bits fit in 4 000 000; the 17th does not"
    );
    assert!(matches!(
        b.finish(),
        Err(BuildError::TooManyTotalBits { .. })
    ));
}

#[test]
fn high3_module_count_is_clamped_to_the_format_limit() {
    let l = Limits {
        max_modules: usize::MAX,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("top", l);
    for k in 0..=MAX_MODULES {
        b.define_module(&format!("m{k}"), |_| {});
        if !b.is_ok() {
            break;
        }
    }
    assert!(matches!(
        b.error(),
        Some(BuildError::TooManyModules { limit }) if *limit == MAX_MODULES
    ));
}

// -------------------------------------------------------------- MEDIUM-4

#[test]
fn medium4_many_ports_instance_is_correct_and_counted() {
    let k = 5_000;
    let mut b = NetlistBuilder::new("top");
    b.define_module("wide", |m| {
        for p in 0..k {
            m.input(&format!("i{p}"), 1);
        }
    });
    let x = b.input("x", 1);
    let names: Vec<String> = (0..k).map(|p| format!("i{p}")).collect();
    let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
    let _ = b.instance("u", "wide", &conns);
    let nl = b.finish().expect("builds");
    assert_eq!(top_cells(&nl), 1);
}

#[test]
fn medium4_surplus_connections_are_refused_before_any_matching() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("one", |m| {
        m.input("i", 1);
    });
    let x = b.input("x", 1);
    let names: Vec<String> = (0..50_000).map(|p| format!("i{p}")).collect();
    let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
    let _ = b.instance("u", "one", &conns);
    assert!(matches!(b.error(), Some(BuildError::NoSuchInput { .. })));
}

#[test]
fn medium4_duplicate_connection_is_refused() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        m.input("i", 1);
        m.input("j", 1);
    });
    let x = b.input("x", 1);
    let _ = b.instance("u", "m", &[("i", &x), ("i", &x)]);
    assert!(matches!(b.error(), Some(BuildError::DuplicateName(_))));
}

#[test]
fn medium4_pin_budget_is_enforced() {
    // Round 3: pins are no longer a per-module count.  Every instance of a
    // module with one 4096-bit input costs `flatten()` 8194 elementary steps
    // (itself, one connection, 4096 bits resolved, 4096 bits bound), so the
    // flat-work ledger (the format's 5 000 000) stops one module at 610
    // instances ...
    let work_per_instance = 1 + 1 + 4096 + 4096;
    let fill = |m: &mut NetlistBuilder| {
        let x = m.input("x", 4096);
        let mut made = 0;
        for i in 0..2000 {
            let _ = m.instance(&format!("u{i}"), "m", &[("d", &x)]);
            if !m.is_ok() {
                break;
            }
            made += 1;
        }
        made
    };
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        let _ = m.input("d", 4096);
    });
    assert_eq!(fill(&mut b), MAX_FLAT_WORK as usize / work_per_instance);
    assert_eq!(
        b.error(),
        Some(&BuildError::TooMuchFlatWork {
            limit: MAX_FLAT_WORK
        })
    );
    // ... and the pins themselves (12 bytes per stored pin bit) are charged
    // to the storage ledger that all modules share: sibling modules of 600
    // such instances each run out of it together.
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| {
        let _ = m.input("d", 4096);
    });
    let mut modules = 0;
    while b.is_ok() && modules < 20 {
        let before = b.usage().stored_bytes;
        b.define_module(&format!("s{modules}"), |s| {
            let x = s.input("x", 4096);
            for i in 0..600 {
                let _ = s.instance(&format!("u{i}"), "m", &[("d", &x)]);
            }
        });
        if b.is_ok() {
            let per = (b.usage().stored_bytes - before) / 600;
            assert!(per >= 4096 * 12, "{per} bytes charged per instance");
            modules += 1;
        }
    }
    let limit = Limits::DEFAULT.max_stored_bytes;
    assert_eq!(b.error(), Some(&BuildError::TooMuchStorage { limit }));
    // (each instance stores a 16 KiB bit list in the netlist and, while
    // building, a 32 KiB pin list; `validate()` is charged 12 bytes a bit)
    assert!(
        (1..=limit / (600 * 4096 * 12)).contains(&modules),
        "{modules}"
    );
}

// -------------------------------------------------------------- MEDIUM-5

#[test]
fn medium5_in_range_foreign_signal_is_rejected() {
    // Builder 1's net 0 / bit 0 is in range in builder 2.
    let mut b1 = NetlistBuilder::new("one");
    let x1 = b1.input_bit("x");
    let mut b2 = NetlistBuilder::new("two");
    let y2 = b2.input_bit("y");
    let _ = b2.not(x1);
    assert!(matches!(b2.error(), Some(BuildError::ForeignSignal)));
    // The owner's own signal still works.
    let mut b3 = NetlistBuilder::new("three");
    let z = b3.input_bit("z");
    let _ = b3.not(z);
    assert!(b3.is_ok());
    let _ = y2;
}

#[test]
fn medium5_parent_signal_inside_a_child_is_rejected() {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    b.define_module("child", |m| {
        let d = m.input_bit("d");
        let _ = m.dff(d, clk); // `clk` belongs to the parent
    });
    assert!(matches!(b.error(), Some(BuildError::ForeignSignal)));
}

#[test]
fn medium5_swapped_signals_are_rejected_not_just_survived() {
    // CWE-416 / CWE-362: handles from two builders mixed in one call.
    let mut b1 = NetlistBuilder::new("one");
    let a1 = b1.input("a", 4);
    let mut b2 = NetlistBuilder::new("two");
    let a2 = b2.input("a", 4);
    let s2 = b2.and(a2[0], a1[1]);
    assert_ne!(s2, b2.placeholder());
    assert!(matches!(b2.error(), Some(BuildError::ForeignSignal)));
    assert!(matches!(b2.finish(), Err(BuildError::ForeignSignal)));
    assert!(b1.is_ok());
}

#[test]
fn medium5_placeholder_is_never_a_valid_input() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input_bit("a");
    let ph = b.placeholder();
    assert!(b.is_ok());
    let _ = b.and(a, ph);
    assert!(matches!(b.error(), Some(BuildError::ForeignSignal)));
}

#[test]
fn medium5_placeholder_as_output_source_is_rejected() {
    let mut b = NetlistBuilder::new("top");
    let ph = b.placeholder();
    b.output_sig("y", ph);
    assert!(matches!(b.finish(), Err(BuildError::ForeignSignal)));
}

// -------------------------------------------------------------- MEDIUM-6

#[test]
fn medium6_grandchild_cannot_redefine_its_ancestor() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("a", |m| {
        m.define_module("a", |g| {
            let _ = g.input("z", 1);
        });
    });
    assert!(matches!(b.error(), Some(BuildError::DuplicateName(n)) if n == "a"));
}

#[test]
fn medium6_child_cannot_define_the_top_name() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("a", |m| {
        m.define_module("top", |_| {});
    });
    assert!(matches!(b.error(), Some(BuildError::DuplicateName(n)) if n == "top"));
}

#[test]
fn medium6_sibling_redefinition_is_refused() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("a", |_| {});
    b.define_module("a", |_| {});
    assert!(matches!(b.error(), Some(BuildError::ModuleExists(_))));
}

#[test]
fn medium6_deep_chain_names_are_all_ancestors() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("l1", |m| {
        m.define_module("l2", |m| {
            m.define_module("l3", |m| {
                m.define_module("l1", |_| {});
            });
        });
    });
    assert!(matches!(b.error(), Some(BuildError::DuplicateName(_))));
}

// -------------------------------------------------------------- MEDIUM-7

#[test]
fn medium7_module_named_like_a_builtin_is_refused() {
    for name in ["BUF", "AND2", "DFF", "MUX2", "CONST_0"] {
        let mut b = NetlistBuilder::new("top");
        b.define_module(name, |_| {});
        assert!(
            matches!(b.error(), Some(BuildError::ReservedName(n)) if n == name),
            "{name}"
        );
        let t = NetlistBuilder::new(name);
        assert!(
            matches!(t.finish(), Err(BuildError::ReservedName(_))),
            "{name}"
        );
    }
}

// -------------------------------------------------------------------- L1

#[test]
fn l1_composed_names_obey_max_name_len() {
    let l = Limits {
        max_name_len: 32,
        ..Limits::DEFAULT
    };
    // A hint of exactly max_name_len is a valid name but `{hint}_0` is not.
    let mut b = NetlistBuilder::with_limits("t", l);
    let hint = "h".repeat(32);
    let _ = b.wire(&hint);
    assert!(matches!(b.error(), Some(BuildError::InvalidName(_))));
    // One shorter still fits: 29 + "_0" = 31.
    let mut b = NetlistBuilder::with_limits("t", l);
    let _ = b.wire(&"h".repeat(29));
    assert!(b.is_ok());
}

#[test]
fn l1_cell_names_obey_max_name_len() {
    let l = Limits {
        max_name_len: 32,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("t", l);
    let a = b.input_bit(&"p".repeat(31));
    let w = b.wire("w");
    b.cell_into("NOT", &[a], w);
    assert!(b.is_ok()); // u_w_0 is short: only the driven net's name counts
    let big = b.wire(&"q".repeat(29));
    b.cell_into("NOT", &[a], big); // u_ + 31 chars = 33 > 32
    assert!(matches!(b.error(), Some(BuildError::InvalidName(_))));
}

#[test]
fn l1_gather_net_names_obey_the_format_limit() {
    // The gather net is named `{instance}_{port}_{n}`; two 100-byte names
    // would compose to more than 200 bytes.
    let l = Limits {
        max_name_len: MAX_NAME_LEN,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("top", l);
    let port = "p".repeat(130);
    let inst = "i".repeat(130);
    b.define_module("m", |m| {
        let _ = m.input(&port, 2);
    });
    let src = b.wires("w", 2);
    let _ = b.instance(&inst, "m", &[(port.as_str(), &src)]);
    match b.finish() {
        Err(BuildError::InvalidName(_)) => {}
        other => panic!("expected InvalidName, got {:?}", other.map(|_| ())),
    }
}

// -------------------------------------------------------------------- L2

#[test]
fn l2_limits_are_clamped_to_the_format_constants() {
    let l = Limits {
        max_width: usize::MAX,
        max_cells: usize::MAX,
        max_nets: usize::MAX,
        max_modules: usize::MAX,
        max_module_depth: usize::MAX,
        max_name_len: usize::MAX,
        max_stored_bytes: usize::MAX,
        max_flat_bytes: usize::MAX,
    };
    let got = NetlistBuilder::with_limits("t", l).limits();
    assert_eq!(got.max_stored_bytes, hnl_builder::HARD_MAX_STORED_BYTES);
    assert_eq!(got.max_flat_bytes, MAX_FLAT_BYTES as usize);
    assert_eq!(hnl_builder::HARD_MAX_FLAT_BYTES, MAX_FLAT_BYTES as usize);
    assert_eq!(hnl_builder::HARD_MAX_FLAT_WORK, MAX_FLAT_WORK);
    assert_eq!(got.max_width, MAX_WIDTH as usize);
    assert_eq!(got.max_cells, MAX_FLAT_CELLS as usize);
    assert_eq!(got.max_nets, MAX_FLAT_BITS as usize);
    assert_eq!(got.max_modules, MAX_MODULES);
    assert_eq!(got.max_module_depth, MAX_HIER_DEPTH);
    assert_eq!(got.max_name_len, MAX_NAME_LEN);
}

#[test]
fn l2_depth_clamp_is_effective() {
    let l = Limits {
        max_module_depth: usize::MAX,
        ..Limits::DEFAULT
    };
    fn nest(m: &mut NetlistBuilder, left: usize) {
        if left > 0 {
            m.define_module(&format!("n{left}"), |c| nest(c, left - 1));
        }
    }
    let mut b = NetlistBuilder::with_limits("top", l);
    nest(&mut b, MAX_HIER_DEPTH + 1);
    assert!(matches!(
        b.error(),
        Some(BuildError::ModuleDepth { limit }) if *limit == MAX_HIER_DEPTH
    ));
}

// -------------------------------------------------------------------- L3

#[test]
fn l3_replacing_the_child_builder_is_detected() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("keep", |_| {});
    b.define_module("bad", |m| {
        m.fail(BuildError::BadParameter("child failed".into()));
        *m = NetlistBuilder::new("other_name");
    });
    assert!(matches!(b.error(), Some(BuildError::BadParameter(_))));
    assert!(matches!(b.finish(), Err(BuildError::BadParameter(_))));
}

// ------------------------------------------------------------------ INFO

#[test]
fn finish_rejects_a_cell_driving_an_input_port() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input_bit("a");
    let c = b.input_bit("c");
    b.cell_into("NOT", &[a], c); // drives input `c`
    match b.finish() {
        Err(BuildError::Invalid(m)) => assert!(!m.is_empty() && m.len() <= 200),
        other => panic!("expected Invalid, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn finish_rejects_two_drivers_on_one_wire() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input_bit("a");
    let w = b.wire("w");
    b.cell_into("NOT", &[a], w);
    b.cell_into("BUF", &[a], w);
    b.output_sig("y", w);
    assert!(matches!(b.finish(), Err(BuildError::Invalid(_))));
}

#[test]
fn finish_ok_means_validate_ok() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 4);
    let x = b.input("x", 4);
    let s = b.xor_bus(&a, &x);
    b.output_bus("s", &s);
    let nl = b.finish().expect("valid");
    assert!(nl.validate().ok());
}

#[test]
fn invalid_message_is_escaped_and_capped() {
    // The message comes from the format's validator; whatever it says, it is
    // escaped (no raw control bytes) and at most 200 characters.
    let mut b = NetlistBuilder::new("top");
    let a = b.input_bit("a");
    let c = b.input_bit("c");
    b.cell_into("NOT", &[a], c);
    if let Err(BuildError::Invalid(m)) = b.finish() {
        assert!(m.chars().count() <= 200);
        assert!(!m.chars().any(|ch| ch.is_control()));
    } else {
        panic!("expected Invalid");
    }
}

#[test]
fn sig_stays_a_small_copy_handle() {
    // Source compatibility: Sig is Copy + Eq + Hash and cheap.
    fn is_copy<T: Copy + Eq + std::hash::Hash>() {}
    is_copy::<Sig>();
    assert!(std::mem::size_of::<Sig>() <= 16);
}
