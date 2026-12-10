//! Sequential blocks against the `intel4004-gatelevel` oracles: accumulator +
//! carry, register file, program counter (W = 8 and 12) and return stack
//! (W = 8 and 12), each for >= 10 000 cycles x 64 random lanes, compared every
//! cycle, in both the inline and the module form.

mod common;

use common::blocks::*;
use common::*;
use hardware_vm::hnl::HnlSimulator;
use intel4004_gatelevel::registers::RegisterFile;
use intel4004_gatelevel::stack::HardwareStack;

// ---------------------------------------------------------------- acc + cy

#[test]
fn acc_cy_matches_the_oracle() {
    for f in FORMS {
        let nl = acc_nl(f);
        assert_valid(&nl);
        assert_eq!(cell_count(&nl), 10);
        assert_eq!(flop_count(&nl), 5);
        acc_check(&nl, CYCLES).unwrap_or_else(|e| panic!("{f:?}: {e}"));
    }
}

// ------------------------------------------------------------- register file

#[test]
fn regfile_matches_the_oracle() {
    for f in FORMS {
        let nl = rf_nl(f);
        assert_valid(&nl);
        assert_eq!(flop_count(&nl), 64, "all 64 register flops");
        assert_eq!(count_kind(&nl, "DFF_R"), 64, "every one has a reset");
        rf_check(&nl, CYCLES).unwrap_or_else(|e| panic!("{f:?}: {e}"));
    }
}

#[test]
fn regfile_pair_writes_like_fim() {
    // FIM Pp,D: port 0 writes R(2p) <- D[7:4], port 1 writes R(2p+1) <- D[3:0].
    let nl = rf_nl(Form::Inline);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    let mut oracle = RegisterFile::new();
    let mut rng = Rng::new(5);
    for _ in 0..200 {
        let (p, d) = (rng.below(8), rng.below(256));
        sim.set_input("we0", 1).unwrap();
        sim.set_input("we1", 1).unwrap();
        sim.set_input("waddr0", 2 * p).unwrap();
        sim.set_input("waddr1", 2 * p + 1).unwrap();
        sim.set_input("wdata0", d >> 4).unwrap();
        sim.set_input("wdata1", d & 15).unwrap();
        sim.tick("clk").unwrap();
        oracle.write_pair(p as usize, d as u8);
        sim.set_input("we0", 0).unwrap();
        sim.set_input("we1", 0).unwrap();
        for r in 0..16u64 {
            sim.set_input("raddr", r).unwrap();
            assert_eq!(
                sim.read("rdata").unwrap(),
                u64::from(oracle.read(r as usize))
            );
        }
    }
}

// ----------------------------------------------------------------------- PC

#[test]
fn pc_matches_the_oracle_at_w8_and_w12() {
    for w in [8usize, 12] {
        for f in FORMS {
            let nl = pc_nl(f, w);
            assert_valid(&nl);
            assert_eq!(cell_count(&nl), 4 * w - 1);
            assert_eq!(flop_count(&nl), w);
            // Frequent loads, and rare loads so the counter really wraps.
            for sparse in [2, 6] {
                pc_check(&nl, w as u32, sparse, CYCLES)
                    .unwrap_or_else(|e| panic!("w={w} {f:?} sparse={sparse}: {e}"));
            }
        }
    }
}

#[test]
fn pc_wraps_at_the_top_of_its_width() {
    for w in [8usize, 12] {
        let nl = pc_nl(Form::Inline, w);
        let mut sim = HnlSimulator::new(&nl).unwrap();
        let top = (1u64 << w) - 1;
        sim.set_input("load_val", top - 1).unwrap();
        sim.set_input("load", 1).unwrap();
        sim.tick("clk").unwrap();
        sim.set_input("load", 0).unwrap();
        sim.set_input("en", 1).unwrap();
        let mut seen = vec![sim.read("q").unwrap()];
        for _ in 0..3 {
            sim.tick("clk").unwrap();
            seen.push(sim.read("q").unwrap());
        }
        assert_eq!(seen, vec![top - 1, top, 0, 1], "w={w}");
        // hold when en = 0
        sim.set_input("en", 0).unwrap();
        sim.tick("clk").unwrap();
        assert_eq!(sim.read("q").unwrap(), 1);
    }
}

// -------------------------------------------------------------------- stack

#[test]
fn stack_matches_the_oracle_at_w8_and_w12() {
    for w in [8usize, 12] {
        for f in FORMS {
            let nl = stack_nl(f, w);
            assert_valid(&nl);
            assert_eq!(flop_count(&nl), 3 * w + 2, "3 entries + 2-bit pointer");
            // pop rare -> the stack is pushed far past depth 3 (it wraps).
            for pop_sparse in [0, 2] {
                stack_check(&nl, w as u32, pop_sparse, CYCLES)
                    .unwrap_or_else(|e| panic!("w={w} {f:?} pop_sparse={pop_sparse}: {e}"));
            }
        }
    }
}

#[test]
fn four_nested_calls_overwrite_the_oldest_return_address() {
    for w in [8usize, 12] {
        let nl = stack_nl(Form::Inline, w);
        let mut sim = HnlSimulator::new(&nl).unwrap();
        let mut oracle = HardwareStack::new();
        let calls = [0x11u64, 0x22, 0x33, 0x44, 0x55];
        for &c in &calls {
            sim.set_input("push", 1).unwrap();
            sim.set_input("din", c).unwrap();
            sim.tick("clk").unwrap();
            oracle.push(c as u16);
        }
        sim.set_input("push", 0).unwrap();
        // 5 pushes into 3 slots: the pops return 55, 44, 33, then wrap to 55.
        let mut got = Vec::new();
        for _ in 0..5 {
            sim.set_input("pop", 1).unwrap();
            let top = sim.read("top").unwrap();
            sim.tick("clk").unwrap();
            got.push(top);
            assert_eq!(top, u64::from(oracle.pop()), "w={w}");
        }
        assert_eq!(got, vec![0x55, 0x44, 0x33, 0x55, 0x44], "w={w}");
    }
}
