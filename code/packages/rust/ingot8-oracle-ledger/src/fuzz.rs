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
//!   depth is 0 again by a different history (a return zeroes the oldest slot, F12, so the
//!   words are zero too).
//! * `ORI 0` after an `MVI A,v` sets `Z`, `S`, `P` from `v` and clears `CY`; `MVI A,0x80; RLC`
//!   then sets `CY` and touches nothing else.  So the **reachable flag states** are the five
//!   `(Z,S,P)` triples some byte produces, times `CY`: ten states, drawn uniformly
//!   ([`flag_value`]).  (`Z` with `S` set cannot exist; a state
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
//! starts from zeroed memory and a `reset()`.  A *state* is identified by its absolute index;
//! indices below the number of random states are random, the next 18 are the [`corners`] in
//! order, so replaying a corner needs the random-state count too (`FUZZ_STATES`).  A failure
//! message prints the run seed, that count, the state index, the byte and the operand bytes.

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
    /// With `depth == Some(0)`: reach the empty stack by calls and as many returns instead of
    /// by doing nothing.  The state looks the same (a return zeroes the oldest slot, so no
    /// leftover words remain); only the history differs.
    pub leftover: bool,
    /// Force the program counter (`0x3FFC..=0x3FFF`).
    pub pc: Option<u16>,
    /// Keep the program counter where a 3-byte instruction is **not** truncated
    /// (`0..0x3FF0`), so the instruction really executes.
    pub safe_pc: bool,
    /// Force `H` to have bits 7:6 set (the address wrap of `M`).
    pub h_high: bool,
    /// Force the machine to be halted before the instruction under test.
    pub halted: bool,
    /// Force nine calls, so the shift register has overflowed (F12).
    pub overflow: bool,
    /// Force the `(Z,S,P)` class of the flags: `0` zero, `1..=4` non-zero with `(S,P)`.
    pub flag_class: Option<u64>,
    /// Force the carry flag.
    pub carry: Option<bool>,
}

/// The 102 forced corner states, each run for all 256 first bytes:
///
/// * **40 stack-by-flag states**: four stack shapes (depth 0, alternately reached with no
///   history and by calls then returns; depth 6; depth 7; overflowed by nine calls) times the
///   ten reachable flag states (five `(Z,S,P)` classes times `CY`), at a PC where 3-byte
///   instructions are not truncated;
/// * **20 middle-depth states**: depths 1 to 5, each with four flag states (a complementary
///   pair, `Z=1 S=0 P=1 CY=0` and `Z=0 S=1 P=0 CY=1`, which makes every condition true in one
///   and false in the other, plus two mixed ones), at a non-truncating PC;
/// * **40 page-end states**: each of the PCs `0x3FFC`, `0x3FFD`, `0x3FFE`, `0x3FFF` crossed with
///   all ten flag states (depth cycling through 0, 6, 7);
/// * `H` with bits 7:6 set; halted.
///
/// The run *asserts* (see the test file) that every conditional byte is taken and not taken in
/// every stack depth 0 to 7, and at page-end PCs; the
/// states above are what make those assertions hold.  Corner seeds do not depend on the number
/// of random states ([`corner_seed_index`]).
pub fn corners() -> Vec<Corner> {
    let mut list = Vec::new();
    let all_flags: Vec<(u64, bool)> = (0..5u64)
        .flat_map(|class| [false, true].map(|carry| (class, carry)))
        .collect();
    let four_flags = [(0, false), (4, true), (1, true), (3, false)];
    let shapes = [
        (Some(0), false),
        (Some(6), false),
        (Some(7), false),
        (None, true),
    ];
    for (depth, overflow) in shapes {
        for (i, (class, carry)) in all_flags.iter().enumerate() {
            list.push(Corner {
                depth,
                leftover: depth == Some(0) && i % 2 == 1,
                overflow,
                safe_pc: true,
                flag_class: Some(*class),
                carry: Some(*carry),
                ..Corner::default()
            });
        }
    }
    for depth in 1..=5usize {
        for (class, carry) in four_flags {
            list.push(Corner {
                depth: Some(depth),
                safe_pc: true,
                flag_class: Some(class),
                carry: Some(carry),
                ..Corner::default()
            });
        }
    }
    let mut n = 0;
    for pc in [0x3FFC, 0x3FFD, 0x3FFE, 0x3FFF] {
        for (class, carry) in &all_flags {
            list.push(Corner {
                depth: Some([0usize, 6, 7][n % 3]),
                pc: Some(pc),
                flag_class: Some(*class),
                carry: Some(*carry),
                ..Corner::default()
            });
            n += 1;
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
    list
}

/// Corner states are numbered after this offset when they are seeded, so their seeds do not
/// depend on how many random states the run uses (the cap on random states is below it).
pub const CORNER_SEED_BASE: usize = 1 << 20;

/// The index a state is seeded with: itself when random, `CORNER_SEED_BASE + k` for corner `k`.
///
/// Panics with a clear message if `state` is neither (a wrong `random` count when replaying).
pub fn corner_seed_index(state: usize, random: usize) -> usize {
    if state < random {
        state
    } else {
        let k = state - random;
        assert!(
            k < corners().len(),
            "state {state} is out of range for {random} random states and {} corners (wrong FUZZ_STATES?)",
            corners().len()
        );
        CORNER_SEED_BASE + k
    }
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

/// A byte with a bias towards the values where 8-bit arithmetic changes behaviour: half the
/// draws are one of `0x00 0x01 0x7F 0x80 0xFF`, the rest uniform.
///
/// Uniform bytes almost never hit the wrap `0xFF + 1`, the equality `x - x` or the sign edge,
/// so without this bias the zero-flag-producing paths of `INR`, `DCR`, `SUB`, `CMP` and friends
/// would run in about 1 state in 256.
pub fn edge(rng: &mut SplitMix64) -> u8 {
    if rng.coin() {
        [0x00, 0x01, 0x7F, 0x80, 0xFF][rng.below(5) as usize]
    } else {
        rng.byte()
    }
}

/// A byte *related to the accumulator* `a`, from eight equally likely draws: an [`edge`] value
/// (two), `a` itself (so `CMP`/`SUB`/`XRA` give zero), `-a` (so `ADD` gives zero), `a - 1`,
/// `a + 1`, and a uniform byte (two).
pub fn related(rng: &mut SplitMix64, a: u8) -> u8 {
    match rng.below(8) {
        0 | 1 => edge(rng),
        2 => a,
        3 => a.wrapping_neg(),
        4 => a.wrapping_sub(1),
        5 => a.wrapping_add(1),
        _ => rng.byte(),
    }
}

/// The byte whose `Z S P` the flags are made to show: **uniform over the five reachable
/// `(Z,S,P)` triples** (zero; and non-zero with each of the four `(S,P)` combinations), so a
/// zero-flag state is one state in five rather than one in 256.
pub fn flag_value(rng: &mut SplitMix64) -> u8 {
    let class = rng.below(5);
    flag_value_of_class(rng, class)
}

/// A byte of the given `(Z,S,P)` class: `0` is zero, `1..=4` are non-zero with
/// `(sign, odd parity) = ((class-1) / 2, (class-1) % 2)`.
///
/// # Panics
///
/// If `class > 4`. No byte has such a class, so the rejection loop below would never end;
/// the guard turns that hang into an immediate, named failure.
pub fn flag_value_of_class(rng: &mut SplitMix64, class: u64) -> u8 {
    assert!(
        class <= 4,
        "flag class {class} is not one of the five classes 0..=4"
    );
    if class == 0 {
        return 0;
    }
    loop {
        let v = rng.byte();
        let (sign, odd) = (v & 0x80 != 0, v.count_ones() & 1 == 1);
        if v != 0 && (u64::from(sign) * 2 + u64::from(odd)) + 1 == class {
            return v;
        }
    }
}

/// Is `opcode` a conditional jump, call or return, and would it be taken with `flags`?
///
/// An independent restatement of the 8008 condition rules (ING07 3.5, F9), used to count
/// whether each conditional byte was seen both taken and not taken.  `None` for everything
/// else, including the unconditional `RET` (`0x3F`).
///
/// ```text
/// jump  01 CCC T00      call  01 CCC T10      CCC 0..3 = CY Z S P, T = branch if flag set
/// ret   00 DDD F11 / T11  (sss 3 = if clear, sss 7 = if set), CCC = DDD & 3  (F9)
/// ```
pub fn condition_taken(opcode: u8, flags: Flags) -> Option<bool> {
    let ddd = (opcode >> 3) & 7;
    let sss = opcode & 7;
    let (ccc, sense) = match (opcode >> 6, sss) {
        (1, 0 | 2) if ddd <= 3 => (ddd, false),
        (1, 4 | 6) if ddd <= 3 => (ddd, true),
        (0, 3) => (ddd & 3, false),
        (0, 7) if opcode != 0x3F => (ddd & 3, true),
        _ => return None,
    };
    let flag = match ccc {
        0 => flags.carry,
        1 => flags.zero,
        2 => flags.sign,
        _ => flags.parity,
    };
    Some(flag == sense)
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
        if corner.depth == Some(0) {
            // A forced depth 0 is reached directly (no returns) or by calls then returns.
            returns = if corner.leftover {
                1 + rng.below(7) as usize
            } else {
                0
            };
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

        let pc = corner.pc.unwrap_or_else(|| {
            if corner.safe_pc {
                rng.below(0x3FF0) as u16
            } else {
                rng.below(0x4000) as u16
            }
        });
        // `A` first (the other registers are drawn relative to it); zero gets an extra share
        // because `ORA r` only gives zero when both operands are.
        let a = if rng.below(8) == 0 { 0 } else { edge(rng) };
        let h = if corner.h_high {
            0xC0 | (related(rng, a) & 0x3F)
        } else {
            related(rng, a)
        };
        let l = related(rng, a);
        let mut memory: Vec<(u16, u8)> = (0..48)
            .map(|_| (rng.below(0x4000) as u16, rng.byte()))
            .collect();
        // The byte `M` will read: boundary values and A-related values, so `CMP M`, `SUB M`
        // and `ADD M` can produce zero.
        memory.push((hl_address(h, l), related(rng, a)));
        Plan {
            calls,
            returns,
            nodes,
            code,
            b: related(rng, a),
            c: related(rng, a),
            d: related(rng, a),
            e: related(rng, a),
            h,
            l,
            a,
            flag_value: match corner.flag_class {
                Some(class) => flag_value_of_class(rng, class),
                None => flag_value(rng),
            },
            carry: corner.carry.unwrap_or_else(|| rng.coin()),
            latch17: rng.byte(),
            latch21: rng.byte(),
            inputs: std::array::from_fn(|_| edge(rng)),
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

/// A deliberate fault planted in an outcome, to test that [`compare`] notices it.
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
    /// Flip the low bit of `a_after` in an `Ok` trace (the final state stays identical).
    TraceAAfter,
    /// Change the mnemonic of an `Ok` trace (the final state stays identical).
    TraceMnemonic,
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
        match (self, &mut outcome.result) {
            (Mutation::TraceAAfter, Ok(t)) => {
                t.a_after ^= 1;
                return;
            }
            (Mutation::TraceMnemonic, Ok(t)) => {
                t.mnemonic.push('?');
                return;
            }
            (Mutation::TraceAAfter | Mutation::TraceMnemonic, Err(_)) => {
                panic!("a trace fault needs an Ok result")
            }
            _ => {}
        }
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
            Mutation::TraceAAfter | Mutation::TraceMnemonic => unreachable!("handled above"),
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
    /// Differences classed [`Class::ErrorPayloadOnly`] (and not on the allow-list).
    pub error_payload_only: usize,
    /// Differences classed [`Class::Disagreement`] (and not on the allow-list).
    pub disagreements: usize,
    /// Differences that matched the allow-list of known disagreements exactly: counted here,
    /// never hidden, and never in the two counters above.
    pub allowed: usize,
    /// `Ok` cases (left oracle) whose flags after the step have `Z = 1`.
    pub z_set: usize,
    /// `Ok` cases whose flags after the step have `Z = 0`.
    pub z_clear: usize,
    /// `Ok` cases in which the step changed `Z` (so the byte writes `Z`).
    pub z_changed: usize,
    /// Conditional-branch cases (see [`condition_taken`]) whose condition held.
    pub taken: usize,
    /// Conditional-branch cases whose condition did not hold.
    pub not_taken: usize,
    /// `taken`, split by the stack depth before the step ([`shape`]).  Only `Ok` (so not
    /// truncated) cases are counted.
    pub taken_in: [usize; 8],
    /// `not_taken`, split by the stack depth before the step.
    pub not_taken_in: [usize; 8],
    /// `taken`, split by page-end program counter `0x3FFC + i` (`i` in 0..4).
    pub taken_pe: [usize; 4],
    /// `not_taken`, split by page-end program counter `0x3FFC + i`.
    pub not_taken_pe: [usize; 4],
}

/// The stack shape of a state, as far as a state can show it: its depth, 0 to 7.
///
/// (A stack that overflowed looks like a plain depth 7.  Words above the depth are always zero
/// in states the scaffold can reach: a return zeroes the oldest slot, F12, so an empty stack
/// cannot hold leftover words.)
pub fn shape(state: &Intel8008State) -> usize {
    state.stack_depth.min(7)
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
        self.allowed += other.allowed;
        self.z_set += other.z_set;
        self.z_clear += other.z_clear;
        self.z_changed += other.z_changed;
        self.taken += other.taken;
        self.not_taken += other.not_taken;
        for d in 0..8 {
            self.taken_in[d] += other.taken_in[d];
            self.not_taken_in[d] += other.not_taken_in[d];
        }
        for i in 0..4 {
            self.taken_pe[i] += other.taken_pe[i];
            self.not_taken_pe[i] += other.not_taken_pe[i];
        }
    }

    /// Count one finished case.  `diffs` are the differences **not** on the allow-list and
    /// `allowed` is how many were; `first_byte` is the opcode that ran.
    pub fn record(&mut self, first_byte: u8, left: &Outcome, diffs: &[Difference], allowed: usize) {
        self.cases += 1;
        self.allowed += allowed;
        for d in diffs {
            match d.class {
                Class::Disagreement => self.disagreements += 1,
                Class::ErrorPayloadOnly => self.error_payload_only += 1,
            }
        }
        if left.result.is_ok() {
            let (before, after) = (left.before.flags, left.after.flags);
            if after.zero {
                self.z_set += 1;
            } else {
                self.z_clear += 1;
            }
            if before.zero != after.zero {
                self.z_changed += 1;
            }
            let shape = shape(&left.before);
            let pc = left.before.stack[0];
            let page_end = (0x3FFC..=0x3FFF)
                .contains(&pc)
                .then(|| usize::from(pc - 0x3FFC));
            match condition_taken(first_byte, before) {
                Some(true) => {
                    self.taken += 1;
                    self.taken_in[shape] += 1;
                    if let Some(i) = page_end {
                        self.taken_pe[i] += 1;
                    }
                }
                Some(false) => {
                    self.not_taken += 1;
                    self.not_taken_in[shape] += 1;
                    if let Some(i) = page_end {
                        self.not_taken_pe[i] += 1;
                    }
                }
                None => {}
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
    fn there_are_102_corners_and_each_forces_something() {
        let all = corners();
        assert_eq!(all.len(), 102);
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
        stats.record(0, &empty, &[], 0);
        let mut unknown = empty.clone();
        unknown.result = Err(Intel8008Error::UnknownOpcode {
            address: 0,
            opcode: 4,
        });
        stats.record(0, &unknown, &[], 0);
        unknown.result = Err(Intel8008Error::TruncatedInstruction {
            address: 0,
            expected: 3,
            available: 1,
        });
        stats.record(0, &unknown, &[], 0);
        unknown.result = Err(Intel8008Error::InputPortOutOfRange { port: 9 });
        stats.record(0, &unknown, &[], 0);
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
        stats.record(0, &empty, &[bad, soft], 0);
        stats.record(0, &empty, &[], 2);
        assert_eq!(
            (
                stats.cases,
                stats.halted,
                stats.unknown_opcode,
                stats.truncated,
                stats.disagreements,
                stats.error_payload_only
            ),
            (6, 2, 1, 1, 1, 1)
        );
        assert_eq!(stats.allowed, 2);
        let mut twice = Stats::default();
        twice.add(&stats);
        twice.add(&stats);
        assert_eq!(twice.cases, 12);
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

    #[test]
    fn flag_values_cover_the_five_reachable_triples_and_edges_are_hit() {
        let mut rng = SplitMix64::new(11);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..500 {
            let v = flag_value(&mut rng);
            seen.insert((v == 0, v & 0x80 != 0, v.count_ones() & 1 == 0));
        }
        assert_eq!(seen.len(), 5, "{seen:?}");
        let mut hit = std::collections::BTreeSet::new();
        for _ in 0..400 {
            hit.insert(edge(&mut rng));
        }
        for edge_value in [0x00u8, 0x01, 0x7F, 0x80, 0xFF] {
            assert!(hit.contains(&edge_value));
        }
        let mut rel = std::collections::BTreeSet::new();
        for _ in 0..400 {
            rel.insert(related(&mut rng, 0x42));
        }
        for v in [0x42u8, 0xBE, 0x41, 0x43] {
            assert!(rel.contains(&v), "{v:#X}");
        }
    }

    #[test]
    fn condition_taken_restates_the_branch_rules() {
        let flags = |carry, zero, sign, parity| Flags {
            carry,
            zero,
            sign,
            parity,
        };
        let clear = flags(false, false, false, false);
        let z = flags(false, true, false, false);
        // JFZ 0x48 / JTZ 0x4C, CFZ 0x4A / CTZ 0x4E, RFZ 0x0B / RTZ 0x0F and its alias 0x2F.
        assert_eq!(condition_taken(0x48, clear), Some(true));
        assert_eq!(condition_taken(0x48, z), Some(false));
        assert_eq!(condition_taken(0x4C, z), Some(true));
        assert_eq!(condition_taken(0x4E, clear), Some(false));
        assert_eq!(condition_taken(0x0B, clear), Some(true));
        assert_eq!(condition_taken(0x0F, z), Some(true));
        assert_eq!(condition_taken(0x2F, z), Some(true));
        // Carry, sign and parity columns.
        assert_eq!(
            condition_taken(0x44, flags(true, false, false, false)),
            Some(true)
        );
        assert_eq!(
            condition_taken(0x54, flags(false, false, true, false)),
            Some(true)
        );
        assert_eq!(
            condition_taken(0x5C, flags(false, false, false, true)),
            Some(true)
        );
        // Not conditional: RET, JMP, CAL, MOV, an undefined byte, an ALU byte.
        for byte in [0x3F, 0x7C, 0x7E, 0x78, 0x04, 0x80] {
            assert_eq!(condition_taken(byte, z), None, "{byte:#04X}");
        }
        // 31 conditional bytes: 8 jumps, 8 calls, 15 returns.
        assert_eq!(
            (0..=255u8)
                .filter(|b| condition_taken(*b, z).is_some())
                .count(),
            31
        );
    }

    /// A synthetic `Ok` outcome with the given flags before and after and stack depth before.
    fn ok_outcome(before: Flags, after: Flags, depth: usize) -> Outcome {
        let mut o = Outcome {
            result: Ok(Trace {
                address: 0,
                raw: vec![],
                mnemonic: String::new(),
                a_before: 0,
                a_after: 0,
                flags_before: before,
                flags_after: after,
                mem_address: None,
                mem_value: None,
            }),
            after: crate::Simulator::new().snapshot(),
            before: crate::Simulator::new().snapshot(),
        };
        o.before.flags = before;
        o.before.stack_depth = depth;
        o.after.flags = after;
        o
    }

    #[test]
    fn record_counts_taken_not_taken_and_zero_flag_correctly() {
        let none = Flags {
            carry: false,
            zero: false,
            sign: false,
            parity: false,
        };
        let zero = Flags { zero: true, ..none };
        let mut s = Stats::default();
        // JTZ (0x4C) with Z set before: taken, at depth 7; after: Z clear.
        s.record(0x4C, &ok_outcome(zero, none, 7), &[], 0);
        assert_eq!(
            (s.taken, s.not_taken, s.taken_in[7], s.not_taken_in[7]),
            (1, 0, 1, 0)
        );
        assert_eq!((s.z_set, s.z_clear, s.z_changed), (0, 1, 1));
        // JTZ with Z clear before: not taken, at depth 0; after: Z set (no change claimed
        // from the byte, only counted).
        s.record(0x4C, &ok_outcome(none, zero, 0), &[], 0);
        assert_eq!(
            (s.taken, s.not_taken, s.taken_in[0], s.not_taken_in[0]),
            (1, 1, 0, 1)
        );
        assert_eq!((s.z_set, s.z_clear, s.z_changed), (1, 1, 2));
        // A non-conditional byte changes neither branch counter; Z unchanged is not "changed".
        s.record(0x80, &ok_outcome(zero, zero, 3), &[], 0);
        assert_eq!((s.taken, s.not_taken, s.z_set, s.z_changed), (1, 1, 2, 2));
        // An error result counts none of them.
        let mut e = ok_outcome(zero, zero, 7);
        e.result = Err(Intel8008Error::Halted);
        s.record(0x4C, &e, &[], 0);
        assert_eq!((s.taken, s.not_taken, s.z_set, s.halted), (1, 1, 2, 1));
        let mut t = Stats::default();
        t.add(&s);
        assert_eq!((t.taken_in[7], t.not_taken_in[0]), (1, 1));
        // A page-end PC fills the page-end counters.
        let mut o = ok_outcome(zero, zero, 0);
        o.before.stack[0] = 0x3FFD;
        let mut u = Stats::default();
        u.record(0x4C, &o, &[], 0);
        assert_eq!((u.taken_in[0], u.taken_pe[1], u.taken_pe[0]), (1, 1, 0));
        let mut o = ok_outcome(none, none, 2);
        o.before.stack[0] = 0x3FFF;
        u.record(0x0F, &o, &[], 0);
        assert_eq!((u.not_taken_in[2], u.not_taken_pe[3]), (1, 1));
        assert_eq!(shape(&o.before), 2);
    }
}
