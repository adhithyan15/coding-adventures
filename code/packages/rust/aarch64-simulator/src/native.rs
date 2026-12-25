//! The **native profile** and the host-call hook.
//!
//! This crate has two instruction profiles, because two different things run
//! on it:
//!
//! | | [`AArch64Simulator::new`] (teaching, Spec 07v) | [`AArch64Simulator::native`] |
//! |---|---|---|
//! | fetch and data byte order | big-endian | little-endian |
//! | ADD/SUB and logical immediate | the Spec 07v words | the ARM ARM words |
//! | SMULH / UMULH | the Spec 07v words | the ARM ARM words |
//! | 64-bit REV / REV32 | `opc` 10 / 11 | `opc` 11 / 10 (ARM ARM) |
//! | STP/LDP, ADR/ADRP, UDF | refused | executed |
//! | `SVC`, all-zero word | no-op, halt | refused (`UDF #0`) |
//! | `SP` as a memory base | any value | must be 16-byte aligned |
//!
//! The teaching profile is kept only because other things depend on it byte
//! for byte: the Python full-state corpus, the two gate-level crates and
//! `apple-m1-simulator`. **It is not the architecture**: several of its words
//! are not the ARM ARM encodings (its ADD immediate word is where ADR and ADRP
//! really live). Only the native profile may be used to check generated code.
//!
//! Register 31 is the same in both: in ADD/SUB and logical *immediate* forms
//! it names SP, except as the destination of a flag-setting form, where it is
//! XZR.

use crate::{AArch64Error, AArch64Simulator, AArch64State, MEMORY_SIZE, XZR};

/// The host side of a generated program: the functions it may call.
///
/// A *stub address* is an address outside the loaded code that stands for a
/// host function. When control reaches one — by `BL`, `BLR`, `B`, `BR` or
/// `RET` — the simulator calls [`HostCalls::call`] instead of fetching there.
/// The host is injected per run; there is no registry and no global.
pub trait HostCalls {
    /// Is `address` one of the registered stubs?
    fn is_stub(&self, address: u64) -> bool;

    /// Perform the call for the stub at `address`, reading arguments and
    /// writing results through `cpu`.
    ///
    /// # Errors
    ///
    /// A refusal, which stops the run as
    /// [`AArch64Error::HostCallFailed`].
    fn call(&mut self, address: u64, cpu: &mut AArch64Simulator) -> Result<HostControl, String>;
}

/// What happens after a host call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostControl {
    /// Continue at the address in X30, as the callee's `RET` would.
    Return,
    /// End the run (a trap, or the entry function's return).
    Stop,
}

/// A run that a host call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AArch64HostedRun {
    /// Instructions and host calls executed.
    pub steps: usize,
    /// The stub whose call returned [`HostControl::Stop`].
    pub stopped_at: u64,
}

impl AArch64Simulator {
    /// Run until a host call stops the machine.
    ///
    /// Unlike [`run_checked`](Self::run_checked), a failure does **not** roll
    /// the machine back: the host may already have acted, and the state at the
    /// fault is what a caller needs to report it. No traces are kept.
    ///
    /// # Errors
    ///
    /// Any instruction fault, a refused host call, a stub placed inside the
    /// loaded code, a halt (only the teaching profile has one, and it is not
    /// how a hosted program ends), or `max_steps` without a stop.
    pub fn run_hosted(
        &mut self,
        max_steps: usize,
        host: &mut dyn HostCalls,
    ) -> Result<AArch64HostedRun, AArch64Error> {
        for steps in 1..=max_steps {
            let pc = self.state.pc;
            if host.is_stub(pc) {
                let end = self.state.loaded_origin + self.state.loaded_len as u64;
                if (self.state.loaded_origin..end).contains(&pc) {
                    return Err(AArch64Error::InvalidState(format!(
                        "stub {pc:#x} is inside the loaded code"
                    )));
                }
                let control =
                    host.call(pc, self)
                        .map_err(|reason| AArch64Error::HostCallFailed {
                            address: pc,
                            reason,
                        })?;
                match control {
                    HostControl::Stop => {
                        return Ok(AArch64HostedRun {
                            steps,
                            stopped_at: pc,
                        });
                    }
                    HostControl::Return => self.state.pc = self.state.registers[30],
                }
            } else {
                self.step_checked()?;
            }
        }
        Err(AArch64Error::StepLimitExceeded { max_steps })
    }
}

fn bits(raw: u32, hi: u32, lo: u32) -> u32 {
    crate::bits(raw, hi, lo)
}

/// Execute `raw` if the native profile decodes it differently from the
/// teaching profile. `Ok(None)` means the shared decoder handles it.
///
/// # Errors
///
/// A word the native profile refuses, or a data fault.
pub(crate) fn execute(
    raw: u32,
    before: &AArch64State,
    next: &mut AArch64State,
) -> Result<Option<&'static str>, AArch64Error> {
    let pc = before.pc;
    let unknown = AArch64Error::UnknownInstruction { raw, pc };

    // UDF: bits 31:16 are zero. Permanently undefined, `UDF #0` included.
    if bits(raw, 31, 16) == 0 {
        return Err(AArch64Error::PermanentlyUndefined {
            imm: raw as u16,
            pc,
        });
    }
    // ADR / ADRP: op | immlo(2) | 10000 | immhi(19) | Rd.
    if bits(raw, 28, 24) == 0b1_0000 {
        let imm = u64::from((bits(raw, 23, 5) << 2) | bits(raw, 30, 29));
        let offset = crate::sign_extend(imm, 21);
        let (value, mnemonic) = if bits(raw, 31, 31) == 0 {
            (pc.wrapping_add_signed(offset), "adr")
        } else {
            ((pc & !0xFFF).wrapping_add_signed(offset << 12), "adrp")
        };
        crate::write_gpr(next, bits(raw, 4, 0) as usize, value, 1);
        return Ok(Some(mnemonic));
    }
    // LDP / STP of general registers. Tested before the immediate forms below:
    // bits 28:23 of a pair overlap the teaching logical-immediate space.
    if bits(raw, 29, 25) == 0b1_0100 {
        return pair(raw, before, next).map(Some);
    }
    match bits(raw, 28, 23) {
        // ADD/SUB (immediate): sf op S | 100010 | sh | imm12 | Rn | Rd.
        0b10_0010 => return Ok(Some(crate::add_sub_immediate(raw, before, next))),
        // Logical (immediate): sf opc | 100100 | N | immr | imms | Rn | Rd.
        0b10_0100 => return crate::logical_immediate(raw, before, next).map(Some),
        // The teaching logical-immediate words are not instructions here.
        0b01_0010 | 0b01_0011 => return Err(unknown),
        _ => {}
    }
    // Data-processing (3 source), the high-half multiplies.
    if bits(raw, 28, 24) == 0b1_1011 && bits(raw, 23, 21) != 0 {
        let signed = bits(raw, 23, 21) == 0b010;
        let unsigned = bits(raw, 23, 21) == 0b110;
        if !(signed || unsigned)
            || bits(raw, 31, 29) != 0b100
            || bits(raw, 15, 15) != 0
            || bits(raw, 14, 10) != 0b1_1111
        {
            return Err(unknown);
        }
        let rn = crate::read_gpr(before, bits(raw, 9, 5) as usize, 1);
        let rm = crate::read_gpr(before, bits(raw, 20, 16) as usize, 1);
        let high = if signed {
            ((i128::from(rn as i64) * i128::from(rm as i64)) >> 64) as u64
        } else {
            ((u128::from(rn) * u128::from(rm)) >> 64) as u64
        };
        crate::write_gpr(next, bits(raw, 4, 0) as usize, high, 1);
        return Ok(Some(if signed { "smulh" } else { "umulh" }));
    }
    // Data-processing (1 source). Decoded here because the teaching profile
    // has REV and REV32 the other way round in the 64-bit class.
    if bits(raw, 30, 30) == 1 && bits(raw, 29, 29) == 0 && bits(raw, 28, 21) == 0b1101_0110 {
        return one_source(raw, before, next).map(Some);
    }
    // SVC: generated code makes no system calls; calls go through host stubs.
    if bits(raw, 31, 21) == 0b110_1010_0000 {
        return Err(unknown);
    }
    Ok(None)
}

/// `sf 1 0 11010110 opcode2(5) opcode(6) Rn Rd`, with `opcode2 = 0`:
///
/// | opcode | 32-bit | 64-bit |
/// |--------|--------|--------|
/// | 000000 | RBIT   | RBIT   |
/// | 000001 | REV16  | REV16  |
/// | 000010 | REV    | REV32  |
/// | 000011 | none   | REV    |
/// | 000100 | CLZ    | CLZ    |
fn one_source(
    raw: u32,
    before: &AArch64State,
    next: &mut AArch64State,
) -> Result<&'static str, AArch64Error> {
    let unknown = AArch64Error::UnknownInstruction { raw, pc: before.pc };
    if bits(raw, 20, 16) != 0 {
        return Err(unknown);
    }
    let sf = bits(raw, 31, 31);
    // For a 32-bit operation `value` has its upper half clear.
    let value = crate::read_gpr(before, bits(raw, 9, 5) as usize, sf);
    // Byte-swap each 32-bit half where it stands.
    let rev_words = |v: u64| {
        u64::from((v as u32).swap_bytes()) | (u64::from(((v >> 32) as u32).swap_bytes()) << 32)
    };
    let (result, mnemonic) = match (bits(raw, 15, 10), sf) {
        (0, 0) => (u64::from((value as u32).reverse_bits()), "rbit"),
        (0, _) => (value.reverse_bits(), "rbit"),
        (1, _) => (
            ((value & 0x00FF_00FF_00FF_00FF) << 8) | ((value >> 8) & 0x00FF_00FF_00FF_00FF),
            "rev16",
        ),
        (2, 0) => (rev_words(value), "rev"),
        (2, _) => (rev_words(value), "rev32"),
        (3, 1) => (value.swap_bytes(), "rev"),
        (4, 0) => (u64::from((value as u32).leading_zeros()), "clz"),
        (4, _) => (u64::from(value.leading_zeros()), "clz"),
        _ => return Err(unknown),
    };
    crate::write_gpr(next, bits(raw, 4, 0) as usize, result, sf);
    Ok(mnemonic)
}

/// `LDP`/`STP` (64-bit): `10 101 0 mode(3) L imm7 Rt2 Rn Rt`, where mode 001
/// is post-index, 010 signed offset and 011 pre-index.
fn pair(
    raw: u32,
    before: &AArch64State,
    next: &mut AArch64State,
) -> Result<&'static str, AArch64Error> {
    let unknown = AArch64Error::UnknownInstruction { raw, pc: before.pc };
    let mode = bits(raw, 25, 23);
    if bits(raw, 31, 30) != 0b10 || !(0b001..=0b011).contains(&mode) {
        return Err(unknown);
    }
    let load = bits(raw, 22, 22) != 0;
    let rt = bits(raw, 4, 0) as usize;
    let rn = bits(raw, 9, 5) as usize;
    let rt2 = bits(raw, 14, 10) as usize;
    let writeback = mode != 0b010;
    // CONSTRAINED UNPREDICTABLE forms are refused rather than given a meaning.
    if (load && rt == rt2) || (writeback && rn != XZR && (rn == rt || rn == rt2)) {
        return Err(unknown);
    }
    let offset = crate::sign_extend(u64::from(bits(raw, 21, 15)), 7) * 8;
    let base = memory_base(before, rn, true)?;
    let moved = base.wrapping_add_signed(offset);
    let address = if mode == 0b001 { base } else { moved };
    for (slot, register) in [rt, rt2].into_iter().enumerate() {
        let at = address.wrapping_add(8 * slot as u64);
        if load {
            let value = data_read(before, at, 8, false)?;
            crate::write_gpr(next, register, value, 1);
        } else {
            data_write(next, at, 8, crate::read_gpr(before, register, 1), false)?;
        }
    }
    if writeback {
        if rn == XZR {
            next.sp = moved;
        } else {
            next.registers[rn] = moved;
        }
    }
    Ok(if load { "ldp" } else { "stp" })
}

/// The base address of a load or store. Register 31 is SP, which the native
/// profile requires to be 16-byte aligned (SP alignment checking).
pub(crate) fn memory_base(
    state: &AArch64State,
    rn: usize,
    native: bool,
) -> Result<u64, AArch64Error> {
    if rn != XZR {
        return Ok(state.registers[rn]);
    }
    if native && !state.sp.is_multiple_of(16) {
        return Err(AArch64Error::MisalignedData {
            address: state.sp,
            width: 16,
        });
    }
    Ok(state.sp)
}

fn data_range(address: u64, width: usize) -> Result<std::ops::Range<usize>, AArch64Error> {
    if !address.is_multiple_of(width as u64) {
        return Err(AArch64Error::MisalignedData { address, width });
    }
    let end = address
        .checked_add(width as u64)
        .filter(|end| *end <= MEMORY_SIZE as u64)
        .ok_or(AArch64Error::DataOutOfRange { address, width })?;
    Ok(address as usize..end as usize)
}

pub(crate) fn data_read(
    state: &AArch64State,
    address: u64,
    width: usize,
    big_endian: bool,
) -> Result<u64, AArch64Error> {
    let mut bytes = [0_u8; 8];
    bytes[..width].copy_from_slice(&state.memory[data_range(address, width)?]);
    Ok(if big_endian {
        u64::from_be_bytes(bytes) >> (64 - 8 * width)
    } else {
        u64::from_le_bytes(bytes)
    })
}

pub(crate) fn data_write(
    state: &mut AArch64State,
    address: u64,
    width: usize,
    value: u64,
    big_endian: bool,
) -> Result<(), AArch64Error> {
    let range = data_range(address, width)?;
    if big_endian {
        state.memory[range].copy_from_slice(&value.to_be_bytes()[8 - width..]);
    } else {
        state.memory[range].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    Ok(())
}
