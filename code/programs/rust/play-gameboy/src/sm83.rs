//! Zero-allocation Sharp SM83 (LR35902 / DMG) CPU core driving [`GameBoyConsoleBus`].
//!
//! Executes standard Game Boy machine code directly against [`GameBoyConsoleBus`]
//! with zero heap allocations per instruction or frame, `$FF00` Joypad P1 matrix
//! overlay (active-low D-pad and action buttons), `EI` 1-instruction delay,
//! `HALT` wake-on-pending-IRQ semantics, and VBlank (`$0040`), `STAT` (`$0048`),
//! Timer (`$0050`), and Joypad (`$0060`) interrupt dispatch.

use sim_gameboy_apu_mbc::{ApuMbcError, GameBoyConsoleBus};
use std::fmt;

/// DMG Joypad bitmask: `Right` (`0x01`).
pub const GB_BTN_RIGHT: u8 = 0x01;
/// DMG Joypad bitmask: `Left` (`0x02`).
pub const GB_BTN_LEFT: u8 = 0x02;
/// DMG Joypad bitmask: `Up` (`0x04`).
pub const GB_BTN_UP: u8 = 0x04;
/// DMG Joypad bitmask: `Down` (`0x08`).
pub const GB_BTN_DOWN: u8 = 0x08;
/// DMG Joypad bitmask: `A` (`0x10`).
pub const GB_BTN_A: u8 = 0x10;
/// DMG Joypad bitmask: `B` (`0x20`).
pub const GB_BTN_B: u8 = 0x20;
/// DMG Joypad bitmask: `Select` (`0x40`).
pub const GB_BTN_SELECT: u8 = 0x40;
/// DMG Joypad bitmask: `Start` (`0x80`).
pub const GB_BTN_START: u8 = 0x80;

const FLAG_Z: u8 = 0x80;
const FLAG_N: u8 = 0x40;
const FLAG_H: u8 = 0x20;
const FLAG_C: u8 = 0x10;

/// Interrupt vector addresses on DMG hardware.
const VECTOR_VBLANK: u16 = 0x0040;
const VECTOR_STAT: u16 = 0x0048;
const VECTOR_TIMER: u16 = 0x0050;
const VECTOR_SERIAL: u16 = 0x0058;
const VECTOR_JOYPAD: u16 = 0x0060;

/// Errors raised by the SM83 CPU interpreter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sm83Error {
    /// Encountered an undefined SM83 opcode byte (`0xD3`, `0xDB`, `0xDD`, etc.).
    UndefinedOpcode {
        /// Program counter where the invalid opcode was fetched.
        pc: u16,
        /// Raw opcode byte.
        opcode: u8,
    },
    /// Underlying console bus error.
    Bus(ApuMbcError),
}

impl fmt::Display for Sm83Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UndefinedOpcode { pc, opcode } => {
                write!(f, "undefined SM83 opcode 0x{opcode:02X} at ${pc:04X}")
            }
            Self::Bus(e) => write!(f, "console bus error: {e}"),
        }
    }
}

impl std::error::Error for Sm83Error {}

impl From<ApuMbcError> for Sm83Error {
    fn from(value: ApuMbcError) -> Self {
        Self::Bus(value)
    }
}

/// Outcome of executing a single SM83 instruction + bus T-cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sm83StepOutcome {
    /// Total DMG T-cycles elapsed (instruction + any dispatched IRQ).
    pub t_cycles: u32,
    /// True if VBlank (`$0040`) interrupt was dispatched.
    pub vblank_dispatched: bool,
    /// True if STAT (`$0048`) interrupt was dispatched.
    pub stat_dispatched: bool,
    /// True if Timer (`$0050`) interrupt was dispatched.
    pub timer_dispatched: bool,
    /// True if Joypad (`$0060`) interrupt was dispatched.
    pub joypad_dispatched: bool,
}

/// Sharp SM83 (LR35902) CPU state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sm83Cpu {
    /// Accumulator.
    pub a: u8,
    /// Flags (`Z=0x80`, `N=0x40`, `H=0x20`, `C=0x10`).
    pub f: u8,
    /// Register B.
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
    /// Stack pointer.
    pub sp: u16,
    /// Program counter.
    pub pc: u16,
    /// Interrupt Master Enable.
    pub ime: bool,
    /// Pending `EI` activation after the next instruction.
    ime_delay: bool,
    /// Low-power `HALT` state.
    pub halted: bool,
    /// Low-power `STOP` state.
    pub stopped: bool,
    /// Active-high host joypad bitmask (`GB_BTN_*`).
    joypad_mask: u8,
    /// Pending joypad edge (`IF` bit 4).
    joypad_irq_pending: bool,
}

impl Default for Sm83Cpu {
    fn default() -> Self {
        Self::new_dmg()
    }
}

impl Sm83Cpu {
    /// Create a CPU initialized to standard DMG post-boot-ROM state (`PC = $0100`).
    pub const fn new_dmg() -> Self {
        Self {
            a: 0x01,
            f: 0xB0,
            b: 0x00,
            c: 0x13,
            d: 0x00,
            e: 0xD8,
            h: 0x01,
            l: 0x4D,
            sp: 0xFFFE,
            pc: 0x0100,
            ime: false,
            ime_delay: false,
            halted: false,
            stopped: false,
            joypad_mask: 0,
            joypad_irq_pending: false,
        }
    }

    /// Reset CPU registers to DMG post-boot-ROM state with zero allocations.
    pub fn reset_dmg(&mut self) {
        *self = Self::new_dmg();
    }

    /// Update the active-high host joypad bitmask (`GB_BTN_*`).
    ///
    /// Latches a Joypad IRQ (`$0060`) if any newly pressed button is asserted.
    pub fn set_joypad_mask(&mut self, mask: u8) {
        let rising = (!self.joypad_mask) & mask;
        if rising != 0 {
            self.joypad_irq_pending = true;
        }
        self.joypad_mask = mask;
    }

    /// Return the current active-high host joypad bitmask.
    pub const fn joypad_mask(&self) -> u8 {
        self.joypad_mask
    }

    /// Read a byte from `bus`, overlaying `$FF00` P1 active-low Joypad matrix.
    #[inline]
    pub fn read_mem(&self, bus: &GameBoyConsoleBus, addr: u16) -> u8 {
        if addr == 0xFF00 {
            let p1_sel = bus.bus_read(0xFF00) & 0x30;
            let mut low = 0x0Fu8;
            if (p1_sel & 0x10) == 0 {
                low &= !(self.joypad_mask & 0x0F);
            }
            if (p1_sel & 0x20) == 0 {
                low &= !((self.joypad_mask >> 4) & 0x0F);
            }
            0xC0 | p1_sel | low
        } else {
            bus.bus_read(addr)
        }
    }

    /// Write a byte to `bus`.
    #[inline]
    fn write_mem(&self, bus: &mut GameBoyConsoleBus, addr: u16, value: u8) {
        let _ = bus.bus_write(addr, value);
    }

    #[inline]
    fn fetch_u8(&mut self, bus: &GameBoyConsoleBus) -> u8 {
        let b = self.read_mem(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        b
    }

    #[inline]
    fn fetch_u16(&mut self, bus: &GameBoyConsoleBus) -> u16 {
        let lo = u16::from(self.fetch_u8(bus));
        let hi = u16::from(self.fetch_u8(bus));
        (hi << 8) | lo
    }

    #[inline]
    fn push_u16(&mut self, bus: &mut GameBoyConsoleBus, value: u16) {
        self.sp = self.sp.wrapping_sub(1);
        self.write_mem(bus, self.sp, (value >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1);
        self.write_mem(bus, self.sp, (value & 0xFF) as u8);
    }

    #[inline]
    fn pop_u16(&mut self, bus: &GameBoyConsoleBus) -> u16 {
        let lo = u16::from(self.read_mem(bus, self.sp));
        self.sp = self.sp.wrapping_add(1);
        let hi = u16::from(self.read_mem(bus, self.sp));
        self.sp = self.sp.wrapping_add(1);
        (hi << 8) | lo
    }

    #[inline]
    const fn af(&self) -> u16 {
        ((self.a as u16) << 8) | ((self.f & 0xF0) as u16)
    }
    #[inline]
    const fn bc(&self) -> u16 {
        ((self.b as u16) << 8) | (self.c as u16)
    }
    #[inline]
    const fn de(&self) -> u16 {
        ((self.d as u16) << 8) | (self.e as u16)
    }
    #[inline]
    const fn hl(&self) -> u16 {
        ((self.h as u16) << 8) | (self.l as u16)
    }

    #[inline]
    fn set_af(&mut self, v: u16) {
        self.a = (v >> 8) as u8;
        self.f = (v as u8) & 0xF0;
    }
    #[inline]
    fn set_bc(&mut self, v: u16) {
        self.b = (v >> 8) as u8;
        self.c = v as u8;
    }
    #[inline]
    fn set_de(&mut self, v: u16) {
        self.d = (v >> 8) as u8;
        self.e = v as u8;
    }
    #[inline]
    fn set_hl(&mut self, v: u16) {
        self.h = (v >> 8) as u8;
        self.l = v as u8;
    }

    #[inline]
    const fn flag_z(&self) -> bool {
        (self.f & FLAG_Z) != 0
    }
    #[inline]
    const fn flag_n(&self) -> bool {
        (self.f & FLAG_N) != 0
    }
    #[inline]
    const fn flag_h(&self) -> bool {
        (self.f & FLAG_H) != 0
    }
    #[inline]
    const fn flag_c(&self) -> bool {
        (self.f & FLAG_C) != 0
    }

    #[inline]
    fn set_flags(&mut self, z: bool, n: bool, h: bool, c: bool) {
        self.f = (if z { FLAG_Z } else { 0 })
            | (if n { FLAG_N } else { 0 })
            | (if h { FLAG_H } else { 0 })
            | (if c { FLAG_C } else { 0 });
    }

    #[inline]
    const fn check_cond(&self, cc: u8) -> bool {
        match cc & 0x03 {
            0 => !self.flag_z(),
            1 => self.flag_z(),
            2 => !self.flag_c(),
            _ => self.flag_c(),
        }
    }

    #[inline]
    fn read_r8(&self, bus: &GameBoyConsoleBus, idx: u8) -> u8 {
        match idx & 0x07 {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => self.h,
            5 => self.l,
            6 => self.read_mem(bus, self.hl()),
            _ => self.a,
        }
    }

    #[inline]
    fn write_r8(&mut self, bus: &mut GameBoyConsoleBus, idx: u8, val: u8) {
        match idx & 0x07 {
            0 => self.b = val,
            1 => self.c = val,
            2 => self.d = val,
            3 => self.e = val,
            4 => self.h = val,
            5 => self.l = val,
            6 => self.write_mem(bus, self.hl(), val),
            _ => self.a = val,
        }
    }

    #[inline]
    const fn read_rp(&self, idx: u8) -> u16 {
        match idx & 0x03 {
            0 => self.bc(),
            1 => self.de(),
            2 => self.hl(),
            _ => self.sp,
        }
    }

    #[inline]
    fn write_rp(&mut self, idx: u8, val: u16) {
        match idx & 0x03 {
            0 => self.set_bc(val),
            1 => self.set_de(val),
            2 => self.set_hl(val),
            _ => self.sp = val,
        }
    }

    fn alu_add(&mut self, val: u8, carry: bool) {
        let c = u8::from(carry);
        let a = self.a;
        let res16 = u16::from(a) + u16::from(val) + u16::from(c);
        let res = res16 as u8;
        let h = ((a & 0x0F) + (val & 0x0F) + c) > 0x0F;
        self.a = res;
        self.set_flags(res == 0, false, h, res16 > 0xFF);
    }

    fn alu_sub(&mut self, val: u8, carry: bool, store: bool) {
        let c = u8::from(carry);
        let a = self.a;
        let res16 = i16::from(a) - i16::from(val) - i16::from(c);
        let res = res16 as u8;
        let h = i16::from(a & 0x0F) - i16::from(val & 0x0F) - i16::from(c) < 0;
        if store {
            self.a = res;
        }
        self.set_flags(res == 0, true, h, res16 < 0);
    }

    fn alu_op(&mut self, op: u8, val: u8) {
        match op & 0x07 {
            0 => self.alu_add(val, false),
            1 => self.alu_add(val, self.flag_c()),
            2 => self.alu_sub(val, false, true),
            3 => self.alu_sub(val, self.flag_c(), true),
            4 => {
                self.a &= val;
                self.set_flags(self.a == 0, false, true, false);
            }
            5 => {
                self.a ^= val;
                self.set_flags(self.a == 0, false, false, false);
            }
            6 => {
                self.a |= val;
                self.set_flags(self.a == 0, false, false, false);
            }
            _ => self.alu_sub(val, false, false),
        }
    }

    fn daa(&mut self) {
        let mut a = self.a;
        let mut adjust = 0u8;
        let mut carry = self.flag_c();
        if !self.flag_n() {
            if self.flag_h() || (a & 0x0F) > 9 {
                adjust |= 0x06;
            }
            if carry || a > 0x99 {
                adjust |= 0x60;
                carry = true;
            }
            a = a.wrapping_add(adjust);
        } else {
            if self.flag_h() {
                adjust |= 0x06;
            }
            if carry {
                adjust |= 0x60;
            }
            a = a.wrapping_sub(adjust);
        }
        self.a = a;
        self.set_flags(a == 0, self.flag_n(), false, carry);
    }

    fn add_sp_signed(&mut self, offset: i8) -> u16 {
        let off_u = offset as u8;
        let sp = self.sp;
        let lo = (sp & 0xFF) as u8;
        let h = ((lo & 0x0F) + (off_u & 0x0F)) > 0x0F;
        let c = (u16::from(lo) + u16::from(off_u)) > 0xFF;
        self.set_flags(false, false, h, c);
        sp.wrapping_add(i16::from(offset) as u16)
    }

    fn step_cb(&mut self, bus: &mut GameBoyConsoleBus) -> u32 {
        let cb = self.fetch_u8(bus);
        let reg = cb & 0x07;
        let op = cb >> 6;
        let sub = (cb >> 3) & 0x07;
        let val = self.read_r8(bus, reg);
        let is_hl = reg == 6;

        match op {
            0 => {
                let (res, carry) = match sub {
                    0 => {
                        let c = (val & 0x80) != 0;
                        (val.rotate_left(1), c)
                    }
                    1 => {
                        let c = (val & 0x01) != 0;
                        (val.rotate_right(1), c)
                    }
                    2 => {
                        let c = (val & 0x80) != 0;
                        ((val << 1) | u8::from(self.flag_c()), c)
                    }
                    3 => {
                        let c = (val & 0x01) != 0;
                        ((val >> 1) | (u8::from(self.flag_c()) << 7), c)
                    }
                    4 => {
                        let c = (val & 0x80) != 0;
                        (val << 1, c)
                    }
                    5 => {
                        let c = (val & 0x01) != 0;
                        ((val >> 1) | (val & 0x80), c)
                    }
                    6 => (val.rotate_left(4), false),
                    _ => {
                        let c = (val & 0x01) != 0;
                        (val >> 1, c)
                    }
                };
                self.write_r8(bus, reg, res);
                self.set_flags(res == 0, false, false, carry);
                if is_hl {
                    16
                } else {
                    8
                }
            }
            1 => {
                let z = (val & (1u8 << sub)) == 0;
                self.set_flags(z, false, true, self.flag_c());
                if is_hl {
                    12
                } else {
                    8
                }
            }
            2 => {
                self.write_r8(bus, reg, val & !(1u8 << sub));
                if is_hl {
                    16
                } else {
                    8
                }
            }
            _ => {
                self.write_r8(bus, reg, val | (1u8 << sub));
                if is_hl {
                    16
                } else {
                    8
                }
            }
        }
    }

    fn execute_one_instruction(&mut self, bus: &mut GameBoyConsoleBus) -> Result<u32, Sm83Error> {
        let instr_pc = self.pc;
        let op = self.fetch_u8(bus);
        let cycles = match op {
            0x00 => 4,
            0x01 | 0x11 | 0x21 | 0x31 => {
                let imm = self.fetch_u16(bus);
                self.write_rp(op >> 4, imm);
                12
            }
            0x02 => {
                self.write_mem(bus, self.bc(), self.a);
                8
            }
            0x12 => {
                self.write_mem(bus, self.de(), self.a);
                8
            }
            0x22 => {
                let hl = self.hl();
                self.write_mem(bus, hl, self.a);
                self.set_hl(hl.wrapping_add(1));
                8
            }
            0x32 => {
                let hl = self.hl();
                self.write_mem(bus, hl, self.a);
                self.set_hl(hl.wrapping_sub(1));
                8
            }
            0x0A => {
                self.a = self.read_mem(bus, self.bc());
                8
            }
            0x1A => {
                self.a = self.read_mem(bus, self.de());
                8
            }
            0x2A => {
                let hl = self.hl();
                self.a = self.read_mem(bus, hl);
                self.set_hl(hl.wrapping_add(1));
                8
            }
            0x3A => {
                let hl = self.hl();
                self.a = self.read_mem(bus, hl);
                self.set_hl(hl.wrapping_sub(1));
                8
            }
            0x03 | 0x13 | 0x23 | 0x33 => {
                let rp = op >> 4;
                let v = self.read_rp(rp).wrapping_add(1);
                self.write_rp(rp, v);
                8
            }
            0x0B | 0x1B | 0x2B | 0x3B => {
                let rp = op >> 4;
                let v = self.read_rp(rp).wrapping_sub(1);
                self.write_rp(rp, v);
                8
            }
            0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x34 | 0x3C => {
                let r = (op >> 3) & 0x07;
                let old = self.read_r8(bus, r);
                let res = old.wrapping_add(1);
                self.write_r8(bus, r, res);
                self.set_flags(res == 0, false, (old & 0x0F) == 0x0F, self.flag_c());
                if r == 6 {
                    12
                } else {
                    4
                }
            }
            0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D => {
                let r = (op >> 3) & 0x07;
                let old = self.read_r8(bus, r);
                let res = old.wrapping_sub(1);
                self.write_r8(bus, r, res);
                self.set_flags(res == 0, true, (old & 0x0F) == 0x00, self.flag_c());
                if r == 6 {
                    12
                } else {
                    4
                }
            }
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x36 | 0x3E => {
                let r = (op >> 3) & 0x07;
                let imm = self.fetch_u8(bus);
                self.write_r8(bus, r, imm);
                if r == 6 {
                    12
                } else {
                    8
                }
            }
            0x07 => {
                let c = (self.a & 0x80) != 0;
                self.a = self.a.rotate_left(1);
                self.set_flags(false, false, false, c);
                4
            }
            0x0F => {
                let c = (self.a & 0x01) != 0;
                self.a = self.a.rotate_right(1);
                self.set_flags(false, false, false, c);
                4
            }
            0x17 => {
                let c = (self.a & 0x80) != 0;
                self.a = (self.a << 1) | u8::from(self.flag_c());
                self.set_flags(false, false, false, c);
                4
            }
            0x1F => {
                let c = (self.a & 0x01) != 0;
                self.a = (self.a >> 1) | (u8::from(self.flag_c()) << 7);
                self.set_flags(false, false, false, c);
                4
            }
            0x08 => {
                let addr = self.fetch_u16(bus);
                self.write_mem(bus, addr, (self.sp & 0xFF) as u8);
                self.write_mem(bus, addr.wrapping_add(1), (self.sp >> 8) as u8);
                20
            }
            0x09 | 0x19 | 0x29 | 0x39 => {
                let hl = self.hl();
                let rhs = self.read_rp(op >> 4);
                let sum = u32::from(hl) + u32::from(rhs);
                let h = ((hl & 0x0FFF) + (rhs & 0x0FFF)) > 0x0FFF;
                self.set_hl(sum as u16);
                self.set_flags(self.flag_z(), false, h, sum > 0xFFFF);
                8
            }
            0x10 => {
                let _ = self.fetch_u8(bus);
                self.stopped = true;
                4
            }
            0x18 => {
                let off = self.fetch_u8(bus) as i8;
                self.pc = self.pc.wrapping_add(i16::from(off) as u16);
                12
            }
            0x20 | 0x28 | 0x30 | 0x38 => {
                let off = self.fetch_u8(bus) as i8;
                if self.check_cond((op >> 3) & 0x03) {
                    self.pc = self.pc.wrapping_add(i16::from(off) as u16);
                    12
                } else {
                    8
                }
            }
            0x27 => {
                self.daa();
                4
            }
            0x2F => {
                self.a = !self.a;
                self.set_flags(self.flag_z(), true, true, self.flag_c());
                4
            }
            0x37 => {
                self.set_flags(self.flag_z(), false, false, true);
                4
            }
            0x3F => {
                self.set_flags(self.flag_z(), false, false, !self.flag_c());
                4
            }
            0x76 => {
                self.halted = true;
                4
            }
            0x40..=0x7F => {
                let dst = (op >> 3) & 0x07;
                let src = op & 0x07;
                let v = self.read_r8(bus, src);
                self.write_r8(bus, dst, v);
                if dst == 6 || src == 6 {
                    8
                } else {
                    4
                }
            }
            0x80..=0xBF => {
                let alu = (op >> 3) & 0x07;
                let src = op & 0x07;
                let v = self.read_r8(bus, src);
                self.alu_op(alu, v);
                if src == 6 {
                    8
                } else {
                    4
                }
            }
            0xC0 | 0xC8 | 0xD0 | 0xD8 => {
                if self.check_cond((op >> 3) & 0x03) {
                    self.pc = self.pop_u16(bus);
                    20
                } else {
                    8
                }
            }
            0xC1 => {
                let v = self.pop_u16(bus);
                self.set_bc(v);
                12
            }
            0xD1 => {
                let v = self.pop_u16(bus);
                self.set_de(v);
                12
            }
            0xE1 => {
                let v = self.pop_u16(bus);
                self.set_hl(v);
                12
            }
            0xF1 => {
                let v = self.pop_u16(bus);
                self.set_af(v);
                12
            }
            0xC2 | 0xCA | 0xD2 | 0xDA => {
                let target = self.fetch_u16(bus);
                if self.check_cond((op >> 3) & 0x03) {
                    self.pc = target;
                    16
                } else {
                    12
                }
            }
            0xC3 => {
                self.pc = self.fetch_u16(bus);
                16
            }
            0xC4 | 0xCC | 0xD4 | 0xDC => {
                let target = self.fetch_u16(bus);
                if self.check_cond((op >> 3) & 0x03) {
                    self.push_u16(bus, self.pc);
                    self.pc = target;
                    24
                } else {
                    12
                }
            }
            0xC5 => {
                self.push_u16(bus, self.bc());
                16
            }
            0xD5 => {
                self.push_u16(bus, self.de());
                16
            }
            0xE5 => {
                self.push_u16(bus, self.hl());
                16
            }
            0xF5 => {
                self.push_u16(bus, self.af());
                16
            }
            0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let imm = self.fetch_u8(bus);
                self.alu_op((op >> 3) & 0x07, imm);
                8
            }
            0xC7 | 0xCF | 0xD7 | 0xDF | 0xE7 | 0xEF | 0xF7 | 0xFF => {
                let vec = u16::from(op & 0x38);
                self.push_u16(bus, self.pc);
                self.pc = vec;
                16
            }
            0xC9 => {
                self.pc = self.pop_u16(bus);
                16
            }
            0xCB => self.step_cb(bus),
            0xCD => {
                let target = self.fetch_u16(bus);
                self.push_u16(bus, self.pc);
                self.pc = target;
                24
            }
            0xD9 => {
                self.pc = self.pop_u16(bus);
                self.ime = true;
                16
            }
            0xE0 => {
                let a8 = self.fetch_u8(bus);
                self.write_mem(bus, 0xFF00 | u16::from(a8), self.a);
                12
            }
            0xF0 => {
                let a8 = self.fetch_u8(bus);
                self.a = self.read_mem(bus, 0xFF00 | u16::from(a8));
                12
            }
            0xE2 => {
                self.write_mem(bus, 0xFF00 | u16::from(self.c), self.a);
                8
            }
            0xF2 => {
                self.a = self.read_mem(bus, 0xFF00 | u16::from(self.c));
                8
            }
            0xE8 => {
                let off = self.fetch_u8(bus) as i8;
                self.sp = self.add_sp_signed(off);
                16
            }
            0xF8 => {
                let off = self.fetch_u8(bus) as i8;
                let res = self.add_sp_signed(off);
                self.set_hl(res);
                12
            }
            0xE9 => {
                self.pc = self.hl();
                4
            }
            0xEA => {
                let addr = self.fetch_u16(bus);
                self.write_mem(bus, addr, self.a);
                16
            }
            0xFA => {
                let addr = self.fetch_u16(bus);
                self.a = self.read_mem(bus, addr);
                16
            }
            0xF3 => {
                self.ime = false;
                self.ime_delay = false;
                4
            }
            0xFB => {
                self.ime_delay = true;
                4
            }
            0xF9 => {
                self.sp = self.hl();
                8
            }
            0xD3 | 0xDB | 0xDD | 0xE3 | 0xE4 | 0xEB | 0xEC | 0xED | 0xF4 | 0xFC | 0xFD => {
                return Err(Sm83Error::UndefinedOpcode {
                    pc: instr_pc,
                    opcode: op,
                });
            }
        };
        Ok(cycles)
    }

    /// Execute one SM83 instruction (or 4 idle T-cycles if `halted`/`stopped`),
    /// advance `GameBoyConsoleBus` (PPU + Timer + APU) by the exact T-cycles,
    /// and dispatch any enabled interrupt vector. Performs **zero heap allocations**.
    pub fn step_instruction(
        &mut self,
        bus: &mut GameBoyConsoleBus,
    ) -> Result<Sm83StepOutcome, Sm83Error> {
        if self.joypad_irq_pending {
            self.joypad_irq_pending = false;
            let cur_if = bus.if_reg();
            self.write_mem(bus, 0xFF0F, cur_if | 0x10);
        }

        let mut outcome = Sm83StepOutcome::default();
        let enable_ime_after = self.ime_delay;
        self.ime_delay = false;

        let instr_cycles = if self.halted || self.stopped {
            4
        } else {
            self.execute_one_instruction(bus)?
        };

        let _ = bus.step_cycles(u64::from(instr_cycles))?;
        outcome.t_cycles = instr_cycles;

        if enable_ime_after {
            self.ime = true;
        }

        let pending = bus.if_reg() & bus.ie_reg() & 0x1F;
        if pending != 0 {
            self.halted = false;
            self.stopped = false;
            if self.ime {
                let (mask, vector) = if (pending & 0x01) != 0 {
                    outcome.vblank_dispatched = true;
                    (0x01u8, VECTOR_VBLANK)
                } else if (pending & 0x02) != 0 {
                    outcome.stat_dispatched = true;
                    (0x02u8, VECTOR_STAT)
                } else if (pending & 0x04) != 0 {
                    outcome.timer_dispatched = true;
                    (0x04u8, VECTOR_TIMER)
                } else if (pending & 0x08) != 0 {
                    (0x08u8, VECTOR_SERIAL)
                } else {
                    outcome.joypad_dispatched = true;
                    (0x10u8, VECTOR_JOYPAD)
                };

                self.ime = false;
                let new_if = bus.if_reg() & !mask;
                self.write_mem(bus, 0xFF0F, new_if);
                self.push_u16(bus, self.pc);
                self.pc = vector;
                let _ = bus.step_cycles(20)?;
                outcome.t_cycles = outcome.t_cycles.saturating_add(20);
            }
        }

        Ok(outcome)
    }
}
