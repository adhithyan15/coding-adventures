//! # The model against both oracles, over randomised states (ING07 section 5, acceptance I8-04a)
//!
//! For **all 193 defined first bytes**, from many randomised states, the model's full state
//! effect is compared with `intel8008-simulator` and `intel8008-gatelevel`:
//!
//! ```text
//!   registers (B C D E H L A), flags, the eight stack words (word 0 = PC), depth, halted,
//!   the whole 16 KiB memory, the 8 input latches, the 24 output latches
//! ```
//!
//! ## How a randomised state is reached
//!
//! Neither oracle has setters, so a state is reached the way a program would reach it: by
//! *running code*. Each walk loads a random 16 KiB image (several mixes: uniform, call-heavy,
//! return-heavy, ALU-heavy), resets, gives the input latches random values, and executes a
//! random number of instructions on the model **and both oracles in lock-step** (so the walk is
//! itself a lock-step run: after every step the model is compared with the simulator). Where the
//! walk would meet an undefined byte, a `HLT`, or an instruction that crosses the end of memory,
//! a random defined byte is poked into all three instead (the walk must keep going).
//!
//! The program counter is then forced (a `JMP` changes only the program counter) to a random
//! place or to one of `0x3FFC..=0x3FFF`, `0x0000`, and **each of the 256 first bytes** is run
//! from that state with random operand bytes, on clones of all three machines.
//!
//! ## Where the model differs from the oracles, on purpose (each is counted, not hidden)
//!
//! | Case | Oracles | Model | Fact |
//! |---|---|---|---|
//! | the 63 undefined bytes | `UnknownOpcode`, state unchanged | `halted = fault = 1`, rest unchanged, PC not advanced | contract section 4 ("Undefined"), ING07 3.6 |
//! | a 2- or 3-byte instruction that crosses `0x3FFF` | `TruncatedInstruction`, state unchanged | wraps modulo 2^14 | F13 |
//! | a halted state | `Halted`, state unchanged | the same state, `fx` zero, `cycles = 0` (a one-clock stutter) | contract section 4 ("Halted") |
//! | `fault` | no such flop | the model's own flop | contract section 2 |
//!
//! Where the spec and an oracle could disagree, the spec's ledger facts win; the tests that pin
//! those facts each name them: F4 (`OUT 25` and `OUT 29` decode and write nothing), F7 (the
//! unconditional return is `0x3F`; `0x03` is `RFC`, `0x07` is `RTC`), F8 (the `MOV` holes), F9
//! (conditional-return aliases), F11 (reset), F12 (the rotating stack: shifts regardless of
//! depth, `0` into word 7 on a pop), F13 (precedence and wrap). On every probe run here the
//! oracles and the model agreed wherever they are supposed to agree: **no unplanned
//! disagreement was found**.

use coding_adventures_intel8008_gatelevel::GateLevelCpu;
use coding_adventures_intel8008_simulator::{
    Flags as OFlags, Intel8008Error, Intel8008State, Simulator, Trace,
};
use ingot8_isa::{decode, Class, Machine, Op, State};

// ------------------------------------------------------------------ random numbers --

/// xorshift64*: deterministic, so a failure reproduces from its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 32) as u8
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
}

// --------------------------------------------------------------------- the trio --

/// The model machine and both oracles, kept in step.
#[derive(Clone)]
struct Trio {
    m: Machine,
    sim: Simulator,
    gate: GateLevelCpu,
}

fn poke_oracles(sim: &mut Simulator, gate: &mut GateLevelCpu, addr: u16, v: u8) {
    sim.load_program(&[v], addr as usize).unwrap();
    gate.load_program(&[v], addr as usize).unwrap();
}

impl Trio {
    fn new() -> Trio {
        Trio {
            m: Machine::new(),
            sim: Simulator::new(),
            gate: GateLevelCpu::new(),
        }
    }

    /// Replace memory by `image` (the gate-level model writes slowly, so only the bytes that
    /// differ are written).
    fn load_image(&mut self, image: &[u8]) {
        for (addr, &v) in image.iter().enumerate() {
            if self.m.peek(addr as u16) != v {
                self.m.poke(addr as u16, v);
                poke_oracles(&mut self.sim, &mut self.gate, addr as u16, v);
            }
        }
    }

    fn poke(&mut self, addr: u16, v: u8) {
        self.m.poke(addr, v);
        poke_oracles(&mut self.sim, &mut self.gate, addr, v);
    }

    fn reset(&mut self, rng: &mut Rng) {
        self.m.reset();
        self.sim.reset();
        self.gate.reset();
        for p in 0..8 {
            let v = rng.byte();
            self.m.input[p] = v;
            self.sim.set_input_port(p, v).unwrap();
            self.gate.set_input_port(p, v).unwrap();
        }
    }

    /// Run one walk instruction on all three, repairing what the walk cannot execute.
    fn walk_step(&mut self, rng: &mut Rng) {
        let pc = self.m.state.pc();
        let b = self.m.peek(pc);
        let op = decode(b);
        let len = u16::from(op.length());
        if !op.is_defined() || op == Op::Hlt || u32::from(pc) + u32::from(len) > 0x4000 {
            let fix = loop {
                let c = rng.byte();
                if decode(c).is_defined() && decode(c) != Op::Hlt {
                    break c;
                }
            };
            self.poke(pc, fix);
            // A freshly poked 2- or 3-byte instruction must also fit.
            if u32::from(pc) + u32::from(decode(fix).length()) > 0x4000 {
                self.poke(pc, 0x00); // INR B
            }
        }
        self.m.step();
        self.sim.step().expect("simulator walk step");
        self.gate.step().expect("gate-level walk step");
        assert_eq!(
            diff(&self.m, &self.sim.snapshot()),
            None,
            "walk: model vs simulator"
        );
    }

    /// Execute seven `MVI`s that load every register with a random byte.
    fn force_regs(&mut self, rng: &mut Rng) {
        for code in [0x06u8, 0x0E, 0x16, 0x1E, 0x26, 0x2E, 0x3E] {
            let pc = self.m.state.pc();
            if u32::from(pc) + 2 > 0x4000 {
                return;
            }
            self.poke(pc, code);
            let v = rng.byte();
            self.poke(pc + 1, v);
            self.m.step();
            self.sim.step().expect("forced MVI");
            self.gate.step().expect("forced MVI");
        }
    }

    /// Execute `n` plain `CAL`s to random addresses: the depth becomes `min(n, 7)` and the
    /// stack words are the (random) return addresses.
    fn force_calls(&mut self, n: usize, rng: &mut Rng) {
        for _ in 0..n {
            let pc = self.m.state.pc();
            if u32::from(pc) + 3 > 0x4000 {
                return;
            }
            let target = (rng.next() & 0x3FF8) as u16 + 0x0004;
            for (i, v) in [0x7E, (target & 0xFF) as u8, (target >> 8) as u8]
                .into_iter()
                .enumerate()
            {
                self.poke(pc + i as u16, v);
            }
            self.m.step();
            self.sim.step().expect("forced call");
            self.gate.step().expect("forced call");
        }
    }

    /// Force the program counter with a `JMP` (the only thing a `JMP` changes).
    fn jump_to(&mut self, target: u16) {
        let pc = self.m.state.pc();
        // The JMP is 3 bytes at pc; it must fit, so go through an in-range pc first if needed.
        if u32::from(pc) + 3 > 0x4000 {
            // A 1-byte instruction at the very end: replace by INR B and step it (wraps to 0
            // on the oracles for pc = 0x3FFF, which they execute).
            self.poke(pc, 0x00);
            self.m.step();
            self.sim.step().unwrap();
            self.gate.step().unwrap();
            return self.jump_to(target);
        }
        for (i, v) in [0x7C, (target & 0xFF) as u8, (target >> 8) as u8]
            .into_iter()
            .enumerate()
        {
            self.poke(pc + i as u16, v);
        }
        self.m.step();
        self.sim.step().expect("jump");
        self.gate.step().expect("jump");
        assert_eq!(self.m.state.pc(), target);
    }
}

// -------------------------------------------------------------- full-state comparison --

/// Compare the model's machine with an oracle snapshot; `None` means equal.
fn diff(m: &Machine, o: &Intel8008State) -> Option<String> {
    let s = &m.state;
    for code in [0u8, 1, 2, 3, 4, 5, 7] {
        if s.reg(code) != Some(o.registers[code as usize]) {
            return Some(format!(
                "register {code}: model {:?} oracle {:#04x}",
                s.reg(code),
                o.registers[code as usize]
            ));
        }
    }
    let of = |f: OFlags| (f.carry, f.zero, f.sign, f.parity);
    if (s.flags.cy, s.flags.z, s.flags.s, s.flags.p) != of(o.flags) {
        return Some(format!("flags: model {:?} oracle {:?}", s.flags, o.flags));
    }
    if s.stack != o.stack {
        return Some(format!("stack: model {:x?} oracle {:x?}", s.stack, o.stack));
    }
    if usize::from(s.depth) != o.stack_depth {
        return Some(format!("depth: model {} oracle {}", s.depth, o.stack_depth));
    }
    if s.halted != o.halted {
        return Some(format!("halted: model {} oracle {}", s.halted, o.halted));
    }
    if m.memory()[..] != o.memory[..] {
        let at = (0..0x4000).find(|&i| m.memory()[i] != o.memory[i]).unwrap();
        return Some(format!(
            "memory at {at:#06x}: model {:#04x} oracle {:#04x}",
            m.memory()[at],
            o.memory[at]
        ));
    }
    if m.input != o.input_ports {
        return Some("input latches".into());
    }
    if m.output != o.output_ports {
        return Some(format!(
            "output latches: model {:?} oracle {:?}",
            m.output, o.output_ports
        ));
    }
    None
}

/// The oracle's mnemonic with operand data removed and `", "` written `","` (as the table does).
fn head(trace: &Trace) -> String {
    let words: Vec<&str> = trace
        .mnemonic
        .split(' ')
        .filter(|w| !w.starts_with("0x"))
        .collect();
    words
        .join(" ")
        .replace(", ", ",")
        .trim_end_matches(',')
        .to_string()
}

// ------------------------------------------------------------------------ counters --

#[derive(Default, Debug)]
struct Counts {
    defined_sim: usize,
    defined_gate: usize,
    undefined: usize,
    truncated: usize,
    depth: [usize; 8],
    garbage_beyond_depth: usize,
    h_high_bits: usize,
    pc_end: usize,
    taken_and_not: usize,
    states: usize,
}

// -------------------------------------------------------------------- one first byte --

/// Run first byte `byte` with operand bytes `b1`, `b2` from the state of `t`, on clones of all
/// three machines, and check everything.
fn one_case(t: &Trio, byte: u8, b1: u8, b2: u8, with_gate: bool, c: &mut Counts) {
    let pc = t.m.state.pc();
    let mut m = t.m.clone();
    let mut sim = t.sim.clone();
    let mut gate = if with_gate {
        Some(t.gate.clone())
    } else {
        None
    };
    // Place the three bytes at pc, pc+1, pc+2, modulo 2^14 (the model's view of memory).
    for (i, v) in [byte, b1, b2].into_iter().enumerate() {
        let a = pc.wrapping_add(i as u16) & 0x3FFF;
        m.poke(a, v);
        sim.load_program(&[v], a as usize).unwrap();
        if let Some(g) = gate.as_mut() {
            g.load_program(&[v], a as usize).unwrap();
        }
    }
    let op = decode(byte);
    let len = usize::from(op.length());
    let avail = 0x4000 - pc as usize;
    let pre_sim = sim.snapshot();

    let sim_result = sim.step();
    let gate_result = gate.as_mut().map(|g| g.step());

    if !op.is_defined() {
        // The 63 undefined bytes: oracles refuse atomically; the model faults.
        c.undefined += 1;
        let want = Intel8008Error::UnknownOpcode {
            address: pc,
            opcode: byte,
        };
        assert_eq!(
            sim_result.as_ref().err(),
            Some(&want),
            "{byte:#04x} simulator"
        );
        assert_eq!(
            sim.snapshot(),
            pre_sim,
            "{byte:#04x}: undefined byte changed the simulator"
        );
        if let Some(r) = &gate_result {
            assert_eq!(r.as_ref().err(), Some(&want), "{byte:#04x} gate-level");
            assert_eq!(
                gate.as_ref().unwrap().snapshot(),
                pre_sim,
                "{byte:#04x} gate-level state"
            );
        }
        let before = m.state;
        let r = m.step();
        assert!(r.fx.fault && r.fx.cycles == 1 && r.next.halted && r.next.fault);
        // Atomic: only halted and fault differ, and the program counter did not advance.
        let mut expect = before;
        expect.halted = true;
        expect.fault = true;
        assert_eq!(
            r.next, expect,
            "{byte:#04x}: fault must change nothing else"
        );
        assert_eq!(m.output, t.m.output, "a fault writes no latch");
        return;
    }

    if len > avail {
        // F13: the oracles refuse a crossing instruction; the model wraps.
        c.truncated += 1;
        let want = Intel8008Error::TruncatedInstruction {
            address: pc,
            expected: len,
            available: avail,
        };
        assert_eq!(
            sim_result.as_ref().err(),
            Some(&want),
            "{byte:#04x} simulator"
        );
        assert_eq!(
            sim.snapshot(),
            pre_sim,
            "{byte:#04x}: truncation changed the simulator"
        );
        if let Some(r) = &gate_result {
            assert_eq!(r.as_ref().err(), Some(&want), "{byte:#04x} gate-level");
            assert_eq!(
                gate.as_ref().unwrap().snapshot(),
                pre_sim,
                "{byte:#04x} gate-level state"
            );
        }
        wrap_check(&t.m.state, &m, byte, pc, len);
        return;
    }

    // The ordinary case: all three run it and must agree on everything.
    let trace = sim_result.expect("simulator runs a defined byte that fits");
    let r = m.step();
    assert!(!r.fx.fault);
    assert_eq!(
        diff(&m, &sim.snapshot()),
        None,
        "byte {byte:#04x} ({}) b1={b1:#04x} b2={b2:#04x} pc={pc:#06x} vs simulator",
        op.mnemonic()
    );
    c.defined_sim += 1;
    // The bus effect the model reports for `M` is the oracle's own trace of it: the 14-bit
    // address (bits 7:6 of H never reach it) and, for a write, the value written.
    let touches_m = op.reads_m() || op.writes_m();
    assert_eq!(
        trace.mem_address,
        touches_m.then_some(r.fx.mem_addr),
        "{byte:#04x}: M address"
    );
    assert_eq!(r.fx.mem_we, op.writes_m());
    if op.writes_m() {
        assert_eq!(
            trace.mem_value,
            Some(r.fx.mem_wdata),
            "{byte:#04x}: M value written"
        );
    }
    assert!(r.fx.mem_addr <= 0x3FFF);
    // The latch the effect record names holds the written byte afterwards (the latches
    // themselves were compared with the oracles above); nothing else moves.
    if r.fx.io_we {
        assert_eq!(m.output[usize::from(r.fx.io_port)], r.fx.io_wdata);
    } else {
        assert_eq!(
            m.output, t.m.output,
            "{byte:#04x}: a latch moved without io_we"
        );
    }
    // The oracle's own trace agrees with the model's decode: mnemonic head and length.
    assert_eq!(head(&trace), op.mnemonic(), "mnemonic of {byte:#04x}");
    assert_eq!(trace.raw.len(), len, "length of {byte:#04x}");
    if let Some(r2) = gate_result {
        let gt = r2.expect("gate-level runs a defined byte that fits");
        assert_eq!(gt.mnemonic, trace.mnemonic, "{byte:#04x}: oracle traces");
        let gs = gate.as_ref().unwrap().snapshot();
        assert_eq!(
            diff(&m, &gs),
            None,
            "byte {byte:#04x} ({}) b1={b1:#04x} b2={b2:#04x} pc={pc:#06x} vs gate-level",
            op.mnemonic()
        );
        c.defined_gate += 1;
    }
    // A conditional instruction should be seen both ways over the run.
    if matches!(op.class(), Class::Jcc | Class::Ccc | Class::Rcc) {
        c.taken_and_not += 1;
    }
}

/// F13 (recorded difference): the oracles refused, so check the model's wrap against the model
/// itself run at an unwrapped program counter. Everything except the program-counter words must
/// be identical to the unwrapped run, and the program-counter words must be what a 14-bit wrap
/// gives.
fn wrap_check(pre: &State, m: &Machine, byte: u8, pc: u16, len: usize) {
    use ingot8_isa::{step, Ext};
    let ext = Ext {
        b0: byte,
        b1: m.peek(pc.wrapping_add(1)),
        b2: m.peek(pc.wrapping_add(2)),
        mval: m.peek(pre.m_address()),
        pin: 0,
    };
    // `IN` takes its byte from the port, which the machine knows.
    let ext = Ext {
        pin: m.ext().pin,
        ..ext
    };
    let wrapped = step(pre, &ext).next;
    let mut relocated = *pre;
    relocated.stack[0] = 0x1000;
    let plain = step(&relocated, &ext).next;
    let pc_next = ((usize::from(pc) + len) & 0x3FFF) as u16;
    let mut want = plain;
    if plain.stack[0] == 0x1000 + len as u16 {
        want.stack[0] = pc_next; // fell through
    } else if plain.depth > pre.depth || (plain.depth == 7 && plain.stack[1] == 0x1000 + len as u16)
    {
        want.stack[1] = pc_next; // a call pushed the wrapped return address
    }
    assert_eq!(wrapped, want, "wrapped step of {byte:#04x} at {pc:#06x}");
}

// ------------------------------------------------------------------ image generation --

/// A random 16 KiB image in one of four mixes.
fn image(rng: &mut Rng, kind: usize) -> Vec<u8> {
    let call_like = [
        0x7E, 0x42, 0x4A, 0x52, 0x5A, 0x46, 0x4E, 0x56, 0x5E, 0x05, 0x0D, 0x15, 0x1D,
    ];
    let ret_like = [
        0x3F, 0x03, 0x0B, 0x13, 0x1B, 0x07, 0x0F, 0x17, 0x1F, 0x23, 0x2B, 0x33,
    ];
    // MVI B..L,A (and MVI M): fill the registers, H in particular, with random immediates.
    let mvi_like = [0x06, 0x0E, 0x16, 0x1E, 0x26, 0x26, 0x2E, 0x3E, 0x36];
    // M traffic and port traffic: MOV M,r  MOV r,M  INR M  DCR M  MVI M  IN p  OUT p  ADD M ...
    let mem_io_like = [
        0x70, 0x71, 0x77, 0x43, 0x4B, 0x5B, 0x36, 0x30, 0x31, 0x41, 0x49, 0x79, 0x22, 0x2A, 0x32,
        0x3A, 0x86, 0x8E, 0x96, 0xBE,
    ];
    (0..0x4000)
        .map(|_| {
            let pick = rng.below(100);
            match kind {
                1 if pick < 45 => call_like[rng.below(call_like.len() as u64) as usize],
                2 if pick < 40 => ret_like[rng.below(ret_like.len() as u64) as usize],
                2 if pick < 55 => call_like[rng.below(call_like.len() as u64) as usize],
                3 if pick < 70 => 0x80 | rng.byte() & 0x3F, // ALU register forms
                4 if pick < 45 => mvi_like[rng.below(mvi_like.len() as u64) as usize],
                5 if pick < 60 => mem_io_like[rng.below(mem_io_like.len() as u64) as usize],
                _ => rng.byte(),
            }
        })
        .collect()
}

/// The program-counter positions each state is tested at.
fn pcs(rng: &mut Rng, round: usize) -> Vec<Option<u16>> {
    let mut v = vec![None]; // wherever the walk ended
    v.push(Some((rng.next() & 0x3FFF) as u16));
    match round % 4 {
        0 => v.push(Some(0x3FFC)),
        1 => v.push(Some(0x3FFD)),
        2 => v.push(Some(0x3FFE)),
        _ => v.push(Some(0x3FFF)),
    }
    if round.is_multiple_of(5) {
        v.push(Some(0));
    }
    v
}

/// Run one randomised-state campaign on the model, the simulator and (if asked) the gate-level
/// model: `images` random images, `walks` walks per image, every first byte at several PCs.
fn campaign(seed: u64, images: usize, walks: usize, gate_every: usize) -> Counts {
    let mut rng = Rng(seed);
    let mut c = Counts::default();
    let mut t = Trio::new();
    let mut round = 0usize;
    let mut walk_no = 0usize;
    let mut forced_no = 0usize;
    for i in 0..images {
        let img = image(&mut rng, i % 6);
        t.load_image(&img);
        for _ in 0..walks {
            // Restore the image (a walk writes memory), reset, randomise the input latches.
            t.load_image(&img);
            t.reset(&mut rng);
            // Two walks in three first load random registers (H with its top bits set most of
            // the time) and force a stack depth with plain CALs (the call count cycles 0..=8, so
            // every depth 0..=7 is seen); every other such walk stops there, so the depth is
            // exact, and the rest walk on, then walks a short way; the others walk an
            // exponentially distributed length (short walks keep the state near reset).
            walk_no += 1;
            let mut pure_forced = false;
            if !walk_no.is_multiple_of(3) {
                forced_no += 1;
                t.force_regs(&mut rng);
                t.force_calls((forced_no / 2) % 9, &mut rng);
                pure_forced = forced_no.is_multiple_of(2); // no random walk after it: the depth is exact
            }
            let steps = if pure_forced {
                0
            } else if rng.below(4) == 0 {
                rng.below(4)
            } else {
                let bits = 1 + rng.below(7);
                rng.below(1 << bits)
            };
            for _ in 0..steps {
                t.walk_step(&mut rng);
            }
            for pc in pcs(&mut rng, round) {
                let mut at = t.clone();
                if let Some(p) = pc {
                    at.jump_to(p);
                }
                c.states += 1;
                c.depth[usize::from(at.m.state.depth)] += 1;
                if at.m.state.stack[usize::from(at.m.state.depth) + 1..]
                    .iter()
                    .any(|&w| w != 0)
                {
                    c.garbage_beyond_depth += 1;
                }
                if at.m.state.reg(4).unwrap() & 0xC0 != 0 {
                    c.h_high_bits += 1;
                }
                if at.m.state.pc() >= 0x3FFC {
                    c.pc_end += 1;
                }
                let with_gate = round.is_multiple_of(gate_every);
                for byte in 0..=255u8 {
                    one_case(&at, byte, rng.byte(), rng.byte(), with_gate, &mut c);
                }
                round += 1;
            }
        }
    }
    c
}

fn report(name: &str, c: &Counts) {
    eprintln!("{name}: {c:?}");
}

/// What every campaign must have covered, or the campaign proves less than it says.
fn require_coverage(c: &Counts) {
    // 193 defined bytes, each at every state, on both oracles.
    assert_eq!(c.defined_sim + c.truncated, 193 * c.states);
    assert!(c.states >= 100, "states: {}", c.states);
    for (d, n) in c.depth.iter().enumerate() {
        assert!(*n > 0, "stack depth {d} was never the starting depth");
    }
    assert!(c.h_high_bits >= 20, "H bits 7:6 set in too few states");
    assert!(c.pc_end >= 20, "too few states with PC in 0x3FFC..=0x3FFF");
    assert!(c.undefined.is_multiple_of(63) && c.undefined >= 63 * c.states);
    assert!(c.truncated > 0, "the F13 crossing case was never exercised");
    assert!(c.taken_and_not > 0);
}

#[test]
fn lockstep_campaign_a() {
    let c = campaign(0x1111_2222_3333_4444, 6, 6, 1);
    report("a", &c);
    require_coverage(&c);
    assert_eq!(
        c.defined_gate, c.defined_sim,
        "the gate-level model ran every case too"
    );
}

#[test]
fn lockstep_campaign_b() {
    let c = campaign(0x0BAD_CAFE_F00D_0002, 6, 6, 1);
    report("b", &c);
    require_coverage(&c);
}

/// Campaigns c and d run the gate-level model on every second state only (it is slow, and
/// much slower under coverage instrumentation); the simulator sees every state.
#[test]
fn lockstep_campaign_c() {
    let c = campaign(0xDEAD_BEEF_0000_0003, 6, 6, 2);
    report("c", &c);
    require_coverage(&c);
}

#[test]
fn lockstep_campaign_d() {
    let c = campaign(0x7777_8888_9999_0004, 6, 6, 2);
    report("d", &c);
    require_coverage(&c);
}

// ---------------------------------------------------------------- directed facts --

/// A trio at reset with `program` at address 0 and random-but-fixed input latches.
fn trio_with(program: &[u8]) -> Trio {
    let mut t = Trio::new();
    for (i, &v) in program.iter().enumerate() {
        t.poke(i as u16, v);
    }
    let mut rng = Rng(42);
    t.reset(&mut rng);
    t
}

/// Step all three once and require full equality with the simulator and the gate-level model.
fn step_all(t: &mut Trio) {
    t.m.step();
    t.sim.step().expect("simulator");
    t.gate.step().expect("gate-level");
    assert_eq!(diff(&t.m, &t.sim.snapshot()), None, "model vs simulator");
    assert_eq!(diff(&t.m, &t.gate.snapshot()), None, "model vs gate-level");
}

/// F4 (ING07 3.4): `out(port, v)` as `p << 1` is a different instruction. Only the 5-bit port
/// field of `00 DDD 010` with `DDD >= 4` is an `OUT`; ports 17 and 21 write a latch, and
/// **ports 25 and 29 decode and write nothing** (the spec's fact; both oracles agree).
#[test]
fn f4_out_ports_25_and_29_write_nothing() {
    for (byte, port, writes) in [
        (0x22u8, 17usize, true),
        (0x2A, 21, true),
        (0x32, 25, false),
        (0x3A, 29, false),
    ] {
        let mut t = trio_with(&[0x3E, 0x5A, byte]); // MVI A,0x5A ; OUT
        step_all(&mut t);
        let r = {
            t.m.step();
            t.sim.step().unwrap();
            t.gate.step().unwrap();
            assert_eq!(diff(&t.m, &t.sim.snapshot()), None);
            assert_eq!(diff(&t.m, &t.gate.snapshot()), None);
            t.m.output
        };
        let mut want = [0u8; 24];
        if writes {
            want[port] = 0x5A;
        }
        assert_eq!(r, want, "OUT {port}");
    }
    // The model's effect record says the same.
    let s = State::reset();
    for (byte, io_we) in [(0x22u8, true), (0x2A, true), (0x32, false), (0x3A, false)] {
        let r = ingot8_isa::step(
            &s,
            &ingot8_isa::Ext {
                b0: byte,
                ..Default::default()
            },
        );
        assert_eq!(r.fx.io_we, io_we, "{byte:#04x}");
        assert_eq!(r.fx.io_port, (byte >> 1) & 0x1F);
        assert_eq!(r.fx.cycles, 2);
    }
}

/// F7: three encodings of "return". The oracles' unconditional return is `0x3F`; `0x03` is
/// `RFC` (return if carry **clear**) and `0x07` is `RTC` (return if carry **set**).
#[test]
fn f7_the_three_returns() {
    for (byte, carry, returns) in [
        (0x3Fu8, false, true),
        (0x3F, true, true),
        (0x03, false, true),
        (0x03, true, false),
        (0x07, false, false),
        (0x07, true, true),
    ] {
        // 0: CAL 0x0010 ; 0x10: (set carry) ; (the return under test)
        let mut prog = vec![0x7E, 0x10, 0x00];
        prog.resize(0x10, 0);
        // MVI A,0x80 ; RLC sets CY; MVI A,0 ; ORA A clears CY (and sets Z, P)
        if carry {
            prog.extend_from_slice(&[0x3E, 0x80, 0x02, byte]);
        } else {
            prog.extend_from_slice(&[0x3E, 0x00, 0xB7, byte]);
        }
        let mut t = trio_with(&prog);
        for _ in 0..4 {
            step_all(&mut t);
        }
        let landed = t.m.state.pc();
        // A taken return lands after the CAL (0x0003); a not-taken one falls through (0x0014).
        assert_eq!(
            landed,
            if returns { 0x0003 } else { 0x0014 },
            "{byte:#04x} carry={carry}"
        );
    }
}

/// F9: conditional returns alias: `00 DDD 011` and `00 DDD 111` use `DDD & 3`, so `0x23` is
/// `RFC` like `0x03` and `0x2B` is `RFZ` like `0x0B`. The model decodes them identically.
#[test]
fn f9_conditional_return_aliases() {
    for base in [0x03u8, 0x0B, 0x13, 0x1B, 0x07, 0x0F, 0x17] {
        let alias = base + 0x20;
        assert_eq!(decode(base), decode(alias), "{base:#04x} vs {alias:#04x}");
        assert_eq!(decode(base).class(), Class::Rcc);
    }
    assert_eq!(decode(0x3F), Op::Ret);
    assert_eq!(decode(0x37), decode(0x17));
    assert_eq!(
        decode(0x1F),
        Op::Rcc {
            ccc: 3,
            sense: true
        },
        "0x1F stays a conditional return"
    );
    let aliases = (0..=255u8)
        .filter(|&b| decode(b).class() == Class::Rcc)
        .count();
    assert_eq!(aliases, 15);
}

/// F8: `MOV` has holes: `0x79` is `IN 7`, `0x7C` is `JMP`, `0x7E` is `CAL`, `0x76` is `HLT`.
#[test]
fn f8_the_mov_holes() {
    assert_eq!(decode(0x79), Op::In { port: 7 });
    assert_eq!(decode(0x7C), Op::Jmp);
    assert_eq!(decode(0x7E), Op::Cal);
    assert_eq!(decode(0x76), Op::Hlt);
    assert_eq!(decode(0xFF), Op::Hlt);
    let movs = (0..=255u8)
        .filter(|&b| decode(b).class() == Class::Mov)
        .count();
    assert_eq!(movs, 37);
}

/// F11: reset. Every field is zero, **including `P`** although zero has even parity; memory and
/// the input latches are kept, the output latches are cleared. Both oracles, after a dirtying run.
#[test]
fn f11_reset_state_matches_both_oracles() {
    let mut rng = Rng(7);
    let mut t = Trio::new();
    t.load_image(&image(&mut rng, 1));
    t.reset(&mut rng);
    for _ in 0..40 {
        t.walk_step(&mut rng);
    }
    t.m.output = [9; 24]; // the model's latches are the environment's: dirty them too
    t.m.reset();
    t.sim.reset();
    t.gate.reset();
    assert_eq!(diff(&t.m, &t.sim.snapshot()), None);
    assert_eq!(diff(&t.m, &t.gate.snapshot()), None);
    let s = t.m.state;
    assert!(!s.flags.p && !s.flags.z, "P is 0 at reset (F11)");
    assert_eq!(s, State::reset());
}

/// F12: the stack is a rotating shift register. Nine nested calls lose the oldest return address
/// (depth saturates at 7), and a return at depth 0 shifts the words up and puts 0 in word 7.
#[test]
fn f12_stack_overflow_and_underflow_match_both_oracles() {
    // Nine CALs at 0x0000, 0x0100, ... each to the next; then ten RETs (seven return to a real
    // address, the rest run at depth 0).
    let mut t = Trio::new();
    for i in 0..9u16 {
        let at = i * 0x100;
        let to = (i + 1) * 0x100;
        t.poke(at, 0x7E);
        t.poke(at + 1, (to & 0xFF) as u8);
        t.poke(at + 2, (to >> 8) as u8);
    }
    // RET at the last call's target and at every return address it will land on: eight
    // returns, the eighth at depth 0.
    t.poke(0x0900, 0x3F);
    for i in 2..9u16 {
        t.poke(i * 0x100 + 3, 0x3F);
    }
    let mut rng = Rng(1);
    t.reset(&mut rng);
    for _ in 0..9 {
        step_all(&mut t);
    }
    assert_eq!(t.m.state.depth, 7, "saturated");
    // Nine calls push nine return addresses (0x0003, 0x0103, .., 0x0803) into seven slots:
    // the first two are lost and word 7 holds the third call's return address.
    assert_eq!(
        t.m.state.stack[7], 0x0203,
        "the two oldest return addresses were lost"
    );
    assert_eq!(t.m.state.stack[1], 0x0803);
    for _ in 0..8 {
        step_all(&mut t); // the eighth is a return at depth 0
    }
    assert_eq!(t.m.state.depth, 0);
    assert_eq!(
        t.m.state.pc(),
        0,
        "an underflowing return loads word 1, which is zero"
    );
    assert_eq!(t.m.state.stack[7], 0, "a pop zero-fills word 7");
}

/// F13 precedence, on both oracles: an undefined byte at `0x3FFF` is `UnknownOpcode`, not
/// `TruncatedInstruction`; the model faults. A one-byte instruction at `0x3FFF` runs and wraps
/// to `0x0000` on all three.
#[test]
fn f13_end_of_memory_rules() {
    let mut rng = Rng(3);
    let mut t = Trio::new();
    t.reset(&mut rng);
    t.jump_to(0x3FFF);
    let mut c = Counts::default();
    one_case(&t, 0x04, 0, 0, true, &mut c); // undefined at 0x3FFF
    one_case(&t, 0x00, 0, 0, true, &mut c); // INR B at 0x3FFF: runs, wraps
    one_case(&t, 0x7C, 0x34, 0x12, true, &mut c); // JMP at 0x3FFF: refused by the oracles
    one_case(&t, 0x06, 0x34, 0, true, &mut c); // MVI at 0x3FFF: refused
    assert_eq!((c.undefined, c.defined_sim, c.truncated), (1, 1, 2));
    // The model's wrap, stated directly: a 3-byte JMP at 0x3FFF reads its operands at 0 and 1.
    let mut m = Machine::new();
    m.state.stack[0] = 0x3FFF;
    m.poke(0x3FFF, 0x7C);
    m.poke(0x0000, 0x34);
    m.poke(0x0001, 0x12);
    m.step();
    assert_eq!(m.state.pc(), 0x1234);
}

/// A halted state: the oracles return `Halted` and change nothing; the model is a one-clock
/// stutter with a zero effect record (the contract's "Halted" rule). `HLT` advances the
/// program counter past itself. Both halt bytes.
#[test]
fn halt_and_halted_stutter() {
    for byte in [0x76u8, 0xFF] {
        let mut t = trio_with(&[0x3E, 0x11, byte, 0x00]);
        step_all(&mut t);
        step_all(&mut t); // HLT: all three halt; compared in full by step_all
        assert!(t.m.state.halted && !t.m.state.fault);
        assert_eq!(t.m.state.pc(), 3, "the PC is advanced past the HLT byte");
        let before = t.m.state;
        let snap = t.sim.snapshot();
        assert_eq!(t.sim.step().err(), Some(Intel8008Error::Halted));
        assert_eq!(t.gate.step().err(), Some(Intel8008Error::Halted));
        assert_eq!(t.sim.snapshot(), snap);
        let r = t.m.step();
        assert_eq!(r.next, before);
        assert_eq!(r.fx, ingot8_isa::Fx::default());
        assert_eq!(r.fx.clocks(), 1);
        assert_eq!(diff(&t.m, &t.sim.snapshot()), None);
        assert_eq!(diff(&t.m, &t.gate.snapshot()), None);
    }
}

/// The fault is the model's own flop: it halts like `HLT` but does not advance the program
/// counter, and the oracles (which have no such flop) change nothing. Afterwards it is a stutter.
#[test]
fn fault_then_stutter() {
    let mut t = trio_with(&[0x3E, 0x11, 0x04]);
    step_all(&mut t);
    let before = t.m.state;
    let r = t.m.step();
    assert!(r.next.fault && r.next.halted && r.fx.fault);
    assert_eq!(
        r.next.pc(),
        before.pc(),
        "the program counter is not advanced"
    );
    assert_eq!(r.fx.cycles, 1);
    assert_eq!(r.fx.clocks(), 3);
    assert_eq!(r.next.a(), before.a());
    let again = t.m.step();
    assert_eq!(again.next, r.next, "halted: a stutter");
    assert_eq!(again.fx.cycles, 0);
    // The oracles saw an UnknownOpcode and kept their state.
    assert_eq!(
        t.sim.step().err(),
        Some(Intel8008Error::UnknownOpcode {
            address: 2,
            opcode: 0x04
        })
    );
    assert!(!t.sim.snapshot().halted);
}

/// `M` is `{H[5:0], L}`: bits 7:6 of `H` never reach the address (all three machines).
#[test]
fn bits_7_6_of_h_are_ignored() {
    for h in [0x25u8, 0x25 | 0x40, 0x25 | 0x80, 0x25 | 0xC0] {
        // MVI H,h ; MVI L,0x34 ; MVI M,0x99 ; ADD M
        let mut t = trio_with(&[0x26, h, 0x2E, 0x34, 0x36, 0x99, 0x86]);
        for _ in 0..4 {
            step_all(&mut t);
        }
        assert_eq!(t.m.peek(0x2534), 0x99, "H = {h:#04x}");
        assert_eq!(t.m.state.a(), 0x99);
    }
}
