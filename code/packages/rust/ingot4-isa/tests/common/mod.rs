//! Shared helpers for the integration tests: a seeded RNG, random states, and drivers that put
//! an oracle in an arbitrary state, step it once, and read the result back.
#![allow(dead_code)]

use cpu_lockstep::ArchState;
use ingot4_isa::concrete::Case;
use ingot4_isa::opcodes::length;
use intel4004_gatelevel::{GateState, Intel4004GateLevel};
use intel4004_simulator::Intel4004Simulator;

/// SplitMix64: a tiny, well-mixed, seedable generator. Fixed seeds make every test repeatable.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A value in `0..n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn bit(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

/// A seed that depends on a class name only (FNV-1a), so seeds never collide across classes and
/// never depend on where in a file a test sits.
pub fn class_seed(class: &str) -> u64 {
    class.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3)
    }) & 0xFFFF_FFFF
}

/// A random reachable state at PC width `w`: `sp` in 0..=2, never halted.
pub fn random_state(rng: &mut Rng, w: usize) -> ArchState {
    let m = (1u64 << w) - 1;
    let mut regs = [0u8; 16];
    for r in &mut regs {
        *r = rng.below(16) as u8;
    }
    ArchState {
        acc: rng.below(16) as u8,
        carry: rng.bit(),
        regs,
        pc: (rng.next() & m) as u16,
        stack: [
            (rng.next() & m) as u16,
            (rng.next() & m) as u16,
            (rng.next() & m) as u16,
        ],
        stack_ptr: rng.below(3) as u8,
        halted: false,
    }
}

/// A random state with the pc chosen so a two-byte instruction does not run off a 4 KiB ROM.
pub fn random_case(rng: &mut Rng, w: usize, byte0: u8, byte1: u8) -> Case {
    let mut state = random_state(rng, w);
    // Keep pc+1 inside the oracles' 4 KiB ROM, so a second byte can always be fetched.
    // One-byte instructions are left where they are, even at 0xFFF.
    if length(byte0) == 2 && usize::from(state.pc) + 1 >= 4096 {
        state.pc -= 2;
    }
    Case {
        state,
        byte0,
        byte1,
        test: false,
    }
}

/// Mask an oracle's answer to the PC width, as the PF46 10.1 normaliser does (`pc` and the
/// stack slots are compared modulo 2^W).
pub fn mask_state(mut s: ArchState, w: usize) -> ArchState {
    let m = ((1u32 << w) - 1) as u16;
    s.pc &= m;
    for slot in &mut s.stack {
        *slot &= m;
    }
    s
}

/// The behavioural oracle, driven one instruction from an arbitrary state.
pub struct SimDriver {
    cpu: Intel4004Simulator,
}

impl SimDriver {
    pub fn new() -> SimDriver {
        SimDriver {
            cpu: Intel4004Simulator::new(4096),
        }
    }

    /// `None` if the oracle refuses the instruction (an error, so it cannot vote).
    pub fn step(&mut self, c: &Case) -> Option<ArchState> {
        let cpu = &mut self.cpu;
        cpu.accumulator = c.state.acc;
        cpu.registers.copy_from_slice(&c.state.regs);
        cpu.carry = c.state.carry;
        cpu.pc = usize::from(c.state.pc);
        cpu.halted = false;
        cpu.hw_stack = c.state.stack;
        cpu.stack_pointer = usize::from(c.state.stack_ptr);
        let pc = cpu.pc;
        cpu.memory[pc] = c.byte0;
        if pc + 1 < 4096 {
            cpu.memory[pc + 1] = c.byte1;
        }
        let r = cpu.step();
        cpu.memory[pc] = 0;
        if pc + 1 < 4096 {
            cpu.memory[pc + 1] = 0;
        }
        r.ok()?;
        Some(ArchState {
            acc: cpu.accumulator,
            carry: cpu.carry,
            regs: cpu.registers.as_slice().try_into().ok()?,
            pc: cpu.pc as u16,
            stack: cpu.hw_stack,
            stack_ptr: cpu.stack_pointer as u8,
            halted: cpu.halted,
        })
    }
}

/// The gate-level oracle, driven one instruction from an arbitrary state.
pub struct GateDriver {
    cpu: Intel4004GateLevel,
    base: GateState,
}

impl GateDriver {
    pub fn new() -> GateDriver {
        let cpu = Intel4004GateLevel::new();
        let base = cpu.snapshot();
        GateDriver { cpu, base }
    }

    pub fn step(&mut self, c: &Case) -> Option<ArchState> {
        let mut g = self.base.clone();
        g.accumulator = c.state.acc;
        g.registers = c.state.regs.to_vec();
        g.carry = c.state.carry;
        g.pc = c.state.pc;
        g.halted = false;
        g.hw_stack = c.state.stack.to_vec();
        g.stack_pointer = usize::from(c.state.stack_ptr);
        let pc = usize::from(c.state.pc);
        g.rom[pc] = c.byte0;
        if pc + 1 < 4096 {
            g.rom[pc + 1] = c.byte1;
        }
        self.cpu.restore(&g).ok()?;
        self.cpu.step().ok()?;
        let s = self.cpu.snapshot();
        Some(ArchState {
            acc: s.accumulator,
            carry: s.carry,
            regs: s.registers.as_slice().try_into().ok()?,
            pc: s.pc,
            stack: s.hw_stack.as_slice().try_into().ok()?,
            stack_ptr: s.stack_pointer as u8,
            halted: s.halted,
        })
    }
}

/// The 21 defined opcode classes and every first byte of each.
pub fn classes() -> Vec<(&'static str, Vec<u8>)> {
    let row = |hi: u8| (0..16).map(|lo| (hi << 4) | lo).collect::<Vec<u8>>();
    vec![
        ("NOP", vec![0x00]),
        ("HLT", vec![0x01]),
        ("JCN", row(0x1)),
        ("FIM", (0..8).map(|p| 0x20 | (p << 1)).collect()),
        ("JUN", row(0x4)),
        ("JMS", row(0x5)),
        ("ADD", row(0x8)),
        ("SUB", row(0x9)),
        ("LD", row(0xA)),
        ("XCH", row(0xB)),
        ("BBL", row(0xC)),
        ("LDM", row(0xD)),
        ("CLB", vec![0xF0]),
        ("CLC", vec![0xF1]),
        ("IAC", vec![0xF2]),
        ("CMC", vec![0xF3]),
        ("CMA", vec![0xF4]),
        ("RAL", vec![0xF5]),
        ("RAR", vec![0xF6]),
        ("TCC", vec![0xF7]),
        ("TCS", vec![0xF9]),
    ]
}

/// Pcs that sit on a page or address-space boundary: where `pc+2` carries into the page.
pub const EDGE_PCS: [u16; 9] = [
    0x000, 0x001, 0x0FD, 0x0FE, 0x0FF, 0x100, 0x1FE, 0xFFD, 0xFFE,
];

/// Cases that enumerate **every value of what the instruction reads** (its footprint), with the
/// rest of the state drawn from `rng`. `full_r`: enumerate every register index `r` as well
/// (the simulator); otherwise `r` cycles with the case number, so every footprint value is
/// still enumerated but each is paired with one `r` (the gate-level oracle, whose state
/// injection costs ~0.3 ms per case).
pub fn footprint_cases(class: &str, w: usize, full_r: bool, rng: &mut Rng) -> Vec<Case> {
    let mut out = Vec::new();
    let mut push = |rng: &mut Rng, mutate: &dyn Fn(&mut Case), b0: u8, b1: u8| {
        let mut c = random_case(rng, w, b0, b1);
        mutate(&mut c);
        out.push(c);
    };
    // With `full_r` every register index is enumerated. Otherwise one `r` per case, chosen so
    // that it is never the *value* being loaded (`n = v` for LD, so `7n + 3` is odd-offset and
    // never equal to it) and mixes in the accumulator for XCH (`n = 16 acc + v`).
    let rs = |n: usize| -> Vec<u8> {
        if full_r {
            (0..16).collect()
        } else {
            vec![((7 * n + n / 16 + 3) % 16) as u8]
        }
    };
    let mut n = 0usize;
    match class {
        // Instructions that read acc and/or cy (and nothing else): enumerate both.
        "NOP" | "HLT" | "CLB" | "CLC" | "CMC" | "CMA" | "IAC" | "RAL" | "RAR" | "TCC" | "TCS" => {
            let b0 = classes().into_iter().find(|c| c.0 == class).unwrap().1[0];
            for acc in 0..16u8 {
                for cy in [false, true] {
                    for _ in 0..3 {
                        push(
                            rng,
                            &|c: &mut Case| {
                                c.state.acc = acc;
                                c.state.carry = cy;
                            },
                            b0,
                            rng_byte(n),
                        );
                        n += 1;
                    }
                }
            }
        }
        "LDM" => {
            for imm in 0..16u8 {
                for _ in 0..8 {
                    push(rng, &|_: &mut Case| {}, 0xD0 | imm, 0);
                }
            }
        }
        "LD" => {
            for v in 0..16u8 {
                for r in rs(v as usize) {
                    push(
                        rng,
                        &|c: &mut Case| c.state.regs[usize::from(r)] = v,
                        0xA0 | r,
                        0,
                    );
                }
            }
        }
        "XCH" => {
            for acc in 0..16u8 {
                for v in 0..16u8 {
                    for r in rs(usize::from(acc) * 16 + usize::from(v)) {
                        push(
                            rng,
                            &|c: &mut Case| {
                                c.state.acc = acc;
                                c.state.regs[usize::from(r)] = v;
                            },
                            0xB0 | r,
                            0,
                        );
                    }
                }
            }
        }
        "ADD" | "SUB" => {
            let hi: u8 = if class == "ADD" { 0x80 } else { 0x90 };
            for acc in 0..16u8 {
                for v in 0..16u8 {
                    for cy in [false, true] {
                        for r in rs(n) {
                            push(
                                rng,
                                &|c: &mut Case| {
                                    c.state.acc = acc;
                                    c.state.carry = cy;
                                    c.state.regs[usize::from(r)] = v;
                                },
                                hi | r,
                                0,
                            );
                        }
                        n += 1;
                    }
                }
            }
        }
        "BBL" => {
            for imm in 0..16u8 {
                for sp in 0..3u8 {
                    for _ in 0..4 {
                        push(rng, &|c: &mut Case| c.state.stack_ptr = sp, 0xC0 | imm, 0);
                    }
                }
            }
        }
        "FIM" => {
            for p in 0..8u8 {
                for d in 0..=255u8 {
                    push(rng, &|_: &mut Case| {}, 0x20 | (p << 1), d);
                }
            }
        }
        "JCN" => {
            for cond in 0..16u8 {
                for acc in 0..16u8 {
                    for cy in [false, true] {
                        for k in 0..4usize {
                            let pc = if k == 0 {
                                Some(EDGE_PCS[(n / 4) % EDGE_PCS.len()] & ((1 << w) - 1))
                            } else {
                                None
                            };
                            let b1 = (rng.next() & 0xFF) as u8;
                            push(
                                rng,
                                &|c: &mut Case| {
                                    c.state.acc = acc;
                                    c.state.carry = cy;
                                    if let Some(p) = pc {
                                        c.state.pc = p;
                                    }
                                },
                                0x10 | cond,
                                b1,
                            );
                            n += 1;
                        }
                    }
                }
            }
        }
        "JUN" => {
            for h in 0..16u8 {
                for b1 in 0..=255u8 {
                    push(rng, &|_: &mut Case| {}, 0x40 | h, b1);
                }
            }
        }
        "JMS" => {
            for h in 0..16u8 {
                for b1 in 0..=255u8 {
                    let sps: Vec<u8> = if full_r {
                        vec![0, 1, 2]
                    } else {
                        vec![((usize::from(h) * 256 + usize::from(b1)) % 3) as u8]
                    };
                    for sp in sps {
                        push(rng, &|c: &mut Case| c.state.stack_ptr = sp, 0x50 | h, b1);
                    }
                }
            }
        }
        other => panic!("no footprint for {other}"),
    }
    out
}

fn rng_byte(n: usize) -> u8 {
    (n.wrapping_mul(37)) as u8
}

/// Cases drawn at random: any state, any byte of the class, any `byte1`.
pub fn random_cases(class: &str, w: usize, n: usize, rng: &mut Rng) -> Vec<Case> {
    let bytes = classes().into_iter().find(|c| c.0 == class).unwrap().1;
    (0..n)
        .map(|_| {
            let b0 = bytes[rng.below(bytes.len() as u64) as usize];
            let b1 = rng.next() as u8;
            let mut c = random_case(rng, w, b0, b1);
            // One time in eight, sit on an edge of the address space.
            if rng.below(8) == 0 {
                c.state.pc = EDGE_PCS[rng.below(EDGE_PCS.len() as u64) as usize] & ((1 << w) - 1);
            }
            c
        })
        .collect()
}

/// The architectural state of the Ingot-4 netlist, read from its flip-flops.
pub fn arch(cpu: &ingot4_netlist::TopCpu) -> ArchState {
    let s = cpu.state();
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
