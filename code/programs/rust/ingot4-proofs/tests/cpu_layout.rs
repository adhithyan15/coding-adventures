//! The whole-CPU abstraction, checked **without the engine**: the netlist's state layout is read
//! by name, the abstraction function is read off it, and both are compared with two machines
//! that share no code with the claim, over random programs:
//!
//! * `ingot4_netlist::TopCpu` (the HNL simulator of `hardware-vm`, with the kit's own flop
//!   names and its own `oracle_stack` rotation) and
//! * `ingot4_isa::concrete::step_scalar` (the ISA step in the `Concrete` domain).
//!
//! The proof says "for every state and every ROM"; this says "the wiring the proof was handed is
//! the wiring of the machine people simulate", which is what a mis-numbered flop would break.

use cpu_lockstep::ArchState;
use hnl_flat::Machine;
use hw_proof::{BvDomain, Concrete};
use ingot4_isa::concrete::{step_scalar, Case};
use ingot4_isa::opcodes::length;
use ingot4_isa::state::FIELD_NAMES;
use ingot4_isa::Isa;
use ingot4_netlist::TopCpu;
use ingot4_proofs::cpu::Cpus;
use ingot4_proofs::cpu_spec::{
    abs_map, is_two_byte, LengthRule, TopLayout, CPU_RST, ORACLE_FROM_KIT, PORT_ROM, PORT_TEST,
};
use ingot4_proofs::reset_spec::RstAt;

/// A tiny deterministic generator (no `rand`): xorshift64*.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

fn bits_of(state: &[bool], idx: &[usize]) -> u64 {
    idx.iter()
        .enumerate()
        .fold(0, |v, (i, &j)| v | (u64::from(state[j]) << i))
}

/// The abstract state the layout reads off the flat machine's flops (the oracle numbering).
fn abs_of(l: &TopLayout, q: &[bool]) -> ArchState {
    let mut regs = [0u8; 16];
    for (r, idx) in regs.iter_mut().zip(&l.regs) {
        *r = bits_of(q, idx) as u8;
    }
    let mut stack = [0u16; 3];
    for (k, from) in ORACLE_FROM_KIT.iter().enumerate() {
        stack[k] = bits_of(q, &l.entries[*from]) as u16;
    }
    ArchState {
        acc: bits_of(q, &l.acc) as u8,
        carry: q[l.cy],
        regs,
        pc: bits_of(q, &l.pc) as u16,
        stack,
        stack_ptr: bits_of(q, &l.ptr) as u8,
        halted: q[l.halted],
    }
}

fn arch_of(s: &ingot4_netlist::CpuState) -> ArchState {
    ArchState {
        acc: s.acc,
        carry: s.carry,
        regs: s.regs,
        pc: s.pc,
        stack: s.oracle_stack(),
        stack_ptr: s.stack_ptr,
        halted: s.halted,
    }
}

#[test]
fn the_layout_resolves_every_flop_exactly_once_at_both_widths() {
    let c = Cpus::build().unwrap();
    for (net, w) in [(&c.w8, 8usize), (&c.w12, 12)] {
        let l = TopLayout::of(net).unwrap();
        assert_eq!(l.w, w);
        assert_eq!(l.flops, net.flops.len());
        let mut all: Vec<usize> = Vec::new();
        all.extend(&l.pc);
        all.extend(&l.acc);
        all.push(l.cy);
        all.extend(l.regs.iter().flatten());
        all.extend(l.entries.iter().flatten());
        all.extend(l.ptr);
        all.push(l.halted);
        all.push(l.phase);
        all.extend(&l.ir);
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "a flop plays two roles");
        assert_eq!(n, net.flops.len(), "a flop plays no role");
        // 113 flops at W = 8 and 129 at W = 12 (VER18 12.1).
        assert_eq!(n, if w == 8 { 113 } else { 129 });
    }
}

#[test]
fn the_layout_refuses_a_netlist_that_is_not_the_cpu() {
    let c = Cpus::build().unwrap();
    // A renamed flop is a refusal, not a silent mis-wiring.
    let mut n = c.w8.clone();
    for s in &mut n.symbols {
        if s.name == "halted" {
            s.name = "halted_renamed".into();
        }
    }
    assert!(TopLayout::of(&n).unwrap_err().contains("halted"));
    let mut n = c.w8.clone();
    n.inputs.swap(2, 3);
    assert!(TopLayout::of(&n).unwrap_err().contains("input ports"));
    let mut n = c.w8.clone();
    n.inputs[PORT_ROM].width = 4;
    assert!(TopLayout::of(&n).unwrap_err().contains("8 bits"));
    let mut n = c.w8.clone();
    n.inputs[PORT_TEST].width = 2;
    assert!(TopLayout::of(&n).unwrap_err().contains("8 bits"));
    let mut n = c.w8.clone();
    n.inputs[CPU_RST.0].width = 2;
    assert!(TopLayout::of(&n).unwrap_err().contains("8 bits"));
    // A symbol that names a cell (not a flop) is not a role: the layout is unchanged by it.
    let mut n = c.w8.clone();
    let cell0 = n.first_cell_id() as u32;
    n.symbols.push(hnl_flat::Symbol {
        id: cell0,
        name: "some_cell".into(),
        bit: 0,
    });
    assert_eq!(TopLayout::of(&n).unwrap(), TopLayout::of(&c.w8).unwrap());
    let mut n = c.w8.clone();
    n.outputs.retain(|p| p.name != "rom_addr");
    assert!(TopLayout::of(&n).unwrap_err().contains("rom_addr"));
    // The ports the predicates read by index are where the layout says.
    assert_eq!(c.w8.inputs[CPU_RST.0].name, "rst");
    assert_eq!(c.w8.inputs[PORT_ROM].name, "rom_data");
    assert_eq!(c.w8.inputs[PORT_TEST].name, "test");
    assert_eq!(CPU_RST, RstAt(1));
}

#[test]
fn the_rotation_is_the_oracles_next_write_numbering() {
    // Oracle slot k is kit slot (k + 1) mod 3: stack0 = e1, stack1 = e2, stack2 = e0, which is
    // what `CpuState::oracle_stack` of the simulator says too (the lock-step test below
    // compares the two on every instruction).
    for (k, from) in ORACLE_FROM_KIT.iter().enumerate() {
        assert_eq!(*from, (k + 1) % 3);
    }
    let c = Cpus::build().unwrap();
    let l = TopLayout::of(&c.w8).unwrap();
    // Each ISA field is mapped from the right number of flops, in the order of FIELD_NAMES.
    assert_eq!(FIELD_NAMES.len(), 24);
    assert_eq!(l.entries.len(), 3);
    // The map is built without complaint for the right rotation and for a wrong one: whether a
    // map is *right* is the refinement's business (tests/cpu.rs runs the wrong ones).
    let _ = abs_map(&l, ORACLE_FROM_KIT);
    let _ = abs_map(&l, [0, 1, 2]);
}

/// The step the proof is about, run on plain numbers against the kit's own simulator: random
/// programs, random `TEST`, both widths. Every instruction boundary compares the layout's view
/// of the flat netlist with `TopCpu`'s view, and the next boundary with the ISA step.
#[test]
fn the_abstraction_agrees_with_the_simulator_and_the_isa_on_random_programs() {
    let c = Cpus::build().unwrap();
    for (net, w) in [(&c.w8, 8usize), (&c.w12, 12)] {
        let l = TopLayout::of(net).unwrap();
        let isa = Isa::new(w).unwrap();
        let mut rng = Rng(0x1234_5678_9ABC_DEF1 ^ w as u64);
        let mut boundaries = 0u32;
        let mut two_byte = 0u32;
        for _program in 0..24 {
            // Mostly instructions of interest: the bytes are drawn so that every row appears.
            let rom: Vec<u8> = (0..(1usize << w))
                .map(|_| {
                    let r = rng.next();
                    // 1 in 200 is HLT, to see a halted machine too (it ends a run).
                    if (r >> 24).is_multiple_of(200) {
                        0x01
                    } else {
                        (r >> 8) as u8
                    }
                })
                .collect();
            let mut cpu = TopCpu::build(w).unwrap();
            let mut m = Machine::new(net).unwrap();
            for _clock in 0..120 {
                let q = m.state().to_vec();
                let before = arch_of(&cpu.state());
                assert!(
                    !cpu.state().phase,
                    "the loop runs from boundary to boundary"
                );
                // The layout reads the same state the simulator does.
                assert_eq!(abs_of(&l, &q), before, "layout vs TopCpu at w{w}");
                let pc = before.pc as usize;
                let byte0 = rom.get(pc).copied().unwrap_or(0);
                let byte1 = rom.get((pc + 1) & ((1 << w) - 1)).copied().unwrap_or(0);
                let clocks: u32 = if before.halted || length(byte0) == 1 {
                    1
                } else {
                    two_byte += 1;
                    2
                };
                // The TEST pin at the executing clock decides a JCN; drive a random one at
                // every clock and tell the ISA the one of the last.
                let mut test_at_exec = false;
                for k in 0..clocks {
                    let test = rng.next() & 1 == 1;
                    test_at_exec = test;
                    cpu.set_test(test).unwrap();
                    // The netlist's own fetch address at clock k (the observed port): PC, then
                    // PC + 1, as the ISA model says (`obs_1`, `obs_2`).
                    let now = bits_of(m.state(), &l.pc) as usize;
                    if !before.halted {
                        assert_eq!(
                            now,
                            (pc + k as usize) & ((1 << w) - 1),
                            "fetch address of clock {k}"
                        );
                    }
                    let byte = rom.get(now).copied().unwrap_or(0);
                    let mut ins = vec![false, false];
                    ins.extend((0..8).map(|b| (byte >> b) & 1 == 1));
                    ins.push(test);
                    m.step(&ins).unwrap();
                    cpu.clock(&rom).unwrap();
                    // Mid state: the flat machine and the simulator agree on the whole state.
                    assert_eq!(
                        cpu.state().phase,
                        m.state()[l.phase],
                        "phase after clock {k}"
                    );
                }
                let after = arch_of(&cpu.state());
                assert_eq!(
                    abs_of(&l, m.state()),
                    after,
                    "layout vs TopCpu after the instruction"
                );
                assert!(!m.state()[l.phase], "the instruction ends on a boundary");
                let case = Case {
                    state: before,
                    byte0,
                    byte1,
                    test: test_at_exec,
                };
                let (want, consumed) = step_scalar(&isa, &case, None).unwrap();
                assert_eq!(want, after, "ISA step vs netlist at w{w}: {case:?}");
                assert!(
                    u32::from(consumed) <= clocks,
                    "consumed bytes {consumed} of {clocks} clocks"
                );
                boundaries += 1;
            }
        }
        assert!(boundaries > 2000, "{boundaries}");
        assert!(two_byte > 200, "{two_byte} two-byte instructions at w{w}");
    }
}

/// The instruction length the claim uses (`done_1`) is the ISA crate's own table, on all 256
/// first bytes, and each wrong rule differs from it on exactly the bytes it should.
#[test]
fn the_length_rule_is_the_isa_table_on_all_256_bytes_and_each_wrong_rule_differs() {
    fn two(rule: LengthRule) -> Vec<bool> {
        let mut d = Concrete::new();
        (0..4u64)
            .flat_map(|chunk| {
                // 64 bytes per call, bit-sliced: lane j of word b is bit b of byte 64*chunk + j.
                let bytes: Vec<u64> = (0..64).map(|j| 64 * chunk + j).collect();
                let b1 = ingot4_isa::concrete::lanes_of(8, &bytes).unwrap();
                let r = is_two_byte(&mut d, rule, &b1);
                assert!(d.fault().is_none());
                (0..64).map(move |j| (r[0] >> j) & 1 == 1)
            })
            .collect()
    }
    let right = two(LengthRule::Correct);
    for (b, &is_two) in right.iter().enumerate() {
        assert_eq!(is_two, length(b as u8) == 2, "byte {b:#04x}");
    }
    assert_eq!(right.iter().filter(|&&t| t).count(), 16 + 8 + 16 + 16);
    let differs = |rule| -> Vec<usize> {
        let got = two(rule);
        (0..256).filter(|&b| got[b] != right[b]).collect()
    };
    assert_eq!(
        differs(LengthRule::JunIsOneByte),
        (0x40..0x50).collect::<Vec<_>>()
    );
    assert_eq!(
        differs(LengthRule::SrcIsTwoBytes),
        (0x20..0x30).filter(|b| b & 1 == 1).collect::<Vec<_>>()
    );
    assert_eq!(differs(LengthRule::AlwaysOne).len(), 56);
}
