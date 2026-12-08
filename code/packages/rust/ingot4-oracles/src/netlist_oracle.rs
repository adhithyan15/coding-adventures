//! [`NetlistOracle`]: the Ingot-4 CPU netlist as a lock-step [`Oracle`].
//!
//! ```text
//!   program bytes --load--> ROM image
//!                              |
//!   step():  rom_addr --> ROM --> rom_data --> clock ...   (1 or 2 clocks)
//!               |                                          until phase == 0
//!               +-- the instruction boundary (PF46d section 4.1): after a clock
//!                   the machine is between instructions iff the `phase` flop is 0
//!   state(): the flip-flops, by name  -->  ArchState
//! ```
//!
//! ## What one `step` is
//!
//! One retired instruction.  The adapter reads `rom_addr` (the netlist's own PC),
//! clocks the CPU with [`TopCpu::retire`] (one clock for a one-byte instruction,
//! two for `JCN FIM JUN JMS`) and reads the state at the boundary.  Clock counts
//! are not compared with the other oracles (PF46 section 10.1).
//!
//! ## Mapping into the normalised trace
//!
//! | trace field | where it comes from |
//! |---|---|
//! | `pc_before` | the `rom_addr` pins before the first clock (the netlist's own PC) |
//! | `mnemonic` | the byte the ROM put on `rom_data` for that fetch, through [`opcodes::decode`](crate::opcodes::decode) (an independent table; see that module) |
//! | `acc`, `carry`, `r0..r15` | the flops `u_acc_u_q_*`, `u_regs_u_r<n>_q_*` |
//! | `pc` | the PC flops (W bits; the netlist wraps at 2^W) |
//! | `stack_ptr` | the pointer flops, as an integer |
//! | `stack[k]` | **kit slot `(k+1) % 3`** (PF46d section 10.1): the kit keeps its pointer *on* the top entry, the 4004 oracles keep it at the *next write* slot, so kit slot `k` is oracle slot `k-1` |
//! | `halted` | the `HALTED` flop |
//!
//! ## Where the netlist is *defined* to differ (PF46d section 10.2)
//!
//! The adapter never fakes agreement.  Three cases, each reported in its own way:
//!
//! | case | what the netlist does | what the adapter does |
//! |---|---|---|
//! | opcode outside the 21-opcode subset | one-byte `NOP` | the instruction executes (the clocks run) and `step()` returns `Err` naming the byte; recorded as [`Undefined::OutOfSubset`].  Against an oracle that implements the opcode the runner then reports a `step` divergence; against ones that also refuse it, the run ends in `AllOraclesFailed` |
//! | the PC passes 2^W by falling through | wraps to 0 | the step succeeds with the wrapped PC; recorded as [`Undefined::PcWrapped`]; the 4004 oracles keep counting, so the next row's `pc_before` (or the final PC) diverges |
//! | a `JUN`/`JMS` target with bits above W | the high bits are dropped (W = 8 has only the second byte) | step succeeds with the truncated target; recorded as [`Undefined::JumpTruncated`]; the PCs diverge |
//!
//! [`NetlistOracle::undefined`] returns what was recorded since the last
//! `load`, so a caller can say *why* a run diverged, and a caller that wants a
//! clean run can require the list to be empty.
//!
//! ## Pins and the halt freeze
//!
//! `state()` reads flip-flops, so faults on the way to a *pin* (the debug mux) or in
//! the halt gating would never reach a comparison.  After every instruction
//! `check_pins` requires the `halted` and `phase` pins to equal their flops and
//! `dbg` to show `ACC`; at the halt it also peeks all 16 registers through `dbg` and
//! clocks the halted machine with writer opcodes to prove it is frozen
//! (PF46d section 5).  A disagreement is an `Err` from `step()`.
//!
//! ## Warm-up
//!
//! A freshly built simulator has every flop at 0, so a `DFF_R` whose reset pin
//! was cut is indistinguishable from a good one *until the machine is dirty*.
//! Whenever the adapter builds a simulator (healthy or mutated) it first runs a
//! short scrambling program (`WARM_UP`: every register, ACC, CY, the stack and
//! the PC dirty, then HLT), asserts reset, leaves the fetch phase high with the
//! IR dirty, and asserts reset again.  A healthy design is back at the
//! power-on state; a design with a broken reset is not, and the runner's step-0
//! comparison (or the first instruction) sees it.  One reset-path fault cannot be
//! seen this way: a single dirty state cannot set both stack-pointer bits, since
//! `3` is not a pointer value in operation.
//!
//! ## Hostile input
//!
//! `load` accepts any bytes up to the 2^W address space.  Nothing indexes
//! unchecked, every loop is bounded (`retire` runs at most two clocks) and no
//! path panics.

use crate::mutants::{apply, plan, Fault, Mutation};
use crate::opcodes::{decode, Decoded};
use cpu_lockstep::{ArchState, GateMutable, Oracle, OracleError, Retired};
use gate_netlist_format::{Instance, Netlist};
use ingot4_netlist::{build_top, CpuState, TopCpu, TopError, MAX_PC_WIDTH};

/// Most [`Undefined`] events kept per run (a program that wraps in a loop would
/// otherwise grow the list without bound).
pub const MAX_UNDEFINED: usize = 16;

/// Largest warm-up clock budget (the warm-up program is 60 clocks long; this is a
/// bound, not a target).
const WARM_UP_CLOCKS: u64 = 400;

/// Opcodes clocked into a halted machine by the freeze check: `LDM 15`, `CMC`,
/// `XCH R15`, `JMS` (first byte), `BBL 15`, `JCN` (first byte), `FIM` (first byte).
const FREEZE_PROBES: [u8; 7] = [0xDF, 0xF3, 0xBF, 0x5F, 0xCF, 0x1F, 0x2E];

/// A case where the netlist and the 4004 oracles legitimately differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undefined {
    /// The netlist fetched an opcode outside the subset and executed a `NOP`.
    OutOfSubset {
        /// Address of the instruction.
        address: u16,
        /// The opcode byte.
        byte: u8,
    },
    /// The PC fell through past 2^W and wrapped.
    PcWrapped {
        /// Address of the instruction that crossed the end of the address space.
        address: u16,
        /// The address it would have reached without wrapping.
        next: u32,
    },
    /// A `JUN`/`JMS` target had bits the PC does not have.
    JumpTruncated {
        /// Address of the jump.
        address: u16,
        /// The 12-bit target the instruction encodes.
        target: u16,
    },
}

/// The scrambling program run by the warm-up (see the module docs).
///
/// ```text
///   00  FIM P0..P7,0xFF  (R0..R15 = 15)      10  LDM 15         11  CMC  (CY = 1)
///   12  JMS 0x30   30  JMS 0x40   40  JMS 0x50   50  JMS 0x60   60  HLT
/// ```
/// Four calls fill all three stack entries and leave the pointer at 1.
const WARM_UP: [u8; 0x61] = {
    let mut rom = [0u8; 0x61];
    let mut p = 0;
    while p < 8 {
        rom[2 * p] = 0x20 | (2 * p as u8);
        rom[2 * p + 1] = 0xFF;
        p += 1;
    }
    rom[0x10] = 0xDF; // LDM 15
    rom[0x11] = 0xF3; // CMC: CY 0 -> 1
    rom[0x12] = 0x50; // JMS 0x030
    rom[0x13] = 0x30;
    rom[0x30] = 0x50; // JMS 0x040
    rom[0x31] = 0x40;
    rom[0x40] = 0x50; // JMS 0x050
    rom[0x41] = 0x50;
    rom[0x50] = 0x50; // JMS 0x060
    rom[0x51] = 0x60;
    rom[0x60] = 0x01; // HLT
    rom
};

/// First byte of a two-byte `JUN`: one clock leaves the fetch phase high.
const WARM_UP_TAIL: [u8; 2] = [0x40, 0xFF];

/// The Ingot-4 netlist as an [`Oracle`] and a [`GateMutable`].
pub struct NetlistOracle {
    name: String,
    width: usize,
    /// The healthy flattened netlist.  Always healthy: a mutation is applied to
    /// one instance only while a simulator is being built, then reverted.
    flat: Netlist,
    plan: Vec<Mutation>,
    cpu: TopCpu,
    active: Option<usize>,
    rom: Vec<u8>,
    undefined: Vec<Undefined>,
    clocks: u64,
}

impl NetlistOracle {
    /// Build the Ingot-4 top level at PC width `width` (8 = Tiny Tapeout,
    /// 12 = architectural) and wrap it.
    pub fn new(width: usize) -> Result<Self, OracleError> {
        let top = build_top(width).map_err(OracleError::new)?;
        Self::from_netlist(&top)
    }

    /// Wrap an Ingot-4 top-level netlist (hierarchical or flat); the width is
    /// read from its `rom_addr` port.  Fails, with the missing flop named, if it
    /// is not an Ingot-4 top level.
    pub fn from_netlist(netlist: &Netlist) -> Result<Self, OracleError> {
        let flat = netlist.flatten().map_err(OracleError::new)?;
        check_width(rom_addr_width(&flat))?;
        let cpu = healthy_cpu(&flat)?;
        let width = cpu.width();
        let plan = plan(&flat);
        Ok(NetlistOracle {
            name: format!("ingot4-netlist-w{width}"),
            width,
            flat,
            plan,
            cpu,
            active: None,
            rom: Vec::new(),
            undefined: Vec::new(),
            clocks: 0,
        })
    }

    /// The PC width (address bits).
    pub fn width(&self) -> usize {
        self.width
    }

    /// The healthy flattened netlist (for structural analysis).
    pub fn netlist(&self) -> &Netlist {
        &self.flat
    }

    /// The undefined-behaviour events seen since the last `load` (at most
    /// [`MAX_UNDEFINED`]).
    pub fn undefined(&self) -> &[Undefined] {
        &self.undefined
    }

    /// Clocks ticked since the last `load`.
    pub fn clocks(&self) -> u64 {
        self.clocks
    }

    /// The plan entry for mutant `index`.
    pub fn mutation(&self, index: usize) -> Option<&Mutation> {
        self.plan.get(index)
    }

    fn record(&mut self, event: Undefined) {
        if self.undefined.len() < MAX_UNDEFINED {
            self.undefined.push(event);
        }
    }

    /// The ROM byte at `address` (`0x00` beyond the image, as in `TopCpu`).
    fn fetch(&self, address: u64) -> u8 {
        usize::try_from(address)
            .ok()
            .and_then(|a| self.rom.get(a))
            .copied()
            .unwrap_or(0)
    }

    /// Classify the retired instruction and record the PC-range cases.
    fn classify(
        &mut self,
        address: u64,
        byte: u8,
        clocks: u32,
        pc_after: u16,
    ) -> Result<Decoded, OracleError> {
        let at = u16::try_from(address).unwrap_or(u16::MAX);
        let Some(d) = decode(byte) else {
            self.record(Undefined::OutOfSubset { address: at, byte });
            return Err(OracleError::new(format!(
                "opcode {byte:#04x} at {address:#05x} is outside the Ingot-4 subset: the netlist executed a NOP (PF46d 10.2)"
            )));
        };
        if clocks != u32::from(d.len) {
            return Err(OracleError::new(format!(
                "{} at {address:#05x} took {clocks} clock(s), the opcode table says {} byte(s)",
                d.mnemonic, d.len
            )));
        }
        let size = 1u64 << self.width;
        let next = address + u64::from(d.len);
        // Only an instruction that falls through (or may, like JCN and ISZ,
        // whose same-page target is also past the end) can wrap.  JUN, JMS
        // and BBL set the PC outright: one that lands on the wrapped
        // address is a jump, not a wrap.
        let sets_pc = matches!(d.mnemonic, "JUN" | "JMS" | "BBL");
        if !sets_pc && next >= size && u64::from(pc_after) == next & (size - 1) {
            self.record(Undefined::PcWrapped {
                address: at,
                next: u32::try_from(next).unwrap_or(u32::MAX),
            });
        }
        if matches!(d.mnemonic, "JUN" | "JMS") {
            let second = self.fetch((address + 1) & (size - 1));
            let target = (u16::from(byte & 0xF) << 8) | u16::from(second);
            if u64::from(target) >= size {
                self.record(Undefined::JumpTruncated {
                    address: at,
                    target,
                });
            }
        }
        Ok(d)
    }

    /// Cross-check the output pins against the flip-flops the state is read from.
    ///
    /// `state()` reads flops, so a fault on the way to a *pin* (the debug mux)
    /// would never reach the comparison.  After every instruction the adapter
    /// therefore also requires `halted` and `phase` to equal their flops (`TopCpu`
    /// has no accessor for the `cy` pin, which is the carry flop's output), `dbg` to show `ACC`, and, once the machine has halted,
    /// the debug peek to return every register `R0..R15`.
    fn check_pins(&mut self, s: &CpuState) -> Result<(), OracleError> {
        let pin = |what: &str, pins: u64, flop: u64| -> Result<(), OracleError> {
            if pins == flop {
                Ok(())
            } else {
                Err(OracleError::new(format!(
                    "pin {what} reads {pins:#x} but its flip-flop holds {flop:#x}"
                )))
            }
        };
        let e = OracleError::new;
        pin(
            "halted",
            u64::from(self.cpu.halted().map_err(e)?),
            u64::from(s.halted),
        )?;
        pin(
            "phase",
            u64::from(self.cpu.phase().map_err(e)?),
            u64::from(s.phase),
        )?;
        if s.halted {
            for (r, &want) in s.regs.iter().enumerate() {
                // `r` < 16, so the cast cannot truncate.
                let got = self.cpu.peek(r as u8).map_err(e)?;
                pin(&format!("dbg (peek R{r})"), u64::from(got), u64::from(want))?;
            }
            self.check_frozen(s)
        } else {
            pin(
                "dbg (ACC)",
                u64::from(self.cpu.dbg_pins().map_err(e)?),
                u64::from(s.acc),
            )
        }
    }

    /// PF46d section 5: once halted, *nothing* changes "whatever `rom_data` does".
    ///
    /// The 4004 oracles stop at `HLT`, so lock-step never clocks a halted netlist
    /// and the halt gating (`run = NOT halted` on every write enable) would go
    /// unchecked.  At the halt the adapter therefore clocks the halted machine once
    /// with each of [`FREEZE_PROBES`] on the ROM data pins (writers of the
    /// accumulator, carry, registers, stack and PC, and the first byte of a
    /// two-byte instruction) and requires every flip-flop, the fetch phase and the
    /// instruction register included, to hold.
    fn check_frozen(&mut self, s: &CpuState) -> Result<(), OracleError> {
        for op in FREEZE_PROBES {
            let probe = vec![op; 1usize << self.width];
            self.cpu.clock(&probe).map_err(OracleError::new)?;
            if self.cpu.state() != *s {
                return Err(OracleError::new(format!(
                    "the halted netlist changed state when {op:#04x} was on rom_data (PF46d section 5)"
                )));
            }
        }
        Ok(())
    }

    /// A simulator built from the netlist with mutant `index` applied.
    ///
    /// The edit is made to the one instance in place, the simulator is built, and the
    /// instance is put back before anything else happens, so `flat` is healthy again
    /// whatever the outcome.
    fn build_mutant(&mut self, index: usize) -> Result<TopCpu, OracleError> {
        let m = self.plan.get(index).cloned().ok_or_else(|| {
            OracleError::new(format!(
                "mutation {index} out of range (0..{})",
                self.plan.len()
            ))
        })?;
        let original = edit(&mut self.flat, m.cell, m.fault)?;
        let built = warmed_up(&self.flat);
        restore(&mut self.flat, m.cell, original);
        built
    }
}

/// The instance `cell` of the top module, mutably.
fn instance_mut(flat: &mut Netlist, cell: usize) -> Option<&mut Instance> {
    let top = flat.top.clone();
    flat.modules
        .get_mut(&top)
        .and_then(|module| module.instances.get_mut(cell))
}

/// Apply `fault` to instance `cell`; return the original instance for [`restore`].
fn edit(flat: &mut Netlist, cell: usize, fault: Fault) -> Result<Instance, OracleError> {
    let inst = instance_mut(flat, cell)
        .ok_or_else(|| OracleError::new("mutation plan does not match the netlist"))?;
    let original = inst.clone();
    if apply(inst, fault) {
        Ok(original)
    } else {
        *inst = original;
        Err(OracleError::new(format!(
            "{fault:?} does not apply to its cell"
        )))
    }
}

/// Put `original` back in slot `cell` (it was just read from there, so it exists).
fn restore(flat: &mut Netlist, cell: usize, original: Instance) {
    let _ = instance_mut(flat, cell).map(|slot| *slot = original);
}

/// A simulator for `flat`, warmed up (see the module docs).
fn warmed_up(flat: &Netlist) -> Result<TopCpu, OracleError> {
    let mut cpu = TopCpu::new(flat).map_err(OracleError::new)?;
    warm_up(&mut cpu).map_err(OracleError::new)?;
    Ok(cpu)
}

/// The width of the top module's `rom_addr` port (0 when there is none).
fn rom_addr_width(flat: &Netlist) -> u32 {
    flat.modules
        .get(&flat.top)
        .and_then(|m| m.ports.iter().find(|p| p.name == "rom_addr"))
        .map_or(0, |p| p.width)
}

/// A caller-supplied netlist sets the PC width, and the oracle shifts by it
/// (`1 << W`) and sizes its halt-freeze probe ROM at 2^W bytes.  Only the
/// widths the Ingot-4 PC can be built at are accepted: `1..=`
/// [`MAX_PC_WIDTH`] (16).  Without this a crafted 64-bit `rom_addr` would
/// overflow the shift, and a 40-bit one would ask for a terabyte probe ROM
/// (security review, LOW).
fn check_width(width: u32) -> Result<(), OracleError> {
    if width == 0 || width as usize > MAX_PC_WIDTH {
        return Err(OracleError::new(format!(
            "the netlist's rom_addr port is {width} bits; an Ingot-4 PC is 1..={MAX_PC_WIDTH}"
        )));
    }
    Ok(())
}

fn healthy_cpu(flat: &Netlist) -> Result<TopCpu, OracleError> {
    warmed_up(flat)
}

/// Scramble the machine, reset, leave the phase high, reset again.
fn warm_up(cpu: &mut TopCpu) -> Result<(), TopError> {
    cpu.run(&WARM_UP, WARM_UP_CLOCKS)?;
    cpu.reset()?;
    cpu.clock(&WARM_UP_TAIL)?;
    cpu.reset()
}

impl Oracle for NetlistOracle {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self) {
        self.rom.clear();
        self.undefined.clear();
        self.clocks = 0;
        // `TopCpu::reset` only drives ports `TopCpu::new` has already resolved, so it
        // cannot fail; if it ever did, the next `state()` would show it.
        let _ = self.cpu.reset();
    }

    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        let size = 1usize << self.width;
        if program.len() > size {
            return Err(OracleError::new(format!(
                "program of {} bytes does not fit the {}-bit address space ({size} bytes)",
                program.len(),
                self.width
            )));
        }
        self.rom = program.to_vec();
        self.undefined.clear();
        self.clocks = 0;
        Ok(())
    }

    fn step(&mut self) -> Result<Retired, OracleError> {
        if self.cpu.halted().map_err(OracleError::new)? {
            return Err(OracleError::new("the netlist is halted"));
        }
        let address = self.cpu.rom_addr().map_err(OracleError::new)?;
        let byte = self.fetch(address);
        let retired = self.cpu.retire(&self.rom).map_err(OracleError::new)?;
        self.clocks += u64::from(retired.clocks);
        let after = self.cpu.state();
        if after.phase {
            return Err(OracleError::new(format!(
                "no instruction boundary after {} clocks at {address:#05x}",
                retired.clocks
            )));
        }
        let d = self.classify(address, byte, retired.clocks, after.pc)?;
        self.check_pins(&after)?;
        Ok(Retired {
            pc_before: u16::try_from(address).unwrap_or(u16::MAX),
            mnemonic: d.mnemonic.to_string(),
        })
    }

    fn state(&self) -> Result<ArchState, OracleError> {
        let s = self.cpu.state();
        Ok(ArchState {
            acc: s.acc,
            carry: s.carry,
            regs: s.regs,
            pc: s.pc,
            stack: s.oracle_stack(),
            stack_ptr: s.stack_ptr,
            halted: s.halted,
        })
    }
}

impl GateMutable for NetlistOracle {
    fn mutation_count(&self) -> usize {
        self.plan.len()
    }

    fn mutation_label(&self, index: usize) -> Option<String> {
        self.plan.get(index).map(Mutation::label)
    }

    fn set_mutation(&mut self, index: Option<usize>) -> Result<(), OracleError> {
        // Build the new simulator first; on failure nothing has changed.
        let cpu = match index {
            None => healthy_cpu(&self.flat)?,
            Some(i) => self.build_mutant(i)?,
        };
        self.cpu = cpu;
        self.active = index;
        self.rom.clear();
        self.undefined.clear();
        self.clocks = 0;
        Ok(())
    }

    fn active_mutation(&self) -> Option<usize> {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_entry_that_does_not_fit_its_cell_is_an_error_and_changes_nothing() {
        let mut n = NetlistOracle::new(8).unwrap();
        let (cell, name) = {
            let m = n.mutation(0).unwrap();
            (m.cell, m.name.clone())
        };
        // A reset-drop on a cell that has no reset pin does not apply.
        n.plan.push(Mutation {
            cell,
            name: name.clone(),
            kind: "X".into(),
            fault: Fault::DropReset,
        });
        let last = n.plan.len() - 1;
        let e = n.set_mutation(Some(last)).unwrap_err();
        assert!(e.0.contains("does not apply"), "{e}");
        assert_eq!(n.active_mutation(), None);
        // A plan entry pointing past the netlist is refused too.
        n.plan.push(Mutation {
            cell: usize::MAX,
            name,
            kind: "X".into(),
            fault: Fault::Stuck(true),
        });
        let last = n.plan.len() - 1;
        let e = n.set_mutation(Some(last)).unwrap_err();
        assert!(e.0.contains("does not match"), "{e}");
        // The shared netlist is still healthy and usable.
        n.set_mutation(Some(0)).unwrap();
        n.set_mutation(None).unwrap();
    }

    #[test]
    fn the_scrambling_program_dirties_what_it_claims_to() {
        let mut cpu = TopCpu::build(8).unwrap();
        cpu.run(&WARM_UP, WARM_UP_CLOCKS).unwrap();
        let s = cpu.state();
        assert_eq!(
            (s.halted, s.carry, s.acc, s.regs),
            (true, true, 15, [15; 16])
        );
        assert_eq!(s.stack_ptr, 1);
        assert_eq!(s.stack.iter().filter(|&&e| e == 0).count(), 0);
    }
}
