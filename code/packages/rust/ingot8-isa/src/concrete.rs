//! # The concrete form: the model executed on plain values
//!
//! [`crate::step::step`] has no memory and no ports; this module is the small environment that
//! gives it some, so a program can be run, and the lock-step tests can drive the model beside
//! the two oracles.
//!
//! ```text
//!   +-----------------------------  Machine  ------------------------------+
//!   |  state (177 bits)      mem[16 KiB]      input[8]       output[24]      |
//!   |      |                    |                |               ^           |
//!   |      |     ext = ( mem[pc], mem[pc+1], mem[pc+2], mem[{H,L}], input[p] )|
//!   |      +--------------> step(state, ext) -------> (state', fx) ----------+
//!   |                              fx.mem_we  -> mem[fx.mem_addr] = fx.mem_wdata
//!   |                              fx.io_we   -> output[fx.io_port] = fx.io_wdata
//!   +----------------------------------------------------------------------+
//! ```
//!
//! Addresses are 14 bits and **wrap**: the three instruction bytes are read at `pc`, `pc + 1`,
//! `pc + 2` modulo 2^14, so a one-byte instruction at `0x3FFF` leaves `pc = 0` (F13). The
//! oracles refuse a multi-byte instruction that would cross the end; the machine does not.
//!
//! ## Many cases per call
//!
//! The contract names a 64-case form for the lock-step and exhaustive checks. [`step_lanes`]
//! steps up to [`LANES`] independent `(state, ext)` cases per call. It is a plain loop over the
//! scalar [`step`]: the bit-sliced evaluation over `hw_proof::Concrete` belongs to the symbolic
//! slice (I8-04b), where the same rules are written over `BvDomain`.

use crate::state::{State, ADDR_MASK};
use crate::step::{decode, step, Ext, Op, Step};

/// The memory size: 16 KiB, a 14-bit address space.
pub const MEM_SIZE: usize = 1 << 14;
/// The number of independent cases [`step_lanes`] accepts per call.
pub const LANES: usize = 64;

/// Why a load or a lane call was refused (hostile or oversized input is an error, not a panic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineError {
    /// `start + len` does not fit in 16 KiB.
    OutOfRange {
        /// Where the load began.
        start: usize,
        /// How many bytes it had.
        len: usize,
    },
    /// More than [`LANES`] cases.
    TooManyLanes(usize),
}

impl std::fmt::Display for MachineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MachineError::OutOfRange { start, len } => {
                write!(f, "{len} bytes at {start:#06x} exceed the 16 KiB memory")
            }
            MachineError::TooManyLanes(n) => write!(f, "{n} cases exceed the {LANES} lanes"),
        }
    }
}

impl std::error::Error for MachineError {}

/// The model plus the environment around it.
#[derive(Clone)]
pub struct Machine {
    /// The architectural state.
    pub state: State,
    mem: Box<[u8; MEM_SIZE]>,
    /// The eight input latches (`IN p` reads `input[p]`).
    pub input: [u8; 8],
    /// The 24 output latches (`OUT p` writes `output[p]` for `p < 24`).
    pub output: [u8; 24],
}

impl Default for Machine {
    fn default() -> Self {
        Machine::new()
    }
}

impl Machine {
    /// A machine in the reset state with zeroed memory and latches.
    pub fn new() -> Machine {
        Machine {
            state: State::reset(),
            mem: Box::new([0; MEM_SIZE]),
            input: [0; 8],
            output: [0; 24],
        }
    }

    /// Reset (F11): the state and the **output** latches are cleared; the memory and the input
    /// latches are kept, as on both oracles.
    pub fn reset(&mut self) {
        self.state = State::reset();
        self.output = [0; 24];
    }

    /// The byte at a (14-bit, wrapped) address.
    pub fn peek(&self, addr: u16) -> u8 {
        self.mem[(addr & ADDR_MASK) as usize]
    }

    /// Write a byte at a (14-bit, wrapped) address.
    pub fn poke(&mut self, addr: u16, value: u8) {
        self.mem[(addr & ADDR_MASK) as usize] = value;
    }

    /// The whole memory.
    pub fn memory(&self) -> &[u8; MEM_SIZE] {
        &self.mem
    }

    /// Copy `bytes` into memory at `start`. Atomic: a range that does not fit changes nothing.
    pub fn load(&mut self, bytes: &[u8], start: usize) -> Result<(), MachineError> {
        let end = start
            .checked_add(bytes.len())
            .filter(|&e| e <= MEM_SIZE)
            .ok_or(MachineError::OutOfRange {
                start,
                len: bytes.len(),
            })?;
        self.mem[start..end].copy_from_slice(bytes);
        Ok(())
    }

    /// What the bus returns for the instruction at the program counter: the three bytes at
    /// `pc, pc+1, pc+2` (mod 2^14), the byte at `M`, and the input latch the instruction names.
    pub fn ext(&self) -> Ext {
        let pc = self.state.pc();
        let b0 = self.peek(pc);
        let pin = match decode(b0) {
            Op::In { port } => self.input[(port & 7) as usize],
            _ => 0,
        };
        Ext {
            b0,
            b1: self.peek(pc.wrapping_add(1)),
            b2: self.peek(pc.wrapping_add(2)),
            mval: self.peek(self.state.m_address()),
            pin,
        }
    }

    /// Execute one instruction and perform its bus effects.
    pub fn step(&mut self) -> Step {
        let r = step(&self.state, &self.ext());
        self.state = r.next;
        if r.fx.mem_we {
            self.poke(r.fx.mem_addr, r.fx.mem_wdata);
        }
        if r.fx.io_we {
            self.output[(r.fx.io_port % 24) as usize] = r.fx.io_wdata;
        }
        r
    }

    /// Step until the machine halts (or faults) or `max_steps` instructions have run; returns
    /// how many instructions executed (a halting `HLT` counts, the stutter after it does not).
    pub fn run(&mut self, max_steps: usize) -> usize {
        let mut n = 0;
        while n < max_steps && !self.state.halted {
            self.step();
            n += 1;
        }
        n
    }
}

/// One independent case for [`step_lanes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    /// The starting state.
    pub state: State,
    /// What the bus returned.
    pub ext: Ext,
}

/// Step up to [`LANES`] independent cases in one call.
pub fn step_lanes(cases: &[Case]) -> Result<Vec<Step>, MachineError> {
    if cases.len() > LANES {
        return Err(MachineError::TooManyLanes(cases.len()));
    }
    Ok(cases.iter().map(|c| step(&c.state, &c.ext)).collect())
}
