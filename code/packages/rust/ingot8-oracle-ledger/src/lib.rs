//! # `ingot8-oracle-ledger` — what the two 8008 oracles actually do
//!
//! Ingot-8 (`code/specs/ING07-ingot-8.md`) is defined as "compatible with the oracles", and
//! there are two of them, written separately:
//!
//! * **`Sim`**  — `coding-adventures-intel8008-simulator`, the behavioural simulator;
//! * **`Gate`** — `coding-adventures-intel8008-gatelevel`, every operation routed through the
//!   logic-gate crates.
//!
//! Section 3.4 of the spec lists *findings*: places where the oracles (or the tools around them)
//! behave in a way nobody would have designed.  Slice **I8-01** turns each of findings F4 and F7
//! to F13 into a test whose name starts `observed_` and which fails if **either** oracle changes its
//! behaviour for that finding.  Broader drift (any byte, any state) is the job of slice **I8-01b**,
//! the oracle differential fuzz (#21798): the [`fuzz`] module and `tests/differential_fuzz.rs`
//! run all 256 first bytes from randomised states on both oracles and compare everything.
//!
//! ## What "observed" means here
//!
//! These tests record **today's behaviour, including behaviour that is a bug**.  `OUT 3` encoding
//! to `0x06` (which the oracles decode as `MVI B,imm`, #21760) and `RET = 0x07` being `RTC`
//! (#21761) were *pinned*, not endorsed; slice I8-06a has since fixed the encoder and assembler
//! side of both, and those tests now assert the agreement (`fixed_` prefix).  When an oracle is fixed on purpose, the matching test
//! fails, the person fixing it reads the finding id in the test's header, updates the spec's
//! section 3.4 and the test together, and says why in the commit.  That is the whole point: a
//! silent change to an oracle must not be able to slip past the Ingot-8 plan.
//!
//! The evidence rung is **`tested`** (a finite list of runs), nothing stronger.
//!
//! ## What is in this library
//!
//! Only the harness the tests share:
//!
//! * [`Oracle`], a small trait both CPUs implement (they share method *names* but no type), so a
//!   test is written once and run on both;
//! * [`for_each_oracle`], which hands a closure a fresh instance of each in turn;
//! * [`boot`], [`step_n`] and [`probe`], tiny helpers that load bytes and step.
//!
//! Neither oracle crate is edited (ING00 section 8 forbids editing an oracle inside a chip PR);
//! the trait is implemented here, on the oracles' public API.
//!
//! ## The ledger
//!
//! | Finding | Test file | One-line statement of what is pinned |
//! |---|---|---|
//! | F4  | `tests/f04_out_encoding.rs`            | fixed by I8-06a: assembler encodes only `OUT 17`/`OUT 21`; oracle decode of the `p << 1` bytes pinned |
//! | F7  | `tests/f07_return_halt_encodings.rs`   | fixed by I8-06a: `RET` is `0x3F` everywhere; `HLT` is `0x76` or `0xFF` |
//! | F8  | `tests/f08_opcode_map.rs`              | 193 of 256 bytes defined, 63 not; `MOV r,r` has 37 slots |
//! | F9  | `tests/f09_conditional_return_aliases.rs` | `00 DDD 011` and `00 DDD 111` use `DDD & 3`; 15 conditional bytes plus `0x3F` |
//! | F10 | `tests/f10_port_decoding.rs`           | `IN` has 8 opcodes, `OUT` 4 (two write); latches are environment |
//! | F11 | `tests/f11_reset_state.rs`             | `reset()` zeroes registers, stack, flags, outputs; keeps memory and inputs; `run()` clears memory |
//! | F12 | `tests/f12_rotating_stack.rs`          | the stack is a rotating shift register: `CAL` loses entry 7, `RET` writes 0 into it |
//! | F13 | `tests/f13_page_end.rs`                | an instruction crossing `0x3FFF` is `TruncatedInstruction`; the 14-bit PC wraps |
//!
//! ## What is *not* here
//!
//! The Python assembler's `OUT`/`RET`/`HLT` encodings (F4, F7 say "both the Python and the Rust
//! assembler") are Python code and outside this Rust-only ledger; only the Rust assembler and
//! the Rust encoder are pinned.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json` (no capabilities:
/// the crate is pure computation).
pub mod capabilities;

pub mod fuzz;

pub use coding_adventures_intel8008_gatelevel::GateLevelCpu;
pub use coding_adventures_intel8008_simulator::{
    Flags, Intel8008Error, Intel8008State, Simulator, Trace,
};

/// The operations the ledger needs from a CPU.
///
/// Both oracles expose these as inherent methods with identical signatures (the gate-level crate
/// re-uses the simulator's `Trace`, `Flags`, `Intel8008State` and `Intel8008Error`), so the impls
/// below are one-line forwards.
pub trait Oracle {
    /// Label used in assertion messages: `"simulator"` or `"gatelevel"`.
    fn label(&self) -> &'static str;
    /// Copy `program` into memory at `start` (no other memory is touched).
    fn load_program(&mut self, program: &[u8], start: usize) -> Result<(), Intel8008Error>;
    /// Execute one instruction.
    fn step(&mut self) -> Result<Trace, Intel8008Error>;
    /// `reset()` of the oracle (memory and input latches are kept; see F11).
    fn reset(&mut self);
    /// Fresh machine, load `program` at 0 and run (see F11: `run()` clears memory first).
    fn run(&mut self, program: &[u8], max_steps: usize) -> Result<Vec<Trace>, Intel8008Error>;
    /// Every architecturally visible bit, including all eight stack words.
    fn snapshot(&self) -> Intel8008State;
    /// Set an input latch (port 0 to 7).
    fn set_input_port(&mut self, port: usize, value: u8) -> Result<(), Intel8008Error>;
    /// Read an output latch (port 0 to 23).
    fn get_output_port(&self, port: usize) -> Result<u8, Intel8008Error>;
    /// Program counter (14 bits).
    fn pc(&self) -> u16;
    /// Accumulator.
    fn a(&self) -> u8;
    /// Register B.
    fn b(&self) -> u8;
    /// Flags.
    fn flags(&self) -> Flags;
    /// Number of saved return addresses (0 to 7).
    fn stack_depth(&self) -> usize;
    /// Whether `HLT` has executed.
    fn halted(&self) -> bool;
}

// Both impls are plain forwards to inherent methods of the same name (written out, not
// generated, so the capability analyzer can read them).
impl Oracle for Simulator {
    fn label(&self) -> &'static str {
        "simulator"
    }
    fn load_program(&mut self, p: &[u8], s: usize) -> Result<(), Intel8008Error> {
        Simulator::load_program(self, p, s)
    }
    fn step(&mut self) -> Result<Trace, Intel8008Error> {
        Simulator::step(self)
    }
    fn reset(&mut self) {
        Simulator::reset(self)
    }
    fn run(&mut self, p: &[u8], n: usize) -> Result<Vec<Trace>, Intel8008Error> {
        Simulator::run(self, p, n)
    }
    fn snapshot(&self) -> Intel8008State {
        Simulator::snapshot(self)
    }
    fn set_input_port(&mut self, port: usize, v: u8) -> Result<(), Intel8008Error> {
        Simulator::set_input_port(self, port, v)
    }
    fn get_output_port(&self, port: usize) -> Result<u8, Intel8008Error> {
        Simulator::get_output_port(self, port)
    }
    fn pc(&self) -> u16 {
        Simulator::pc(self)
    }
    fn a(&self) -> u8 {
        Simulator::a(self)
    }
    fn b(&self) -> u8 {
        Simulator::b(self)
    }
    fn flags(&self) -> Flags {
        Simulator::flags(self)
    }
    fn stack_depth(&self) -> usize {
        Simulator::stack_depth(self)
    }
    fn halted(&self) -> bool {
        Simulator::halted(self)
    }
}

impl Oracle for GateLevelCpu {
    fn label(&self) -> &'static str {
        "gatelevel"
    }
    fn load_program(&mut self, p: &[u8], s: usize) -> Result<(), Intel8008Error> {
        GateLevelCpu::load_program(self, p, s)
    }
    fn step(&mut self) -> Result<Trace, Intel8008Error> {
        GateLevelCpu::step(self)
    }
    fn reset(&mut self) {
        GateLevelCpu::reset(self)
    }
    fn run(&mut self, p: &[u8], n: usize) -> Result<Vec<Trace>, Intel8008Error> {
        GateLevelCpu::run(self, p, n)
    }
    fn snapshot(&self) -> Intel8008State {
        GateLevelCpu::snapshot(self)
    }
    fn set_input_port(&mut self, port: usize, v: u8) -> Result<(), Intel8008Error> {
        GateLevelCpu::set_input_port(self, port, v)
    }
    fn get_output_port(&self, port: usize) -> Result<u8, Intel8008Error> {
        GateLevelCpu::get_output_port(self, port)
    }
    fn pc(&self) -> u16 {
        GateLevelCpu::pc(self)
    }
    fn a(&self) -> u8 {
        GateLevelCpu::a(self)
    }
    fn b(&self) -> u8 {
        GateLevelCpu::b(self)
    }
    fn flags(&self) -> Flags {
        GateLevelCpu::flags(self)
    }
    fn stack_depth(&self) -> usize {
        GateLevelCpu::stack_depth(self)
    }
    fn halted(&self) -> bool {
        GateLevelCpu::halted(self)
    }
}

/// Run `check` once on a fresh behavioural simulator and once on a fresh gate-level CPU.
///
/// The closure receives the machine as `&mut dyn Oracle`; its assertions should include
/// `oracle.label()` so a failure names the oracle that changed.  A finding on which the two
/// oracles *disagree* is pinned by branching on the label inside the closure (and the test
/// header says so).
pub fn for_each_oracle(mut check: impl FnMut(&mut dyn Oracle)) {
    let mut sim = Simulator::new();
    check(&mut sim);
    let mut gate = GateLevelCpu::new();
    check(&mut gate);
}

/// Load `program` at address 0 into a machine that is freshly reset, ready to `step()`.
///
/// `reset()` keeps memory (F11), so this overwrites only the bytes of `program`; callers that
/// need clean memory use a fresh machine from [`for_each_oracle`].
pub fn boot(oracle: &mut dyn Oracle, program: &[u8]) {
    oracle.reset();
    oracle.load_program(program, 0).expect("program fits");
}

/// Step `n` times, panicking (with the oracle's label) on any error.
pub fn step_n(oracle: &mut dyn Oracle, n: usize) {
    for i in 0..n {
        let label = oracle.label();
        oracle
            .step()
            .unwrap_or_else(|e| panic!("{label}: step {i} failed: {e:?}"));
    }
}

/// Boot `bytes` at address 0 and execute exactly one instruction.
///
/// Callers pass the opcode followed by enough zero bytes (three in total) to cover the longest
/// instruction, so the answer never depends on stale memory from an earlier probe.
pub fn probe(oracle: &mut dyn Oracle, bytes: &[u8]) -> Result<Trace, Intel8008Error> {
    boot(oracle, bytes);
    oracle.step()
}
