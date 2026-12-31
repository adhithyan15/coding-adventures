//! # The chip
//!
//! [`Ingot4m`] is the oracle core plus the microcontroller around it. One call to
//! [`Ingot4m::step`] is one instruction and reports how many clocks the netlist takes for it
//! (ING04 sections 6 and 10.2):
//!
//! ```text
//!   one-byte instruction                    1 clock
//!   two-byte (JCN FIM JUN JMS ISZ)          2 clocks
//!   FIN (opcode, then the ROM data read)    2 clocks
//!   halted                                  1 idle clock
//! ```

use crate::error::SimError;
use crate::pins::{InputSync, Pin, PinChange, PinLog, Synced};
use intel4004_simulator::Intel4004Simulator;

/// The size of the on-die ROM: one `rom-port-chip` (ING04 sections 5.3 and 11).
pub const ROM_BYTES: usize = 256;

/// The level of an unused `TEST` pin. The `JCN` bit-0 condition is true when `TEST` reads
/// **0**, so an unused pin is tied high (ING04 section 3.5).
pub const UNUSED_TEST_LEVEL: bool = true;

/// What `RDR` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortWiring {
    /// The input pins: the deployed Ingot-4M (ING04 sections 3.2 F4 and 11).
    #[default]
    Pins,
    /// What `WRR` last wrote: the environment in which both 4004 oracles agree with the chip
    /// (ING04 section 3.3, `single-chip-per-bank`; slice C4).
    LoopBack,
}

/// How the model is wired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Config {
    /// What `RDR` reads.
    pub wiring: PortWiring,
    /// How input pins reach the core.
    pub sync: InputSync,
}

/// What one [`Ingot4m::step`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepReport {
    /// The address of the first byte (the held `PC` when halted).
    pub address: u16,
    /// The first byte, or `None` when the machine was already halted.
    pub opcode: Option<u8>,
    /// The second byte of a two-byte instruction.
    pub operand: Option<u8>,
    /// Clocks spent.
    pub clocks: u8,
}

/// Why [`Ingot4m::run`] stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// `HLT` was executed.
    Halted,
    /// The step budget ran out first.
    StepLimit,
}

/// The architectural state, for a lock-step comparison (ING04 section 10.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Program counter.
    pub pc: u16,
    /// Accumulator.
    pub acc: u8,
    /// Carry.
    pub carry: bool,
    /// `R0..R15`.
    pub regs: [u8; 16],
    /// The three return slots, in the oracles' next-write numbering.
    pub stack: [u16; 3],
    /// Stack pointer.
    pub sp: u8,
    /// `HALTED`.
    pub halted: bool,
    /// The `DCL` latch, `ACC[2:0]` as it was at the last `DCL`.
    pub dcl: u8,
    /// RAM register selected by `SRC`.
    pub src_register: u8,
    /// RAM character selected by `SRC`.
    pub src_character: u8,
    /// Main characters of the one RAM chip.
    pub ram: [[u8; 16]; 4],
    /// Status characters.
    pub status: [[u8; 4]; 4],
    /// The `WRR` latch.
    pub rom_port: u8,
    /// The `WMP` latch.
    pub ram_port: u8,
}

/// The Ingot-4M microcontroller.
pub struct Ingot4m {
    config: Config,
    rom: Vec<u8>,
    /// The oracle core. Its `memory` is exactly the 256-byte ROM, so it refuses by itself any
    /// fetch or jump that would leave it.
    core: Intel4004Simulator,
    rom_port: u8,
    dcl: u8,
    bank_ignored: bool,
    rdr: Synced,
    test: Synced,
    clock: u64,
    log: PinLog,
}

impl Ingot4m {
    /// A chip with `rom` burnt in, wired as deployed. Bytes past the image read `0x00` (`NOP`,
    /// ING04 finding F12).
    pub fn new(rom: &[u8]) -> Result<Self, SimError> {
        Self::with_config(rom, Config::default())
    }

    /// [`Ingot4m::new`] with a chosen wiring.
    pub fn with_config(rom: &[u8], config: Config) -> Result<Self, SimError> {
        if rom.is_empty() {
            return Err(SimError::EmptyRom);
        }
        if rom.len() > ROM_BYTES {
            return Err(SimError::RomTooLarge { bytes: rom.len() });
        }
        let mut image = vec![0u8; ROM_BYTES];
        image[..rom.len()].copy_from_slice(rom);
        let mut core = Intel4004Simulator::new(ROM_BYTES);
        core.memory.copy_from_slice(&image);
        Ok(Ingot4m {
            config,
            rom: image,
            core,
            rom_port: 0,
            dcl: 0,
            bank_ignored: false,
            rdr: Synced::steady(0),
            test: Synced::steady(u8::from(UNUSED_TEST_LEVEL)),
            clock: 0,
            log: PinLog::default(),
        })
    }

    /// The reset pin: every core and RAM flop and both output latches go to 0 (ING04 sections
    /// 3.1 and 6). The ROM stays. Input pins are driven from outside and keep their values, as
    /// do the synchroniser flops, which have no reset (ING05 `input-sync`). The clock count
    /// and the log carry on, so outputs falling to 0 are recorded.
    pub fn reset(&mut self) {
        let (rom_port, ram_port) = (self.rom_port, self.ram_port());
        self.core.reset();
        self.core.memory.copy_from_slice(&self.rom);
        self.rom_port = 0;
        self.dcl = 0;
        self.bank_ignored = false;
        self.log.note(self.clock, Pin::RomPortOut, rom_port, 0);
        self.log.note(self.clock, Pin::RamPortOut, ram_port, 0);
    }

    // ------------------------------------------------------------------ input pins --

    /// Drive the four input pins. Values above 15 are refused.
    pub fn set_rdr_pins(&mut self, value: u8) -> Result<(), SimError> {
        if value > 0xF {
            return Err(SimError::ValueOutOfRange { value });
        }
        self.log
            .note(self.clock, Pin::RdrInput, self.rdr.pin, value);
        self.rdr.pin = value;
        Ok(())
    }

    /// Drive one input pin, `0..=3`, leaving the others.
    pub fn set_rdr_bit(&mut self, bit: u8, high: bool) -> Result<(), SimError> {
        if bit > 3 {
            return Err(SimError::NoSuchPin { bit });
        }
        let mask = 1u8 << bit;
        let value = if high {
            self.rdr.pin | mask
        } else {
            self.rdr.pin & !mask
        };
        self.set_rdr_pins(value)
    }

    /// Drive the `TEST` pin. `false` (low) is the level that makes `JCN` bit 0 true.
    pub fn set_test_pin(&mut self, high: bool) {
        let value = u8::from(high);
        self.log
            .note(self.clock, Pin::TestInput, self.test.pin, value);
        self.test.pin = value;
    }

    // ------------------------------------------------------------------ outputs --

    /// The `WRR` latch.
    pub fn rom_port(&self) -> u8 {
        self.rom_port
    }

    /// The `WMP` latch of the one RAM chip.
    pub fn ram_port(&self) -> u8 {
        self.core.ram_output[0]
    }

    /// The present value of an output group, or `None` for an input group.
    pub fn output(&self, pin: Pin) -> Option<u8> {
        match pin {
            Pin::RomPortOut => Some(self.rom_port()),
            Pin::RamPortOut => Some(self.ram_port()),
            Pin::RdrInput | Pin::TestInput => None,
        }
    }

    /// Every pin change so far, oldest first.
    pub fn pin_log(&self) -> &[PinChange] {
        &self.log.changes
    }

    /// How many changes did not fit in the log (see [`crate::PIN_LOG_CAPACITY`]).
    pub fn pin_log_dropped(&self) -> u64 {
        self.log.dropped
    }

    /// Empty the log.
    pub fn clear_pin_log(&mut self) {
        self.log.clear();
    }

    // ------------------------------------------------------------------ state --

    /// Clock edges since power-on.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Whether `HLT` has been executed.
    pub fn halted(&self) -> bool {
        self.core.halted
    }

    /// Whether a `DCL` since reset asked for a bank other than 0. Ingot-4M has one RAM chip
    /// and ignores `DCL` (ING04 section 7, R1), so such a program behaves differently here
    /// from the four-bank oracles; the slice K4 guard rejects it.
    pub fn bank_ignored(&self) -> bool {
        self.bank_ignored
    }

    /// The architectural state.
    pub fn snapshot(&self) -> Snapshot {
        let c = &self.core;
        let mut regs = [0u8; 16];
        for (slot, value) in regs.iter_mut().zip(&c.registers) {
            *slot = *value;
        }
        Snapshot {
            // Both fit: the PC is at most 0x100 and the stack pointer below 3.
            pc: c.pc as u16,
            acc: c.accumulator,
            carry: c.carry,
            regs,
            stack: c.hw_stack,
            sp: c.stack_pointer as u8,
            halted: c.halted,
            dcl: self.dcl,
            src_register: c.ram_register as u8,
            src_character: c.ram_character as u8,
            ram: c.ram[0],
            status: c.ram_status[0],
            rom_port: self.rom_port,
            ram_port: self.ram_port(),
        }
    }

    // ------------------------------------------------------------------ execution --

    /// Execute one instruction.
    ///
    /// The oracle core does the work, except in five places:
    ///
    /// | case | what the chip does | spec |
    /// |---|---|---|
    /// | `0x02..=0x0F`, `0xFE`, `0xFF` | one-byte `NOP` (the oracle reports an error) | 4.4 |
    /// | `JCN` with bit 0 set and `TEST` low | the pin condition is true | 3.5 |
    /// | `RDR` | reads the input pins, not the `WRR` latch ([`PortWiring::Pins`]) | 3.2 F4, 11 |
    /// | `DCL` | latched, then ignored: there is one RAM chip | 7 (R1) |
    /// | halted | one idle clock, nothing changes | 6 |
    ///
    /// An error leaves the chip exactly as it was, clock included.
    pub fn step(&mut self) -> Result<StepReport, SimError> {
        let address = self.core.pc;
        if self.core.halted {
            self.advance(1);
            return Ok(StepReport {
                address: address as u16,
                opcode: None,
                operand: None,
                clocks: 1,
            });
        }
        let opcode = self.core.memory.get(address).copied();
        let two_bytes = matches!(opcode, Some(op) if is_two_byte(op));
        let operand = if two_bytes {
            self.core.memory.get(address + 1).copied()
        } else {
            None
        };
        // FIN is one byte long but spends a second clock reading the ROM.
        let is_fin = matches!(opcode, Some(op) if op & 0xF1 == 0x30);
        let clocks = if two_bytes || is_fin { 2 } else { 1 };
        let ram_port_before = self.ram_port();
        let rom_port_before = self.rom_port;

        match (opcode, operand) {
            (Some(0x02..=0x0F | 0xFE..=0xFF), _) => self.core.pc = address + 1,
            (Some(op @ 0x10..=0x1F), Some(low))
                if op & 0x1 != 0 && self.test.seen(self.config.sync, clocks) == 0 =>
            {
                self.jcn_with_test_asserted(op, low)?;
            }
            (Some(0xEA), _) if self.config.wiring == PortWiring::Pins => {
                // Lend the core the pins for this one read; our latch is kept apart.
                self.core.rom_port = self.rdr.seen(self.config.sync, clocks);
                let result = self.core.step();
                self.core.rom_port = self.rom_port;
                result.map_err(SimError::Core)?;
            }
            // Everything else, including a fetch past the ROM, which the core refuses.
            _ => {
                let acc = self.core.accumulator;
                self.core.step().map_err(SimError::Core)?;
                match opcode {
                    Some(0xE2) => self.rom_port = self.core.rom_port,
                    Some(0xFD) => {
                        self.dcl = acc & 0x7;
                        self.bank_ignored |= self.core.ram_bank != 0;
                        self.core.ram_bank = 0;
                    }
                    _ => {}
                }
            }
        }

        self.advance(clocks);
        let ram_port = self.ram_port();
        self.log
            .note(self.clock, Pin::RomPortOut, rom_port_before, self.rom_port);
        self.log
            .note(self.clock, Pin::RamPortOut, ram_port_before, ram_port);
        Ok(StepReport {
            address: address as u16,
            opcode,
            operand,
            clocks,
        })
    }

    /// Step until `HLT` or until `max_steps` instructions have run.
    pub fn run(&mut self, max_steps: usize) -> Result<RunOutcome, SimError> {
        for _ in 0..max_steps {
            if self.halted() {
                break;
            }
            self.step()?;
        }
        Ok(if self.halted() {
            RunOutcome::Halted
        } else {
            RunOutcome::StepLimit
        })
    }

    fn advance(&mut self, clocks: u8) {
        self.rdr.tick(clocks);
        self.test.tick(clocks);
        self.clock = self.clock.saturating_add(u64::from(clocks));
    }

    /// `JCN` when the pin condition is true. The conditions are ORed, so the OR is true
    /// whatever `ACC` and `CY` hold, and bit 3 (invert) alone decides:
    ///
    /// ```text
    ///   invert = 0  ->  jump            invert = 1  ->  fall through
    /// ```
    ///
    /// `JCN` changes only the `PC`, so it is done here rather than in the core, which has no
    /// `TEST` pin. The target page is that of the next instruction.
    fn jcn_with_test_asserted(&mut self, opcode: u8, low: u8) -> Result<(), SimError> {
        let next = self.core.pc + 2;
        let target = if opcode & 0x8 == 0 {
            (next & 0xF00) | usize::from(low)
        } else {
            next
        };
        if opcode & 0x8 == 0 && target >= ROM_BYTES {
            return Err(SimError::Core(
                intel4004_simulator::Intel4004Error::AddressOutOfRange {
                    address: target,
                    capacity: ROM_BYTES,
                },
            ));
        }
        self.core.pc = target;
        Ok(())
    }
}

/// `JCN FIM JUN JMS ISZ`. `0x2_` is `FIM` when the low bit is 0 and `SRC` when it is 1.
fn is_two_byte(opcode: u8) -> bool {
    matches!(opcode >> 4, 0x1 | 0x4 | 0x5 | 0x7) || opcode & 0xF1 == 0x20
}
