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

#[test]
fn hostile_hierarchy_amplification_is_counted_not_expanded() {
    // 10 000 ALU instances (109 cells each, about 1.09M cells) overshoot the
    // builder's default cell cap (`Limits::DEFAULT.max_cells`, which equals
    // `gate_netlist_format::MAX_FLAT_CELLS`): refused cleanly, quickly, with
    // the cap named, after exactly as many ALUs as fit under the cap.
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let d4 = b.input("d4", 4);
    let mut accepted = 0usize;
    for i in 0..10_000 {
        alu_inst(&mut b, &format!("u{i}"), &d4, &d4, &d4, s);
        if !b.is_ok() {
            break;
        }
        accepted += 1;
    }
    const ALU_CELLS: usize = 109;
    let fit = hnl_builder::Limits::DEFAULT.max_cells / ALU_CELLS;
    assert!(fit < 10_000, "the loop must overshoot the cap");
    assert_eq!(accepted, fit, "accepted {accepted}, cap fits {fit}");
    assert!(matches!(b.finish(), Err(BuildError::TooManyCells { .. })));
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

#[test]
fn hostile_repeated_module_definitions_are_idempotent() {
    // 100 000 requests for the same module define it once (CWE-407: no
    // quadratic or unbounded growth).
    let mut b = NetlistBuilder::new("top");
    for _ in 0..100_000 {
        assert_eq!(alu_module(&mut b), "ingot4_alu");
        decode_module(&mut b);
        acc_cy_module(&mut b);
        jcn_taken_module(&mut b);
    }
    let nl = b.finish().expect("builds");
    assert_eq!(nl.modules.len(), 5, "4 module kinds + top");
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
