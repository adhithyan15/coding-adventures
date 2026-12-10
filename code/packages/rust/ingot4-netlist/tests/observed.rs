//! `OBSERVED:` behaviours: surprising-but-intended, asserted so they cannot
//! change silently.  Each test's doc comment starts with `OBSERVED:` and is
//! mirrored in the README.

mod common;

use common::blocks::*;
use common::*;
use hardware_vm::hnl::HnlSimulator;
use hnl_builder::NetlistBuilder;
use ingot4_netlist::*;

/// OBSERVED: ALU op codes 13, 14, 15 are not instructions; they behave as
/// `HOLD` (result = a, carry unchanged).  (Exhaustively checked against the
/// table in `test_alu`; here the rule is pinned by name.)
#[test]
fn observed_reserved_alu_ops_hold() {
    let nl = alu_nl(Form::Inline);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    for op in 13..16u64 {
        for (a, cy) in [(0u64, 0u64), (9, 1), (15, 1)] {
            sim.set_input("op", op).unwrap();
            sim.set_input("a", a).unwrap();
            sim.set_input("b", 7).unwrap();
            sim.set_input("cy", cy).unwrap();
            assert_eq!(sim.read("result").unwrap(), a);
            assert_eq!(sim.read("cy_out").unwrap(), cy);
        }
    }
}

/// OBSERVED: `SUB` leaves `CY = 1` when there is NO borrow, and `IAC` sets `CY`
/// only when the accumulator wrapped (15 + 1).
#[test]
fn observed_sub_carry_is_inverted_and_iac_carries_on_wrap() {
    let nl = alu_nl(Form::Inline);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    let mut run = |op: u8, a: u64, b: u64, cy: u64| {
        sim.set_input("op", u64::from(op)).unwrap();
        sim.set_input("a", a).unwrap();
        sim.set_input("b", b).unwrap();
        sim.set_input("cy", cy).unwrap();
        (sim.read("result").unwrap(), sim.read("cy_out").unwrap())
    };
    assert_eq!(run(alu_op::SUB, 5, 3, 0), (2, 1)); // PF46 worked example 1
    assert_eq!(run(alu_op::SUB, 3, 5, 0), (14, 0)); // PF46 worked example 2
    assert_eq!(run(alu_op::IAC, 15, 0, 0), (0, 1));
    assert_eq!(run(alu_op::IAC, 14, 0, 1), (15, 0)); // the old carry is ignored
}

/// OBSERVED: a byte seen in phase 1 that is not the second half of a two-byte
/// instruction (one-byte opcodes in phase 1) decodes with every line 0.
#[test]
fn observed_phase_one_gates_every_output() {
    let nl = decoder_nl(Form::Inline);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("phase", 1).unwrap();
    for byte in 0..=255u64 {
        if matches!(
            classify(byte as u8),
            Class::Opcode("JCN" | "FIM" | "JUN" | "JMS")
        ) {
            continue;
        }
        sim.set_input("op", byte).unwrap();
        for (name, _) in [
            ("alu_op", 4),
            ("acc_we", 1),
            ("cy_we", 1),
            ("xch_we", 1),
            ("fim_we", 1),
            ("push", 1),
            ("ret", 1),
            ("jump", 1),
            ("jcn", 1),
            ("halt", 1),
            ("next_phase", 1),
            ("b_imm", 1),
        ] {
            assert_eq!(sim.read(name).unwrap(), 0, "byte {byte:#04x} line {name}");
        }
    }
}

/// OBSERVED: `SRC` (odd `0x2_`) is a ONE-byte NOP here and FIM only takes even
/// low nibbles, exactly as PF46 4.2 row 9 says (`0010 PPP0`).
#[test]
fn observed_src_is_a_one_byte_nop_and_fim_needs_an_even_nibble() {
    for byte in (0x21..=0x2Fu8).step_by(2) {
        assert_eq!(classify(byte), Class::OutOfSubset);
        let e = expected(byte, false);
        assert!(!e.next_phase, "{byte:#04x}");
    }
    for byte in (0x20..=0x2Eu8).step_by(2) {
        assert_eq!(classify(byte), Class::Opcode("FIM"));
        assert!(expected(byte, false).next_phase);
    }
}

/// OBSERVED: with two write ports hitting the SAME register in one clock the
/// higher-numbered port (1) wins; FIM never does this (it writes `2p`/`2p+1`).
#[test]
fn observed_regfile_port_one_wins_a_tie() {
    let nl = rf_nl(Form::Inline);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    for (n, v) in [
        ("we0", 1),
        ("we1", 1),
        ("waddr0", 5),
        ("waddr1", 5),
        ("wdata0", 3),
        ("wdata1", 12),
    ] {
        sim.set_input(n, v).unwrap();
    }
    sim.tick("clk").unwrap();
    sim.set_input("raddr", 5).unwrap();
    assert_eq!(sim.read("rdata").unwrap(), 12);
}

/// OBSERVED: `push` beats `pop` if both are asserted in one clock (the decoder
/// never does that: JMS and BBL are different opcodes).
#[test]
fn observed_stack_push_beats_pop() {
    let nl = stack_nl(Form::Inline, 8);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("push", 1).unwrap();
    sim.set_input("din", 0xA5).unwrap();
    sim.tick("clk").unwrap();
    sim.set_input("din", 0x5A).unwrap();
    sim.set_input("pop", 1).unwrap(); // both
    sim.tick("clk").unwrap();
    sim.set_input("push", 0).unwrap();
    sim.set_input("pop", 0).unwrap();
    assert_eq!(sim.read("top").unwrap(), 0x5A);
    assert_eq!(sim.read("ptr").unwrap(), 2);
}

/// OBSERVED: popping an EMPTY stack wraps the pointer (0 -> 2) and reads an
/// entry that was never written (reset value 0): no underflow trap.  The
/// oracle's pointer after the same pop is also 2.
#[test]
fn observed_stack_underflow_wraps_silently() {
    let nl = stack_nl(Form::Inline, 12);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    assert_eq!(sim.read("ptr").unwrap(), 0);
    sim.set_input("pop", 1).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!(sim.read("ptr").unwrap(), 2);
    assert_eq!(sim.read("top").unwrap(), 0);
    let mut oracle = intel4004_gatelevel::stack::HardwareStack::new();
    assert_eq!(oracle.pop(), 0);
    assert_eq!(oracle.depth(), 2);
}

/// OBSERVED: the stack pointer's reset is invisible through `top` alone (all
/// three entries are reset to 0, so any pointer position reads 0); a sabotaged
/// pointer reset is therefore caught only because the check ALSO compares the
/// `ptr` output with the oracle's pointer.
#[test]
fn observed_pointer_reset_is_visible_only_through_ptr() {
    let nl = stack_nl(Form::Inline, 8);
    // flop 0 is a pointer bit (the kit allocates the pointer first)
    let bad = drop_reset(&nl, 0).unwrap();
    assert!(stack_check(&bad, 8, 2, 3_000).is_err());
    // the same netlist compared on `top` only passes: pointer reset alone is
    // not observable there.
    let ins = [
        si("push", 1, 0),
        si("pop", 1, 2),
        si("din", 8, 0),
        si("rst", 1, 7),
    ];
    let r = seq_check_top_only(&bad, &ins);
    assert!(r.is_ok(), "{r:?}");
}

fn seq_check_top_only(nl: &gate_netlist_format::Netlist, ins: &[SeqIn]) -> Result<(), String> {
    use intel4004_gatelevel::stack::HardwareStack;
    struct M(HardwareStack);
    impl Model for M {
        fn outputs(&mut self, i: &[u64]) -> Vec<u64> {
            if i[3] == 1 {
                self.0.reset();
            }
            vec![u64::from(self.0.read_levels()[(self.0.depth() + 2) % 3])]
        }
        fn clock(&mut self, i: &[u64]) {
            if i[3] == 1 {
                return;
            }
            if i[0] == 1 {
                self.0.push(i[2] as u16 & 0xFF);
            } else if i[1] == 1 {
                self.0.pop();
            }
        }
    }
    seq_check(nl, ins, &["top"], 3_000, 77, &|| M(HardwareStack::new()))
}

/// OBSERVED: the reset is asynchronous and dominant: while `rst = 1` a clock
/// edge with write-enables asserted changes nothing, and releasing reset does
/// not replay the write.
#[test]
fn observed_reset_dominates_the_clock() {
    let nl = acc_nl(Form::Inline);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("d", 9).unwrap();
    sim.set_input("acc_we", 1).unwrap();
    sim.set_input("cy_d", 1).unwrap();
    sim.set_input("cy_we", 1).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!((sim.read("acc").unwrap(), sim.read("cy").unwrap()), (9, 1));
    sim.set_input("rst", 1).unwrap();
    assert_eq!((sim.read("acc").unwrap(), sim.read("cy").unwrap()), (0, 0));
    sim.tick("clk").unwrap();
    assert_eq!(sim.read("acc").unwrap(), 0);
    sim.set_input("rst", 0).unwrap();
    assert_eq!(sim.read("acc").unwrap(), 0);
}

/// OBSERVED: `pc.next` is `pc + en`, so with `en = 0` it equals the PC itself;
/// JMS therefore only gets the right return address because the core keeps
/// `en = 1` while it runs.
#[test]
fn observed_pc_next_is_pc_plus_enable() {
    let nl = pc_nl(Form::Inline, 8);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("load_val", 0x41).unwrap();
    sim.set_input("load", 1).unwrap();
    sim.tick("clk").unwrap();
    sim.set_input("load", 0).unwrap();
    assert_eq!(
        (sim.read("q").unwrap(), sim.read("next").unwrap()),
        (0x41, 0x41)
    );
    sim.set_input("en", 1).unwrap();
    assert_eq!(
        (sim.read("q").unwrap(), sim.read("next").unwrap()),
        (0x41, 0x42)
    );
}

/// OBSERVED: the JCN `TEST` pin (condition bit 0) is wired in the netlist
/// block, while the oracle hard-wires the pin to 0; for `test = 0` the two
/// agree (checked in `test_decoder`).
#[test]
fn observed_jcn_test_pin_is_live_in_the_netlist() {
    let mut b = NetlistBuilder::new("top");
    let cond = b.input("cond", 4);
    let (z, cy, t) = (b.input_bit("z"), b.input_bit("cy"), b.input_bit("t"));
    let o = jcn_taken(&mut b, &cond, z, cy, t);
    b.output_sig("taken", o);
    let nl = b.finish().unwrap();
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("cond", 0b0001).unwrap();
    sim.set_input("t", 1).unwrap();
    assert_eq!(sim.read("taken").unwrap(), 1);
    sim.set_input("t", 0).unwrap();
    assert_eq!(sim.read("taken").unwrap(), 0);
}

/// OBSERVED: the kit's 3-deep stack computes pointer carries nobody reads, so a
/// few of its cells are dead logic.  They are counted here (and reported to the
/// kit) rather than hidden; every LIVE cell is covered by the mutation sweep.
#[test]
fn observed_kit_stack_contains_a_few_dead_cells() {
    let nl = stack_nl(Form::Inline, 8);
    let dead = dead_cells(&nl);
    assert!(
        (1..=6).contains(&dead.len()),
        "dead cells in the kit stack: {dead:?}"
    );
    // ... and none of our own blocks has any.
    for n in [
        alu_nl(Form::Inline),
        decoder_nl(Form::Inline),
        acc_nl(Form::Inline),
        pc_nl(Form::Inline, 8),
        pc_nl(Form::Inline, 12),
    ] {
        assert!(dead_cells(&n).is_empty());
    }
}
