//! # emu-cpu-rv32: RV32 privilege and trap-CSR state
//!
//! The first slice of VOS-020 ([VOS-020](https://github.com/adhithyan15/coding-adventures/issues/23435),
//! EMU00 sections 4.0-4.1: the RISC-V side of the `TrapCause` vocabulary
//! and the machine trap-CSR file as pure by-value state, with the
//! trap-entry and trap-return transitions the bus-generic step (next
//! slice, same issue) threads through `cpu_step`.
//!
//! ## What this crate does not do (later slices, same issue)
//!
//! * No step function: `cpu_step(CpuState, BusReply, IrqLines)` is the
//!   next slice, over `emu-core`'s bus. This crate owns only the state
//!   that step threads.
//! * No interrupts beyond the cause vocabulary: `mie`/`mip`/`mtime`
//!   sampling at `AtBoundary` rides the step's IRQ lines, not this file.
//! * No PMP, no S mode, no floating point: M and U only, matching the
//!   slice-1 brief.
//!
//! ## Shape
//!
//! The crate is `no_std`, has no `unsafe`, no static and no allocation.
//! Class **M** (model adapter, EMU00 section 5): state moves by value,
//! ends are values, and every transition is total over the types it
//! admits. Field widths follow the RISC-V privileged ISA (v20211203,
//! chapter 8); reserved encodings refuse (`None`) or hold their old
//! value (WARL), never silently stick.

#![no_std]
#![forbid(unsafe_code)]

/// `mstatus.MIE`: machine interrupt enable (bit 3).
pub const MSTATUS_MIE: u32 = 1 << 3;
/// `mstatus.MPIE`: prior interrupt enable (bit 7).
pub const MSTATUS_MPIE: u32 = 1 << 7;
/// `mstatus.MPP`: prior privilege mode (bits 12:11).
pub const MSTATUS_MPP_SHIFT: u32 = 11;
/// `mstatus.MPP` holding U (00): the trap-return reset value.
pub const MSTATUS_MPP_U: u32 = 0;
/// `mstatus.MPP` holding M (11).
pub const MSTATUS_MPP_M: u32 = 3;
/// `mtvec.MODE`: vector base alignment mask (bits 1:0).
pub const MTVEC_MODE_MASK: u32 = 0b11;
/// `mtvec.MODE == 0`: every trap lands on `BASE`.
pub const MTVEC_MODE_DIRECT: u32 = 0;
/// `mtvec.MODE == 1`: interrupts land on `BASE + 4 * code`.
pub const MTVEC_MODE_VECTORED: u32 = 1;

/// CSR addresses in this file.
pub const CSR_MSTATUS: u32 = 0x300;
/// CSR addresses in this file.
pub const CSR_MTVEC: u32 = 0x305;
/// CSR addresses in this file.
pub const CSR_MSCRATCH: u32 = 0x340;
/// CSR addresses in this file.
pub const CSR_MEPC: u32 = 0x341;
/// CSR addresses in this file.
pub const CSR_MCAUSE: u32 = 0x342;
/// CSR addresses in this file.
pub const CSR_MTVAL: u32 = 0x343;

/// RISC-V privilege modes in slice 1: machine and user.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Privilege {
    /// User mode (`MPP == 00`).
    U,
    /// Machine mode (`MPP == 11`).
    M,
}

impl Privilege {
    /// The `MPP` encoding, or `None` for the reserved values 1 and 2.
    pub fn from_mpp(bits: u32) -> Option<Privilege> {
        match bits {
            0 => Some(Privilege::U),
            3 => Some(Privilege::M),
            _ => None,
        }
    }

    /// The `MPP` field value for this mode.
    pub fn mpp_bits(self) -> u32 {
        match self {
            Privilege::U => MSTATUS_MPP_U,
            Privilege::M => MSTATUS_MPP_M,
        }
    }
}

/// Closed machine trap causes (EMU00 4.0 `TrapCause`, RISC-V side).
/// Interrupts carry the `mcause` interrupt bit; `code` is the field
/// without it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrapCause {
    /// Instruction address misaligned (0).
    InstrMisaligned,
    /// Instruction access fault (1).
    InstrFault,
    /// Illegal instruction (2).
    IllegalInsn,
    /// Breakpoint (3).
    Breakpoint,
    /// Load address misaligned (4).
    LoadMisaligned,
    /// Load access fault (5).
    LoadFault,
    /// Store address misaligned (6).
    StoreMisaligned,
    /// Store access fault (7).
    StoreFault,
    /// Environment call from U-mode (8).
    EcallU,
    /// Environment call from M-mode (11).
    EcallM,
    /// Machine software interrupt (interrupt 3).
    MachineSoft,
    /// Machine timer interrupt (interrupt 7).
    MachineTimer,
    /// Machine external interrupt (interrupt 11).
    MachineExternal,
}

impl TrapCause {
    /// Whether this cause sets the `mcause` interrupt bit.
    pub fn is_interrupt(self) -> bool {
        matches!(
            self,
            TrapCause::MachineSoft | TrapCause::MachineTimer | TrapCause::MachineExternal
        )
    }

    /// The exception/interrupt code (the `mcause` field value).
    pub fn code(self) -> u32 {
        match self {
            TrapCause::InstrMisaligned => 0,
            TrapCause::InstrFault => 1,
            TrapCause::IllegalInsn => 2,
            TrapCause::Breakpoint => 3,
            TrapCause::LoadMisaligned => 4,
            TrapCause::LoadFault => 5,
            TrapCause::StoreMisaligned => 6,
            TrapCause::StoreFault => 7,
            TrapCause::EcallU => 8,
            TrapCause::EcallM => 11,
            TrapCause::MachineSoft => 3,
            TrapCause::MachineTimer => 7,
            TrapCause::MachineExternal => 11,
        }
    }

    /// The full `mcause` register value: interrupt bit plus code.
    pub fn mcause(self) -> u32 {
        if self.is_interrupt() {
            (1 << 31) | self.code()
        } else {
            self.code()
        }
    }

    /// The cause for an `mcause` value, or `None` for codes this slice
    /// does not model (including S-mode and reserved codes).
    pub fn from_mcause(value: u32) -> Option<TrapCause> {
        let interrupt = value & (1 << 31) != 0;
        let code = value & !(1 << 31);
        if interrupt {
            match code {
                3 => Some(TrapCause::MachineSoft),
                7 => Some(TrapCause::MachineTimer),
                11 => Some(TrapCause::MachineExternal),
                _ => None,
            }
        } else {
            match code {
                0 => Some(TrapCause::InstrMisaligned),
                1 => Some(TrapCause::InstrFault),
                2 => Some(TrapCause::IllegalInsn),
                3 => Some(TrapCause::Breakpoint),
                4 => Some(TrapCause::LoadMisaligned),
                5 => Some(TrapCause::LoadFault),
                6 => Some(TrapCause::StoreMisaligned),
                7 => Some(TrapCause::StoreFault),
                8 => Some(TrapCause::EcallU),
                11 => Some(TrapCause::EcallM),
                _ => None,
            }
        }
    }
}

/// The machine trap-CSR file: `mstatus`, `mtvec`, `mscratch`, `mepc`,
/// `mcause`, `mtval`. By value; every transition returns the new file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CsrFile {
    mstatus: u32,
    mtvec: u32,
    mscratch: u32,
    mepc: u32,
    mcause: u32,
    mtval: u32,
}

impl CsrFile {
    /// The reset file: every CSR reads zero (interrupts disabled,
    /// direct trap vector at 0, no pending trap).
    pub fn reset() -> CsrFile {
        CsrFile {
            mstatus: 0,
            mtvec: 0,
            mscratch: 0,
            mepc: 0,
            mcause: 0,
            mtval: 0,
        }
    }

    /// Read a CSR by address, or `None` for CSRs outside this file.
    pub fn read(self, addr: u32) -> Option<u32> {
        match addr {
            CSR_MSTATUS => Some(self.mstatus),
            CSR_MTVEC => Some(self.mtvec),
            CSR_MSCRATCH => Some(self.mscratch),
            CSR_MEPC => Some(self.mepc),
            CSR_MCAUSE => Some(self.mcause),
            CSR_MTVAL => Some(self.mtval),
            _ => None,
        }
    }

    /// Write a CSR by address. Reserved `MPP` values (1, 2) and reserved
    /// `mtvec.MODE` values (2, 3) hold their old field (WARL); any other
    /// address is refused (`None`).
    pub fn write(self, addr: u32, value: u32) -> Option<CsrFile> {
        let mut out = self;
        match addr {
            CSR_MSTATUS => {
                let mpp = value.wrapping_shr(MSTATUS_MPP_SHIFT) & 0b11;
                let keep = Privilege::from_mpp(mpp).is_none();
                out.mstatus = value;
                if keep {
                    let old = self.mstatus.wrapping_shr(MSTATUS_MPP_SHIFT) & 0b11;
                    out.mstatus &= !(0b11u32.wrapping_shl(MSTATUS_MPP_SHIFT));
                    out.mstatus |= old.wrapping_shl(MSTATUS_MPP_SHIFT);
                }
                Some(out)
            }
            CSR_MTVEC => {
                let mode = value & MTVEC_MODE_MASK;
                out.mtvec = value;
                if mode != MTVEC_MODE_DIRECT && mode != MTVEC_MODE_VECTORED {
                    out.mtvec &= !MTVEC_MODE_MASK;
                    out.mtvec |= self.mtvec & MTVEC_MODE_MASK;
                }
                Some(out)
            }
            CSR_MSCRATCH => {
                out.mscratch = value;
                Some(out)
            }
            CSR_MEPC => {
                out.mepc = value;
                Some(out)
            }
            CSR_MCAUSE => {
                out.mcause = value;
                Some(out)
            }
            CSR_MTVAL => {
                out.mtval = value;
                Some(out)
            }
            _ => None,
        }
    }

    /// The trap-vector base: `mtvec` without its mode bits.
    pub fn trap_base(self) -> u32 {
        self.mtvec & !MTVEC_MODE_MASK
    }

    /// Take a trap from `mode` at `pc` for `cause` with `tval`: `mepc`
    /// holds the faulting PC, `mcause`/`mtval` name it, `MPIE` saves
    /// `MIE`, interrupts disable, and `MPP` records the trapped mode.
    /// Returns the new file and the handler PC (`BASE`, or
    /// `BASE + 4 * code` for a vectored interrupt; the address wraps
    /// modulo 2^32 like hardware).
    pub fn trap_entry(
        self,
        mode: Privilege,
        cause: TrapCause,
        pc: u32,
        tval: u32,
    ) -> (CsrFile, u32) {
        let mut out = self;
        out.mepc = pc;
        out.mcause = cause.mcause();
        out.mtval = tval;
        let mie = out.mstatus & MSTATUS_MIE;
        if mie != 0 {
            out.mstatus |= MSTATUS_MPIE;
        } else {
            out.mstatus &= !MSTATUS_MPIE;
        }
        out.mstatus &= !MSTATUS_MIE;
        out.mstatus &= !(0b11u32.wrapping_shl(MSTATUS_MPP_SHIFT));
        out.mstatus |= mode.mpp_bits().wrapping_shl(MSTATUS_MPP_SHIFT);
        let base = out.trap_base();
        let handler = if out.mtvec & MTVEC_MODE_MASK == MTVEC_MODE_VECTORED && cause.is_interrupt()
        {
            base.wrapping_add(4 * cause.code())
        } else {
            base
        };
        (out, handler)
    }

    /// Return from a trap (`mret` semantics, privileged ISA v20211203
    /// section 8.6.2): the mode becomes `MPP`, `MIE` is restored from
    /// `MPIE`, `MPIE` reads 1, and `MPP` resets to U. Returns the new
    /// file, the restored mode (reserved `MPP` cannot happen: writes
    /// hold the field, so this is total), and the resume PC (`mepc`).
    pub fn trap_return(self) -> (CsrFile, Privilege, u32) {
        let mut out = self;
        let mode = Privilege::from_mpp(out.mstatus.wrapping_shr(MSTATUS_MPP_SHIFT) & 0b11);
        let mode = match mode {
            Some(mode) => mode,
            None => Privilege::U,
        };
        if out.mstatus & MSTATUS_MPIE != 0 {
            out.mstatus |= MSTATUS_MIE;
        } else {
            out.mstatus &= !MSTATUS_MIE;
        }
        out.mstatus |= MSTATUS_MPIE;
        out.mstatus &= !(0b11u32.wrapping_shl(MSTATUS_MPP_SHIFT));
        (out, mode, out.mepc)
    }
}
