//! # The lock-step RAM and port environment (spec section 4)
//!
//! RAM, status characters, output ports, the ROM port and the `SRC` address latch are not in
//! the core. To compare anything with the 4004 oracles (which model the whole system) the core
//! needs something to talk to; this module is that something.
//!
//! **This is a lock-step environment, not a reference model.** It exists for lock-step tests and
//! fuzzing only. No brick claim cites it, and it is not the specification of the RAM or port
//! chips (ING05 `brick-models` is). Because a second model of the same thing can drift,
//!
//! > TODO(#21579, #21580): when `ram-model` (ING05 B3, issue #21579) and the port side,
//! > `port-latch` / `gpio` (ING05 B4, issue #21580), land, add a differential test between this
//! > environment and those models. The ING07 chip-local `port-model` (I8-25a, issue #21833) is
//! > a consumer of the port bricks, not their owner. Slice C4 (#21603) reuses this environment
//! > and does not write a third.
//!
//! ## State (spec section 4.1)
//!
//! | field | shape | oracle field |
//! |---|---|---|
//! | `ram` | 4 banks x 4 registers x 16 characters, 4 bits | `ram` |
//! | `status` | 4 x 4 x 4 characters | `ram_status` |
//! | `outputs` | one latch per bank, written by `WMP` | `ram_output` |
//! | `rom_port` | one latch for the whole system | `rom_port` |
//! | `src` | register (2 bits) and character (4 bits), `Broadcast` | `ram_register`, `ram_character` |
//!
//! ## The slave rule
//!
//! `src_strobe` takes priority: `opa` is **not** decoded during `SRC`. Without that rule
//! every `SRC` (command line set, `opa = 0`, `wdata = 0`) would be a `WRM` of 0.
//!
//! ## `src` as four latches
//!
//! With `Broadcast` every bank latches the same address, so the four entries of [`Env::src`]
//! are always equal in the healthy model; [`Env::src_address`] reads the one the current bank
//! selects. Only the `SrcLatchSelectedOnly` defect lets them differ.

use crate::concrete::{fetch_addresses_scalar, step_one, Case, CoreState, IoValues, Outcome};
use crate::defect::Defect;
use crate::error::IsaError;
use crate::step::Isa;
use cpu_lockstep::ext::{nibble_digest, ExtState, SrcLatch};

/// Main characters: bank, register, character.
pub type Ram = [[[u8; 16]; 4]; 4];
/// Status characters: bank, register, index.
pub type Status = [[[u8; 4]; 4]; 4];

/// The memory and port state around the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Env {
    /// Main RAM characters.
    pub ram: Ram,
    /// Status characters.
    pub status: Status,
    /// RAM output-port latches, one per bank.
    pub outputs: [u8; 4],
    /// The single ROM-port latch.
    pub rom_port: u8,
    /// The `SRC` latch of each bank: `bits 5:4` register, `bits 3:0` character.
    pub src: [u8; 4],
}

impl Env {
    /// The reset state (spec section 7.4): everything 0.
    pub fn reset() -> Env {
        Env {
            ram: [[[0; 16]; 4]; 4],
            status: [[[0; 4]; 4]; 4],
            outputs: [0; 4],
            rom_port: 0,
            src: [0; 4],
        }
    }

    /// Latch `value[5:0]` in every bank (what a `Broadcast` `SRC` does).
    pub fn set_src(&mut self, value: u8) {
        self.src = [value & 0x3F; 4];
    }

    /// The latched address of the bank `dcl` selects: `(register, character)`.
    pub fn src_address(&self, dcl: u8) -> (u8, u8) {
        let v = self.src[usize::from(dcl & 3)];
        ((v >> 4) & 3, v & 0xF)
    }

    /// The nibble the outside world returns for this request (spec section 4.2). `dcl` is
    /// the core's latch (it matters only to the per-bank mutant's address).
    pub fn read(&self, io: &IoValues, dcl: u8, defect: Option<Defect>) -> u8 {
        if !io.exec || io.src_strobe {
            return 0;
        }
        let (r, c) = self.src_address(dcl);
        let (r, c) = (usize::from(r), usize::from(c));
        if io.cm_ram != 0 {
            let bank = storage_bank(io.cm_ram, defect);
            return match io.opa {
                0x8 | 0x9 | 0xB => self.ram[bank][r][c],
                0xC..=0xF => self.status[bank][r][usize::from(io.opa - 0xC)],
                _ => 0,
            };
        }
        if io.cm_rom && io.opa == 0xA {
            return self.rom_port; // loop-back: the oracle behaviour
        }
        0
    }

    /// Apply the request's write at the end of the executing step (spec section 4.3).
    pub fn write(&mut self, io: &IoValues, dcl: u8, defect: Option<Defect>) {
        if !io.exec {
            return;
        }
        let (r, c) = self.src_address(dcl);
        let (r, c) = (usize::from(r), usize::from(c));
        if io.src_strobe {
            if defect == Some(Defect::SrcDecodedAsWrm) && io.cm_ram != 0 {
                self.ram[storage_bank(io.cm_ram, defect)][r][c] = io.wdata;
            }
            if defect == Some(Defect::SrcLatchSelectedOnly) {
                self.src[io.cm_ram.trailing_zeros().min(3) as usize] = io.src & 0x3F;
            } else {
                self.set_src(io.src);
            }
            return;
        }
        if io.cm_ram != 0 {
            let bank = storage_bank(io.cm_ram, defect);
            match io.opa {
                0x0 => self.ram[bank][r][c] = io.wdata,
                0x1 => {
                    let port = if defect == Some(Defect::WmpIgnoresBank) {
                        0
                    } else {
                        io.cm_ram.trailing_zeros().min(3) as usize
                    };
                    self.outputs[port] = io.wdata;
                }
                0x4..=0x7 => {
                    let k = usize::from(io.opa - 4);
                    if defect == Some(Defect::StatusWritesMain) {
                        self.ram[bank][r][k] = io.wdata;
                    } else {
                        self.status[bank][r][k] = io.wdata;
                    }
                }
                _ => {}
            }
        } else if io.cm_rom && io.opa == 0x2 {
            self.rom_port = io.wdata;
        }
    }

    /// The extended lock-step state for `cpu-lockstep`; `dcl` is the 2-bit bank.
    pub fn ext_state(&self, dcl: u8) -> ExtState {
        let (register, character) = self.src_address(dcl);
        ExtState {
            ram: Some(nibble_digest(
                self.ram.as_flattened().as_flattened().iter().copied(),
            )),
            status: Some(nibble_digest(
                self.status.as_flattened().as_flattened().iter().copied(),
            )),
            outputs: Some(self.outputs),
            rom_port: Some(self.rom_port),
            dcl: Some(dcl & 3),
            src: Some(SrcLatch {
                register,
                character,
            }),
        }
    }
}

/// Which bank of storage the selected command line addresses (`cm_ram` is one-hot here).
fn storage_bank(cm_ram: u8, defect: Option<Defect>) -> usize {
    let bank = cm_ram.trailing_zeros().min(3) as usize;
    if defect == Some(Defect::RamBanksAliased) && bank == 1 {
        0
    } else {
        bank
    }
}

/// Core plus environment: what the 4004 oracles describe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    /// The core.
    pub core: CoreState,
    /// Memory and ports.
    pub env: Env,
}

impl System {
    /// Everything zero.
    pub fn reset() -> System {
        System {
            core: CoreState::default(),
            env: Env::reset(),
        }
    }

    /// The extended state for lock-step comparison.
    pub fn ext_state(&self) -> ExtState {
        self.env.ext_state(self.core.dcl)
    }
}

/// One instruction of the system model: fetch from `rom` (bytes beyond its end read as 0),
/// ask the core for `io`, let the environment answer `rdata`, step, then apply the write.
///
/// Because `io` does not depend on `rdata` (spec 3.1), the core is evaluated with `rdata = 0`
/// first and again only if the environment answers something else.
pub fn system_step(
    isa: &Isa,
    sys: &mut System,
    rom: &[u8],
    test: u8,
    core_en: bool,
    defect: Option<Defect>,
) -> Result<Outcome, IsaError> {
    let mask = (1usize << isa.width()) - 1;
    let fetch = |a: usize| rom.get(a & mask).copied().unwrap_or(0);
    let pc = usize::from(sys.core.arch.pc) & mask;
    let byte0 = fetch(pc);
    let (_, second) = fetch_addresses_scalar(isa, &sys.core, byte0, core_en, defect)?;
    let mut case = Case {
        state: sys.core,
        byte0,
        byte1: fetch(pc + 1),
        fin_byte: fetch(usize::from(second)),
        rdata: 0,
        test,
        core_en,
    };
    let mut out = step_one(isa, &case, defect)?;
    let data = sys.env.read(&out.io, sys.core.dcl, defect);
    if data != 0 {
        case.rdata = data;
        out = step_one(isa, &case, defect)?;
    }
    // The FinUsesNewR0R1 mutant: write the pair, re-form the address and read again.
    if defect == Some(Defect::FinUsesNewR0R1) && byte0 >> 4 == 3 && byte0 & 1 == 0 && out.io.exec {
        // The page of the first fetch, the offset from the NEW R0:R1.
        let offset = (out.next.arch.regs[0] << 4) | out.next.arch.regs[1];
        case.fin_byte = fetch((usize::from(second) & !0xFF) | usize::from(offset));
        out = step_one(isa, &case, defect)?;
    }
    sys.env.write(&out.io, sys.core.dcl, defect);
    sys.core = out.next;
    Ok(out)
}
