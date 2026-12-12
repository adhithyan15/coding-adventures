//! A ROM-fed simulation harness for the Ingot-4 top level (spec PF46d section 8
//! and 10).
//!
//! The CPU netlist has no memory: it shows `PC` on `rom_addr` and expects the
//! byte at that address on `rom_data` in the same clock.  [`TopCpu`] plays the
//! external ROM.  Before each rising edge it reads `rom_addr`, looks the byte up
//! in a caller-supplied slice (`0x00`, a `NOP`, beyond the end), drives
//! `rom_data` and ticks the clock on the [`hardware_vm::hnl`] simulator.
//!
//! ```text
//!        ┌───────────── TopCpu ─────────────┐
//!   rom: │ &[u8] ──► rom[rom_addr] ─┐       │
//!        │                          ▼       │
//!        │   rom_addr ◄── HnlSimulator ◄── rom_data, rst, test, clk
//!        └──────────────────────────────────┘
//! ```
//!
//! # Seeing inside
//!
//! The *pins* only show `PC`, `ACC` (or a peeked register), `CY`, `HALTED` and
//! the phase.  To compare with an oracle at every instruction boundary the
//! harness also reads the **flip-flops** by name ([`CpuState`]): all 16
//! registers, the stack entries and pointer, `IR`.  The names come from the
//! kit's naming scheme; [`TopCpu::new`] resolves every one of them once and
//! reports a missing name as [`TopError::MissingState`] instead of guessing.
//!
//! # Hostile ROMs
//!
//! The ROM is arbitrary bytes of arbitrary length.  Nothing here indexes
//! unchecked (`slice::get`), and every loop is bounded: [`TopCpu::retire`] runs at
//! most 2 clocks, [`TopCpu::run`] at most its `max_clocks` argument.  So a
//! program that jumps to itself, falls off the end of a 1-byte ROM, or is
//! made of opcodes the subset does not implement always returns.

use std::collections::HashMap;
use std::fmt;

use gate_netlist_format::Netlist;
use hardware_vm::hnl::{HnlError, HnlSimulator};
use hnl_builder::BuildError;

use crate::top::build_top;

/// Why a harness call failed.  Never a panic.
#[derive(Debug)]
pub enum TopError {
    /// The simulator refused the netlist or an operation.
    Sim(HnlError),
    /// Building the netlist failed.
    Build(BuildError),
    /// The netlist has no flip-flop with this name (it is not an Ingot-4 top
    /// level built by [`build_top`]).
    MissingState(String),
    /// [`TopCpu::peek`] needs a halted machine.
    NotHalted,
    /// The netlist's `rom_addr` port is not a width an Ingot-4 PC can have
    /// (`1..=`[`crate::MAX_PC_WIDTH`]).
    BadWidth(usize),
}

impl fmt::Display for TopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TopError::Sim(e) => write!(f, "simulator: {e}"),
            TopError::Build(e) => write!(f, "build: {e}"),
            TopError::MissingState(n) => write!(f, "no such flip-flop in the netlist: {n}"),
            TopError::NotHalted => f.write_str("the debug peek needs a halted machine"),
            TopError::BadWidth(w) => write!(
                f,
                "rom_addr is {w} bits; an Ingot-4 PC is 1..={} bits",
                crate::MAX_PC_WIDTH
            ),
        }
    }
}

impl std::error::Error for TopError {}

impl From<HnlError> for TopError {
    fn from(e: HnlError) -> Self {
        TopError::Sim(e)
    }
}

/// All architectural state of the CPU, read from the flip-flops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuState {
    /// Program counter.
    pub pc: u16,
    /// Accumulator (4 bits).
    pub acc: u8,
    /// Carry flag.
    pub carry: bool,
    /// `R0..R15`, 4 bits each.
    pub regs: [u8; 16],
    /// The three stack entries in the **kit's** slot order (see
    /// [`CpuState::oracle_stack`]).
    pub stack: [u16; 3],
    /// The stack pointer (`0..=2` in operation).
    pub stack_ptr: u8,
    /// `HALTED`.
    pub halted: bool,
    /// Fetch phase: `true` between the two bytes of a two-byte instruction.
    pub phase: bool,
    /// Instruction register.
    pub ir: u8,
}

impl CpuState {
    /// The stack entries renumbered the way `intel4004-simulator` numbers
    /// them (PF46d section 10.1).
    ///
    /// The kit keeps its pointer **on the top entry** (push: `ptr + 1`, then
    /// write); the oracle's pointer is **next-write** (write, then `ptr + 1`).
    /// Kit slot `k` is oracle slot `k - 1 (mod 3)`, so oracle slot `k` is kit
    /// slot `(k + 1) mod 3`.  The pointer *value* is the same in both.
    pub fn oracle_stack(&self) -> [u16; 3] {
        [self.stack[1], self.stack[2], self.stack[0]]
    }
}

/// Resolved flip-flop positions (indices into `HnlSimulator::state()`).
struct StateMap {
    pc: Vec<usize>,
    acc: Vec<usize>,
    carry: usize,
    regs: Vec<Vec<usize>>,
    stack: Vec<Vec<usize>>,
    sp: Vec<usize>,
    phase: usize,
    halted: usize,
    ir: Vec<usize>,
}

/// What one [`TopCpu::retire`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retired {
    /// `PC` before the instruction (the address of its first byte).
    pub address: u64,
    /// Clocks it took: 1 (one byte) or 2 (two bytes).
    pub clocks: u32,
}

/// How a bounded [`TopCpu::run`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// The CPU executed `HLT`.
    Halted,
    /// The clock budget ran out first.
    ClockLimit,
}

/// Summary of a bounded run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunSummary {
    /// Why the run stopped.
    pub end: RunEnd,
    /// Clocks ticked.
    pub clocks: u64,
    /// Instructions retired (boundaries crossed).
    pub retired: u64,
}

/// The CPU netlist on the HNL simulator, with a ROM model.
pub struct TopCpu {
    sim: HnlSimulator,
    width: usize,
    map: StateMap,
}

impl TopCpu {
    /// Build `ingot4_top_w{width}` and wrap it.
    pub fn build(width: usize) -> Result<Self, TopError> {
        let nl = build_top(width).map_err(TopError::Build)?;
        Self::new(&nl)
    }

    /// Wrap an Ingot-4 top-level netlist (hierarchical or flattened).  The
    /// address width is read from the `rom_addr` port.
    pub fn new(netlist: &Netlist) -> Result<Self, TopError> {
        let sim = HnlSimulator::new(netlist)?;
        let width = sim.read_lanes("rom_addr")?.len();
        // The state readers shift by bit position and pack the PC and stack
        // into `u16`: a wider (crafted) port would overflow the shift or be
        // silently truncated (security review, LOW).
        if width == 0 || width > crate::MAX_PC_WIDTH {
            return Err(TopError::BadWidth(width));
        }
        let index: HashMap<&str, usize> = sim
            .flop_names()
            .into_iter()
            .enumerate()
            .map(|(i, n)| (n, i))
            .collect();
        let find = |name: String| -> Result<usize, TopError> {
            index
                .get(name.as_str())
                .copied()
                .ok_or(TopError::MissingState(name))
        };
        let seq = |prefix: &str, n: usize| -> Result<Vec<usize>, TopError> {
            (0..n).map(|i| find(format!("{prefix}_{i}"))).collect()
        };
        let map = StateMap {
            pc: seq("u_pc_u_pc_q", width)?,
            acc: seq("u_acc_u_q", 4)?,
            carry: find("u_acc_u_q_4".to_string())?,
            regs: (0..16)
                .map(|r| seq(&format!("u_regs_u_r{r}_q"), 4))
                .collect::<Result<_, _>>()?,
            stack: (0..3)
                .map(|k| seq(&format!("u_stack_u_e{k}_q"), width))
                .collect::<Result<_, _>>()?,
            sp: seq("u_stack_u_sp", 2)?,
            phase: find("u_phase_q_0".to_string())?,
            halted: find("u_halted_q_0".to_string())?,
            ir: seq("u_ir_q", 8)?,
        };
        let mut cpu = TopCpu { sim, width, map };
        cpu.reset()?;
        Ok(cpu)
    }

    /// Program-counter width of this CPU.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Reset: assert `rst`, then release it (all flops 0), and park the inputs
    /// at `rom_data = 0`, `test = 0`.
    pub fn reset(&mut self) -> Result<(), TopError> {
        self.sim.set_input("rom_data", 0)?;
        self.sim.set_input("test", 0)?;
        self.sim.set_input("clk", 0)?;
        self.sim.set_input("rst", 1)?;
        self.sim.set_input("rst", 0)?;
        Ok(())
    }

    /// Drive the `TEST` pin.
    pub fn set_test(&mut self, asserted: bool) -> Result<(), TopError> {
        Ok(self.sim.set_input("test", u64::from(asserted))?)
    }

    /// The address on `rom_addr` right now.
    pub fn rom_addr(&self) -> Result<u64, TopError> {
        Ok(self.sim.read("rom_addr")?)
    }

    /// Is the `halted` pin high?
    pub fn halted(&self) -> Result<bool, TopError> {
        Ok(self.sim.read("halted")? == 1)
    }

    /// Is the `phase` pin high (between the two bytes of an instruction)?
    pub fn phase(&self) -> Result<bool, TopError> {
        Ok(self.sim.read("phase")? == 1)
    }

    /// The 4-bit `dbg` pins (`ACC`, or the peeked register while halted).
    pub fn dbg_pins(&self) -> Result<u8, TopError> {
        Ok((self.sim.read("dbg")? & 0xF) as u8)
    }

    /// One clock: the ROM answers `rom[rom_addr]` (`0x00` out of range), then
    /// the rising edge.
    pub fn clock(&mut self, rom: &[u8]) -> Result<(), TopError> {
        let addr = self.rom_addr()?;
        let byte = usize::try_from(addr)
            .ok()
            .and_then(|a| rom.get(a))
            .copied()
            .unwrap_or(0);
        self.sim.set_input("rom_data", u64::from(byte))?;
        self.sim.tick("clk")?;
        Ok(())
    }

    /// Clock until one instruction has retired (at most 2 clocks: the second
    /// byte of a two-byte instruction ends it).  Calling this on a halted
    /// machine just ticks one idle clock.
    pub fn retire(&mut self, rom: &[u8]) -> Result<Retired, TopError> {
        let address = self.rom_addr()?;
        let mut clocks = 0;
        for _ in 0..2 {
            self.clock(rom)?;
            clocks += 1;
            if !self.phase()? {
                break;
            }
        }
        Ok(Retired { address, clocks })
    }

    /// Run from the current state for at most `max_clocks` clocks, stopping
    /// right after the clock that executes `HLT`.  Always terminates.
    pub fn run(&mut self, rom: &[u8], max_clocks: u64) -> Result<RunSummary, TopError> {
        let mut clocks = 0u64;
        let mut retired = 0u64;
        while clocks < max_clocks {
            if self.halted()? {
                return Ok(RunSummary {
                    end: RunEnd::Halted,
                    clocks,
                    retired,
                });
            }
            self.clock(rom)?;
            clocks += 1;
            if !self.phase()? {
                retired += 1;
            }
        }
        let end = if self.halted()? {
            RunEnd::Halted
        } else {
            RunEnd::ClockLimit
        };
        Ok(RunSummary {
            end,
            clocks,
            retired,
        })
    }

    /// The debug peek: with the machine halted, drive `rom_data[3:0]` with
    /// `reg` and read register `R[reg & 15]` from the `dbg` pins.
    pub fn peek(&mut self, reg: u8) -> Result<u8, TopError> {
        if !self.halted()? {
            return Err(TopError::NotHalted);
        }
        self.sim.set_input("rom_data", u64::from(reg & 0xF))?;
        self.dbg_pins()
    }

    /// All architectural state, read from the flip-flops.
    pub fn state(&self) -> CpuState {
        let q = self.sim.state();
        let bits = |idx: &[usize]| -> u64 {
            idx.iter().enumerate().fold(0u64, |v, (i, &j)| {
                v | (u64::from(q.get(j).copied().unwrap_or(false)) << i)
            })
        };
        let m = &self.map;
        let mut regs = [0u8; 16];
        for (r, idx) in regs.iter_mut().zip(&m.regs) {
            *r = bits(idx) as u8;
        }
        let mut stack = [0u16; 3];
        for (e, idx) in stack.iter_mut().zip(&m.stack) {
            *e = bits(idx) as u16;
        }
        CpuState {
            pc: bits(&m.pc) as u16,
            acc: bits(&m.acc) as u8,
            carry: bits(&[m.carry]) == 1,
            regs,
            stack,
            stack_ptr: bits(&m.sp) as u8,
            halted: bits(&[m.halted]) == 1,
            phase: bits(&[m.phase]) == 1,
            ir: bits(&m.ir) as u8,
        }
    }
}
