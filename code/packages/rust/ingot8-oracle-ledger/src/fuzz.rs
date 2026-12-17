//! # The differential fuzz harness (slice I8-01b)
//!
//! Slice I8-01 pinned eight *specific* findings.  This module is the broad net: for **every one
//! of the 256 first bytes** it builds many starting states, runs the same instruction on both
//! oracles from the same state, and compares everything either of them can show.
//!
//! The evidence rung is honest and small: **exhaustive over the first byte, sampled over the
//! state**.  A clean run says "no difference was found in these states"; it does not say there
//! is none.
//!
//! ## Why the starting state has to be *built*, not set
//!
//! Neither oracle lets a caller poke a register, a flag or a stack word: the fields are private
//! and the only public mutators are `load_program`, `reset` and `set_input_port`.  (Editing an
//! oracle to add a setter is forbidden, ING00 section 8.)  So the state is reached the way a
//! real program reaches it, by running a short **scaffold** of ordinary instructions on both
//! machines:
//!
//! ```text
//!   address 0        JMP X0                      one jump away from the reset PC
//!   X0 .. X(k-1)     CAL X(i+1)                  k calls: each saves X(i)+3 on the stack
//!   Xk               RET            \            r returns walk back down the saved words,
//!   X(k-1)+3 ...     RET             }  r times  every landing pad holds one more RET
//!   landing pad      JMP C          /            (or X(k) itself holds JMP C when r = 0)
//!   C                OUT 17 / OUT 21, flag setup, MVI B C D E H L A, JMP P
//! ```
//!
//! * `k` calls and `r` returns give a stack **depth** `min(k,7) - r` (k up to 9 exercises the
//!   overflow of F12) and stack **words** that are the call sites plus 3.  With `k = r` the
//!   depth is 0 but the words above it are the leftovers of the shift register, the case a
//!   naive "depth 0 means everything is zero" model gets wrong.
//! * `ORI 0` after an `MVI A,v` sets `Z`, `S`, `P` from `v` and clears `CY`; `MVI A,0x80; RLC`
//!   then sets `CY` and touches nothing else.  So the **reachable flag states** are the ten
//!   `(Z,S,P)` triples some byte produces, times `CY`.  (`Z` with `S` set cannot exist; a state
//!   no program can reach is not a state the model has to agree on.)
//! * `OUT 17` and `OUT 21` are the only latches an instruction can write (F4, F10), so only
//!   those two output latches are randomised; the other 22 stay 0 and are still compared.
//! * The last scaffold instruction is `JMP P`, so the program counter can be anywhere,
//!   including `0x3FFC..=0x3FFF`.
//!
//! After the scaffold, the harness checks that **both** oracles hold exactly the state the plan
//! asked for (a harness bug or an oracle bug both stop the test here, with a message that says
//! which), scatters random bytes through memory, writes the instruction under test at the PC
//! (clipped at the end of memory, so an instruction can be truncated: F13) and steps once.
//!
//! ## Reproducibility
//!
//! Randomness is [`SplitMix64`], 20 lines, no dependency.  Every case has its own seed
//! ([`case_seed`]) derived from the run seed, the first byte and the case index, and every case
//! starts from zeroed memory and a `reset()`, so a failure can be replayed on its own from
//! `(seed, byte, index)`.

use crate::{Flags, Intel8008Error, Intel8008State, Oracle, Trace};

/// SplitMix64 (Steele, Lea, Flood 2014): a 64-bit counter plus a three-step mixer.
///
/// Each call adds the odd constant `0x9E3779B97F4A7C15` (the golden ratio times 2^64, which
/// visits every 64-bit value before repeating) and scrambles the sum with two xor-shift and
/// multiply rounds.  It is not cryptographic; it is tiny, fast and identical on every platform,
/// which is all a replayable test needs.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// A generator whose first output is a function of `seed` alone.
    pub fn new(seed: u64) -> Self {
        SplitMix64 { state: seed }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A byte (the high bits of a draw, which are the best mixed).
    pub fn byte(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    /// A value in `0..n` (`n > 0`).  Plain modulo: the bias is below 2^-50 for the tiny `n` used.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    /// A fair coin.
    pub fn coin(&mut self) -> bool {
        self.next_u64() >> 63 == 1
    }
}

/// The seed of one case: the run seed, mixed with the first byte and the case index.
///
/// Mixing goes through one SplitMix64 draw so that neighbouring `(byte, index)` pairs get
/// unrelated streams.
pub fn case_seed(run_seed: u64, byte: u8, index: usize) -> u64 {
    let salt = (u64::from(byte) << 32) ^ index as u64;
    SplitMix64::new(run_seed ^ salt.wrapping_mul(0xD6E8_FEB8_6659_FD93)).next_u64()
}

/// Which corner of the state space a case is forced into (section 5 of ING07).
///
/// A field left `None` / `false` means "random".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Corner {
    /// Force this stack depth (0, 6 or 7).
    pub depth: Option<usize>,
    /// Force the program counter (`0x3FFC..=0x3FFF`).
    pub pc: Option<u16>,
    /// Force `H` to have bits 7:6 set (the address wrap of `M`).
    pub h_high: bool,
    /// Force the machine to be halted before the instruction under test.
    pub halted: bool,
    /// Force nine calls, so the shift register has overflowed (F12).
    pub overflow: bool,
}

/// The forced corners every first byte is run under: 15 depth-by-PC combinations (18 corners with the next three), `H` high,
/// halted, overflow.
pub fn corners() -> Vec<Corner> {
    let mut list = Vec::new();
    for depth in [0usize, 6, 7] {
        for pc in [None, Some(0x3FFC), Some(0x3FFD), Some(0x3FFE), Some(0x3FFF)] {
            list.push(Corner {
                depth: Some(depth),
                pc,
                ..Corner::default()
            });
        }
    }
    list.push(Corner {
        h_high: true,
        ..Corner::default()
    });
    list.push(Corner {
        halted: true,
        ..Corner::default()
    });
    list.push(Corner {
        overflow: true,
        ..Corner::default()
    });
    list
}

/// Everything needed to rebuild one starting state, and the instruction run from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Calls made by the scaffold.
    pub calls: usize,
    /// Returns made by the scaffold (at most `min(calls, 7)`).
    pub returns: usize,
    /// Call sites `X0..=Xcalls` (the last holds `RET` or `JMP C`).
    pub nodes: Vec<u16>,
    /// Address of the register-setup code `C`.
    pub code: u16,
    /// Registers `B C D E H L`, then `A`.
    pub b: u8,
    /// Register C.
    pub c: u8,
    /// Register D.
    pub d: u8,
    /// Register E.
    pub e: u8,
    /// Register H.
    pub h: u8,
    /// Register L.
    pub l: u8,
    /// Accumulator.
    pub a: u8,
    /// The byte whose `Z S P` the flags are made to show.
    pub flag_value: u8,
    /// The carry flag.
    pub carry: bool,
    /// Value written to output latch 17.
    pub latch17: u8,
    /// Value written to output latch 21.
    pub latch21: u8,
    /// The eight input latches.
    pub inputs: [u8; 8],
    /// Where the instruction under test sits (the program counter before the step).
    pub pc: u16,
    /// Whether `HLT` has been executed before the step.
    pub halted: bool,
    /// Random memory bytes scattered after the scaffold.
    pub memory: Vec<(u16, u8)>,
}

/// `JMP`, `CAL`, `RET` and the other opcodes the scaffold uses (all from the oracles' map, F8).
const JMP: u8 = 0x7C;
const CAL: u8 = 0x7E;
const RET: u8 = 0x3F;
const HLT: u8 = 0x76;
const OUT_17: u8 = 0x22;
const OUT_21: u8 = 0x2A;
const RLC: u8 = 0x02;
const ORI: u8 = 0xF4;
/// `MVI r,imm` is `00 rrr 110`: B 0, C 1, D 2, E 3, H 4, L 5, A 7.
const fn mvi(register: u8) -> u8 {
    (register << 3) | 0x06
}

/// A 3-byte `JMP`/`CAL` to a 14-bit address (low byte first, then the high six bits).
fn jump(opcode: u8, target: u16) -> Vec<u8> {
    vec![opcode, (target & 0xFF) as u8, ((target >> 8) & 0x3F) as u8]
}

/// The 14-bit address `M` refers to: `H[5:0]:L`.
pub fn hl_address(h: u8, l: u8) -> u16 {
    (u16::from(h & 0x3F) << 8) | u16::from(l)
}

impl Plan {
    /// Draw a starting state from `rng`, forced into `corner`.
    pub fn random(rng: &mut SplitMix64, corner: Corner) -> Plan {
        // Depth, then the (calls, returns) pair that produces it.
        let depth = match (corner.overflow, corner.depth) {
            (true, _) => 7,
            (false, Some(d)) => d,
            (false, None) => rng.below(8) as usize,
        };
        let mut returns = rng.below(8 - depth as u64) as usize;
        if corner.depth.is_some() && depth == 0 && rng.coin() {
            returns = 0; // clean depth 0 half the time, leftovers the other half
        }
        let mut calls = depth + returns;
        if corner.overflow {
            calls = 9;
            returns = 7 - depth;
        } else if calls == 7 && rng.coin() {
            calls += rng.below(3) as usize; // 7, 8 or 9 calls: overflow without changing depth
        }

        // Code placement: `C` first, then the call sites, 8 bytes apart and clear of `C`.
        let code = 8 + rng.below(0x3FE0 - 8) as u16;
        let mut nodes: Vec<u16> = Vec::new();
        let wanted = if calls == 0 { 0 } else { calls + 1 };
        while nodes.len() < wanted {
            let x = 8 + rng.below(0x3FF0 - 8) as u16;
            let clear_of_code = x + 8 <= code || x >= code + 32;
            let clear_of_nodes = nodes.iter().all(|&n| n + 8 <= x || x + 8 <= n);
            if clear_of_code && clear_of_nodes {
                nodes.push(x);
            }
        }

        let pc = corner.pc.unwrap_or_else(|| rng.below(0x4000) as u16);
        let h = if corner.h_high {
            0xC0 | (rng.byte() & 0x3F)
        } else {
            rng.byte()
        };
        let l = rng.byte();
        let mut memory: Vec<(u16, u8)> = (0..48)
            .map(|_| (rng.below(0x4000) as u16, rng.byte()))
            .collect();
        memory.push((hl_address(h, l), rng.byte())); // the byte `M` will read
        Plan {
            calls,
            returns,
            nodes,
            code,
            b: rng.byte(),
            c: rng.byte(),
            d: rng.byte(),
            e: rng.byte(),
            h,
            l,
            a: rng.byte(),
            flag_value: rng.byte(),
            carry: rng.coin(),
            latch17: rng.byte(),
            latch21: rng.byte(),
            inputs: std::array::from_fn(|_| rng.byte()),
            pc,
            halted: corner.halted,
            memory,
        }
    }

    /// The flags the scaffold leaves behind.
    pub fn flags(&self) -> Flags {
        let v = self.flag_value;
        Flags {
            carry: self.carry,
            zero: v == 0,
            sign: v & 0x80 != 0,
            parity: v.count_ones() & 1 == 0,
        }
    }

    /// The stack depth the scaffold leaves behind.
    pub fn depth(&self) -> usize {
        self.calls.min(7) - self.returns
    }

    /// The eight stack words (`[0]` is the PC) after the scaffold, from an independent
    /// restatement of the rotating register of F12.
    pub fn stack_words(&self) -> [u16; 8] {
        let mut slots = [0u16; 8];
        for i in 0..self.calls {
            slots[0] = self.nodes[i] + 3; // the PC after fetching the CAL
            for j in (1..8).rev() {
                slots[j] = slots[j - 1];
            }
            slots[0] = self.nodes[i + 1];
        }
        for _ in 0..self.returns {
            for j in 0..7 {
                slots[j] = slots[j + 1];
            }
            slots[7] = 0;
        }
        slots[0] = self.pc;
        slots
    }

    /// The scaffold as `(address, bytes)` pieces, in the order the diagram of the module
    /// header shows them.
    fn scaffold(&self) -> Vec<(usize, Vec<u8>)> {
        let mut pieces: Vec<(usize, Vec<u8>)> = Vec::new();
        let first = if self.calls == 0 {
            self.code
        } else {
            self.nodes[0]
        };
        pieces.push((0, jump(JMP, first)));
        for i in 0..self.calls {
            pieces.push((usize::from(self.nodes[i]), jump(CAL, self.nodes[i + 1])));
        }
        if self.calls > 0 {
            let last = usize::from(self.nodes[self.calls]);
            if self.returns == 0 {
                pieces.push((last, jump(JMP, self.code)));
            } else {
                pieces.push((last, vec![RET]));
                for m in 1..=self.returns {
                    let pad = usize::from(self.nodes[self.calls - m]) + 3;
                    if m < self.returns {
                        pieces.push((pad, vec![RET]));
                    } else {
                        pieces.push((pad, jump(JMP, self.code)));
                    }
                }
            }
        }
        pieces.push((usize::from(self.code), self.register_code()));
        pieces
    }

    /// The instructions at `C`, as one byte string.
    fn register_code(&self) -> Vec<u8> {
        let mut c = vec![mvi(7), self.latch17, OUT_17, mvi(7), self.latch21, OUT_21];
        c.extend([mvi(7), self.flag_value, ORI, 0]);
        if self.carry {
            c.extend([mvi(7), 0x80, RLC]);
        }
        for (register, value) in [
            (0, self.b),
            (1, self.c),
            (2, self.d),
            (3, self.e),
            (4, self.h),
            (5, self.l),
            (7, self.a),
        ] {
            c.extend([mvi(register), value]);
        }
        c.extend(jump(JMP, self.pc));
        c
    }

    /// How many instructions the scaffold executes.
    fn setup_steps(&self) -> usize {
        // JMP at 0 | calls | returns | the JMP C (when there were calls) | C code:
        // two latch writes (MVI A + OUT each), flag setup (MVI A + ORI, plus MVI A + RLC when CY),
        // seven MVI, JMP P.
        let code_steps = 2 * 2 + 2 + if self.carry { 2 } else { 0 } + 7 + 1;
        let to_code = if self.calls == 0 {
            1
        } else {
            1 + self.calls + self.returns + 1
        };
        to_code + code_steps
    }
}

/// Everything one oracle shows after the step: the result and the full snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// What `step()` returned.
    pub result: Result<Trace, Intel8008Error>,
    /// The state after the step, all 16 KiB of memory included.
    pub after: Intel8008State,
    /// The state before the step (the prepared state plus the instruction's own bytes).
    pub before: Intel8008State,
}

/// Build the starting state of `plan` on `oracle`; return its snapshot.
///
/// `Err` means the *preparation* went wrong (the oracle did not reach the planned state); that
/// is reported, with the oracle's label, as a failure of its own.
///
/// ## One state, 256 instructions
///
/// Building a state costs about 25 ms on the gate-level oracle (about 30 simulated instructions
/// and several snapshots) and one fuzz step about 8 ms (a clone and a snapshot), so the test
/// prepares each state **once** and runs all 256 first bytes from clones of it ([`run_case`]).
///
/// ## Memory is cleaned by undoing, not by clearing
///
/// Zeroing all 16 384 bytes of the gate-level oracle costs about a third of a second (every
/// byte is eight simulated flip-flops).  Instead the harness remembers every address it wrote
/// and zeroes only those ([`Plan::clean`]) before preparing the next state; the test checks
/// that memory is all zero again.
pub fn prepare(oracle: &mut dyn Oracle, plan: &Plan) -> Result<Intel8008State, String> {
    let label = oracle.label();
    let fail = |what: &str, e: Intel8008Error| format!("{label}: {what}: {e:?}");
    oracle.reset();
    for (port, value) in plan.inputs.iter().enumerate() {
        oracle
            .set_input_port(port, *value)
            .map_err(|e| fail("port", e))?;
    }
    for (address, bytes) in plan.scaffold() {
        oracle
            .load_program(&bytes, address)
            .map_err(|e| fail("scaffold", e))?;
    }
    for i in 0..plan.setup_steps() {
        oracle
            .step()
            .map_err(|e| fail(&format!("scaffold step {i}"), e))?;
    }
    // The state must be exactly the one planned before anything is compared.
    let s = oracle.snapshot();
    let mut want_ports = [0u8; 24];
    want_ports[17] = plan.latch17;
    want_ports[21] = plan.latch21;
    if s.registers[..6] != [plan.b, plan.c, plan.d, plan.e, plan.h, plan.l]
        || s.registers[7] != plan.a
        || s.flags != plan.flags()
        || s.stack_depth != plan.depth()
        || s.stack != plan.stack_words()
        || s.output_ports != want_ports
        || s.input_ports != plan.inputs
        || s.halted
    {
        return Err(format!(
            "{label}: scaffold did not reach the planned state\nplan: {plan:?}\ngot: {}",
            describe(&s)
        ));
    }
    for (address, value) in &plan.memory {
        oracle
            .load_program(&[*value], usize::from(*address))
            .map_err(|e| fail("memory", e))?;
    }
    if plan.halted {
        oracle
            .load_program(&[HLT], usize::from(plan.pc))
            .map_err(|e| fail("halt", e))?;
        oracle.step().map_err(|e| fail("HLT step", e))?;
    }
    Ok(oracle.snapshot())
}

/// Run the instruction `bytes` (opcode and two operand bytes) once on a prepared `oracle`.
///
/// `oracle` is normally a clone of the machine [`prepare`] built and `base` is the snapshot
/// [`prepare`] returned.  The bytes are written at the program counter, clipped to the end of
/// memory, so an instruction can be truncated (F13).
pub fn run_case(oracle: &mut dyn Oracle, base: &Intel8008State, bytes: [u8; 3]) -> Outcome {
    let at = usize::from(oracle.pc());
    let fits = bytes.len().min(0x4000 - at);
    oracle
        .load_program(&bytes[..fits], at)
        .expect("the clipped instruction fits in memory");
    let mut before = base.clone();
    before.memory[at..at + fits].copy_from_slice(&bytes[..fits]);
    let result = oracle.step();
    Outcome {
        result,
        after: oracle.snapshot(),
        before,
    }
}

impl Plan {
    /// Zero every address the scaffold and the scatter wrote, and the byte `M` addresses.
    pub fn clean(&self, oracle: &mut dyn Oracle) {
        for (address, bytes) in self.scaffold() {
            let _ = oracle.load_program(&vec![0; bytes.len()], address);
        }
        for (address, _) in &self.memory {
            let _ = oracle.load_program(&[0], usize::from(*address));
        }
        let _ = oracle.load_program(&[0], usize::from(hl_address(self.h, self.l)));
        let _ = oracle.load_program(&[0], usize::from(self.pc));
    }
}

/// How a difference between the two oracles is classed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A genuine disagreement: a finding.
    Disagreement,
    /// Both returned the same error variant with different payloads (none expected; counted
    /// and tagged instead of hidden if it ever appears).
    ErrorPayloadOnly,
}

/// One field on which two outcomes differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// How the difference is classed.
    pub class: Class,
    /// Where: `"register[3]"`, `"flags"`, `"memory[0x2000]"`, ...
    pub field: String,
    /// The left (simulator) value.
    pub left: String,
    /// The right (gate-level) value.
    pub right: String,
}

/// Print a state without its 16 KiB of memory (only the non-zero byte count).
pub fn describe(s: &Intel8008State) -> String {
    format!(
        "regs {:02X?} flags {:?} stack {:04X?} depth {} halted {} in {:02X?} out {:02X?} (memory: {} non-zero bytes)",
        s.registers,
        s.flags,
        s.stack,
        s.stack_depth,
        s.halted,
        s.input_ports,
        s.output_ports,
        s.memory.iter().filter(|b| **b != 0).count()
    )
}

/// Compare two outcomes field by field; empty means identical.
///
/// Compared: the `Ok`/`Err` kind and, on `Ok`, the whole `Trace`; on `Err` the whole error;
/// then every register (all 8 slots), every flag, all 8 stack words, the depth, `halted`, the
/// program counter (stack word 0), all 16 384 memory bytes, all 8 input and all 24 output
/// latches.
pub fn compare(left: &Outcome, right: &Outcome) -> Vec<Difference> {
    let mut diffs = Vec::new();
    match (&left.result, &right.result) {
        (Ok(a), Ok(b)) if a == b => {}
        (Err(a), Err(b)) if a == b => {}
        (a, b) => {
            let same_variant = matches!((a, b), (Err(x), Err(y)) if std::mem::discriminant(x) == std::mem::discriminant(y));
            let class = if same_variant {
                Class::ErrorPayloadOnly
            } else {
                Class::Disagreement
            };
            diffs.push(Difference {
                class,
                field: "result".into(),
                left: format!("{a:?}"),
                right: format!("{b:?}"),
            });
        }
    }
    let mut note = |field: String, l: String, r: String| {
        diffs.push(Difference {
            class: Class::Disagreement,
            field,
            left: l,
            right: r,
        });
    };
    let (l, r) = (&left.after, &right.after);
    for i in 0..8 {
        if l.registers[i] != r.registers[i] {
            note(
                format!("register[{i}]"),
                l.registers[i].to_string(),
                r.registers[i].to_string(),
            );
        }
        if l.stack[i] != r.stack[i] {
            note(
                format!("stack[{i}]"),
                l.stack[i].to_string(),
                r.stack[i].to_string(),
            );
        }
        if l.input_ports[i] != r.input_ports[i] {
            note(
                format!("input[{i}]"),
                l.input_ports[i].to_string(),
                r.input_ports[i].to_string(),
            );
        }
    }
    for i in 0..24 {
        if l.output_ports[i] != r.output_ports[i] {
            note(
                format!("output[{i}]"),
                l.output_ports[i].to_string(),
                r.output_ports[i].to_string(),
            );
        }
    }
    if l.stack_depth != r.stack_depth {
        note(
            "depth".into(),
            l.stack_depth.to_string(),
            r.stack_depth.to_string(),
        );
    }
    if l.flags != r.flags {
        note(
            "flags".into(),
            format!("{:?}", l.flags),
            format!("{:?}", r.flags),
        );
    }
    if l.halted != r.halted {
        note("halted".into(), l.halted.to_string(), r.halted.to_string());
    }
    for address in 0..l.memory.len() {
        if l.memory[address] != r.memory[address] {
            note(
                format!("memory[{address:#06X}]"),
                l.memory[address].to_string(),
                r.memory[address].to_string(),
            );
        }
    }
    diffs
}

/// A deliberate fault planted in an outcome, to prove [`compare`] would notice it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mutation {
    /// Flip bit `bit` of register slot `index` (0..8).
    Register { index: usize, bit: u8 },
    /// Invert one flag.
    Flag(FlagName),
    /// Flip the low bit of stack word `index` (0 is the PC).
    StackWord(usize),
    /// Add one to the depth (wrapping at 8).
    Depth,
    /// Flip the low bit of memory byte `address`.
    MemoryByte(usize),
    /// Flip the low bit of output latch `index`.
    OutputLatch(usize),
    /// Flip the low bit of input latch `index`.
    InputLatch(usize),
    /// Invert `halted`.
    Halted,
    /// Replace the `Ok`/`Err` result by the other kind.
    ResultKind,
}

/// The four flags, for [`Mutation::Flag`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagName {
    /// CY.
    Carry,
    /// Z.
    Zero,
    /// S.
    Sign,
    /// P.
    Parity,
}

impl Mutation {
    /// Apply the fault to `outcome` (the "after" state or the result).
    pub fn apply(self, outcome: &mut Outcome) {
        let s = &mut outcome.after;
        match self {
            Mutation::Register { index, bit } => s.registers[index] ^= 1 << bit,
            Mutation::Flag(FlagName::Carry) => s.flags.carry = !s.flags.carry,
            Mutation::Flag(FlagName::Zero) => s.flags.zero = !s.flags.zero,
            Mutation::Flag(FlagName::Sign) => s.flags.sign = !s.flags.sign,
            Mutation::Flag(FlagName::Parity) => s.flags.parity = !s.flags.parity,
            Mutation::StackWord(index) => s.stack[index] ^= 1,
            Mutation::Depth => s.stack_depth = (s.stack_depth + 1) % 8,
            Mutation::MemoryByte(address) => s.memory[address] ^= 1,
            Mutation::OutputLatch(index) => s.output_ports[index] ^= 1,
            Mutation::InputLatch(index) => s.input_ports[index] ^= 1,
            Mutation::Halted => s.halted = !s.halted,
            Mutation::ResultKind => {
                outcome.result = match &outcome.result {
                    Ok(_) => Err(Intel8008Error::Halted),
                    Err(_) => Ok(Trace {
                        address: 0,
                        raw: vec![],
                        mnemonic: String::new(),
                        a_before: 0,
                        a_after: 0,
                        flags_before: s.flags,
                        flags_after: s.flags,
                        mem_address: None,
                        mem_value: None,
                    }),
                }
            }
        }
    }
}

/// Counters kept across a run, so nothing is hidden.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stats {
    /// Cases run.
    pub cases: usize,
    /// Cases where both oracles returned `Ok`.
    pub ok: usize,
    /// Cases where both returned `UnknownOpcode`.
    pub unknown_opcode: usize,
    /// Cases where both returned `TruncatedInstruction`.
    pub truncated: usize,
    /// Cases where both returned `Halted`.
    pub halted: usize,
    /// Differences classed [`Class::ErrorPayloadOnly`].
    pub error_payload_only: usize,
    /// Differences classed [`Class::Disagreement`].
    pub disagreements: usize,
}

impl Stats {
    /// Add every counter of `other` into `self`.
    pub fn add(&mut self, other: &Stats) {
        self.cases += other.cases;
        self.ok += other.ok;
        self.unknown_opcode += other.unknown_opcode;
        self.truncated += other.truncated;
        self.halted += other.halted;
        self.error_payload_only += other.error_payload_only;
        self.disagreements += other.disagreements;
    }

    /// Count one finished case.
    pub fn record(&mut self, left: &Outcome, diffs: &[Difference]) {
        self.cases += 1;
        for d in diffs {
            match d.class {
                Class::Disagreement => self.disagreements += 1,
                Class::ErrorPayloadOnly => self.error_payload_only += 1,
            }
        }
        if diffs.is_empty() {
            match &left.result {
                Ok(_) => self.ok += 1,
                Err(Intel8008Error::UnknownOpcode { .. }) => self.unknown_opcode += 1,
                Err(Intel8008Error::TruncatedInstruction { .. }) => self.truncated += 1,
                Err(Intel8008Error::Halted) => self.halted += 1,
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix64_matches_the_published_reference_outputs() {
        // Seed 0: the widely quoted first three outputs of the reference implementation.
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(rng.next_u64(), 0x06C4_5D18_8009_454F);
    }

    #[test]
    fn helpers_stay_in_range_and_cover_both_coin_faces() {
        let mut rng = SplitMix64::new(7);
        let (mut heads, mut tails) = (0, 0);
        for _ in 0..1000 {
            assert!(rng.below(5) < 5);
            if rng.coin() {
                heads += 1;
            } else {
                tails += 1;
            }
        }
        assert!(heads > 400 && tails > 400);
        assert_ne!(case_seed(1, 2, 3), case_seed(1, 2, 4));
        assert_ne!(case_seed(1, 2, 3), case_seed(1, 3, 3));
        assert_ne!(case_seed(1, 2, 3), case_seed(2, 2, 3));
    }

    #[test]
    fn there_are_eighteen_corners_and_each_forces_something() {
        let all = corners();
        assert_eq!(all.len(), 18);
        assert!(all.iter().all(|c| *c != Corner::default()));
    }

    #[test]
    fn plans_are_well_formed_in_every_corner() {
        let mut rng = SplitMix64::new(99);
        let mut all = corners();
        all.push(Corner::default());
        for round in 0..300 {
            let corner = all[round % all.len()];
            let plan = Plan::random(&mut rng, corner);
            assert!(plan.depth() <= 7 && plan.returns <= 7);
            if let Some(d) = corner.depth {
                assert_eq!(plan.depth(), d);
            }
            if let Some(pc) = corner.pc {
                assert_eq!(plan.pc, pc);
            }
            if corner.h_high {
                assert_eq!(plan.h & 0xC0, 0xC0);
            }
            assert_eq!(plan.stack_words()[0], plan.pc);
            // Call sites are 8 apart and clear of the register code.
            for (i, x) in plan.nodes.iter().enumerate() {
                assert!(*x >= 8 && *x + 8 <= plan.code || *x >= plan.code + 32);
                for y in &plan.nodes[i + 1..] {
                    assert!(x.abs_diff(*y) >= 8);
                }
            }
            // The scaffold's instruction count is the plan's own arithmetic, not a guess.
            assert!(plan.setup_steps() >= 15);
        }
    }

    #[test]
    fn flags_follow_the_flag_value() {
        let mut plan = Plan::random(&mut SplitMix64::new(1), Corner::default());
        plan.flag_value = 0;
        plan.carry = true;
        assert_eq!(
            plan.flags(),
            Flags {
                carry: true,
                zero: true,
                sign: false,
                parity: true
            }
        );
        plan.flag_value = 0x81;
        plan.carry = false;
        assert_eq!(
            plan.flags(),
            Flags {
                carry: false,
                zero: false,
                sign: true,
                parity: true
            }
        );
        plan.flag_value = 0x01;
        assert!(!plan.flags().parity);
        assert_eq!(hl_address(0xFF, 0x34), 0x3F34);
    }

    #[test]
    fn stats_record_and_add_count_every_kind() {
        let empty = Outcome {
            result: Err(Intel8008Error::Halted),
            after: crate::Simulator::new().snapshot(),
            before: crate::Simulator::new().snapshot(),
        };
        let mut stats = Stats::default();
        stats.record(&empty, &[]);
        let mut unknown = empty.clone();
        unknown.result = Err(Intel8008Error::UnknownOpcode {
            address: 0,
            opcode: 4,
        });
        stats.record(&unknown, &[]);
        unknown.result = Err(Intel8008Error::TruncatedInstruction {
            address: 0,
            expected: 3,
            available: 1,
        });
        stats.record(&unknown, &[]);
        unknown.result = Err(Intel8008Error::InputPortOutOfRange { port: 9 });
        stats.record(&unknown, &[]);
        let bad = Difference {
            class: Class::Disagreement,
            field: "x".into(),
            left: String::new(),
            right: String::new(),
        };
        let soft = Difference {
            class: Class::ErrorPayloadOnly,
            ..bad.clone()
        };
        stats.record(&empty, &[bad, soft]);
        assert_eq!(
            (
                stats.cases,
                stats.halted,
                stats.unknown_opcode,
                stats.truncated,
                stats.disagreements,
                stats.error_payload_only
            ),
            (5, 1, 1, 1, 1, 1)
        );
        let mut twice = Stats::default();
        twice.add(&stats);
        twice.add(&stats);
        assert_eq!(twice.cases, 10);
        assert_eq!(twice.truncated, 2);
    }

    #[test]
    fn prepare_reports_a_scaffold_that_misses_the_plan() {
        // Good plan: prepared, and the machine's memory is zero again after `clean`.
        let mut plan = Plan::random(&mut SplitMix64::new(5), Corner::default());
        let mut sim = crate::Simulator::new();
        let base = prepare(&mut sim, &plan).expect("a good plan is prepared");
        assert_eq!(base.stack_depth, plan.depth());
        plan.clean(&mut sim);
        assert!(sim.snapshot().memory.iter().all(|b| *b == 0));
        // Broken plan: the register code is placed over the opening JMP, so the machine runs
        // the wrong thing and cannot be in the planned state.
        plan.calls = 0;
        plan.returns = 0;
        plan.nodes.clear();
        plan.code = 0;
        plan.pc = 0x1000;
        let mut sim = crate::Simulator::new();
        assert!(prepare(&mut sim, &plan).is_err());
    }
}
