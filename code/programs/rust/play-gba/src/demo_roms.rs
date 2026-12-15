//! Clean-room built-in GBA demo ROMs (`mode3-bars`, `sprite-mover`, `dma-directsound`).
//!
//! Each ROM is assembled in memory from verified ARM7TDMI machine code and
//! packaged with a valid 192-byte GBA cartridge header (`0xB2 = 0x96`, valid
//! `0xBD` complement checksum) validated via [`GbaCartridge::from_rom`].

use crate::arm7::{
    compute_gba_header_checksum, GbaBusError, GbaCartridge, BIOS_INTR_FLAGS_ADDR,
    BIOS_IRQ_HANDLER_ADDR, HEADER_CHECKSUM_ADDR, HEADER_FIXED_UNIT_ADDR, MIN_GBA_ROM_BYTES,
    REG_KEYINPUT, ROM_BASE,
};
use core::fmt;
use sim_gba_audio_timer::{
    REG_FIFO_A, REG_SOUND1CNT_H, REG_SOUND1CNT_L, REG_SOUND1CNT_X, REG_SOUND4CNT_H,
    REG_SOUND4CNT_L, REG_SOUNDBIAS, REG_SOUNDCNT_H, REG_SOUNDCNT_L, REG_SOUNDCNT_X, REG_TM0CNT_L,
};
use sim_gba_ppu_dma::{IRQ_VBLANK, OAM_BASE, PRAM_BASE, REG_IE, REG_IF, REG_IME, VRAM_BASE};
use std::collections::BTreeMap;

const REG_DISPCNT: u32 = 0x0400_0000;
const REG_DISPSTAT: u32 = 0x0400_0004;
const REG_BG0CNT: u32 = 0x0400_0008;
const REG_BG0HOFS: u32 = 0x0400_0010;
const REG_BLDCNT: u32 = 0x0400_0050;
const REG_BLDY: u32 = 0x0400_0054;
const REG_DMA1SAD: u32 = 0x0400_00BC;
const REG_DMA1DAD: u32 = 0x0400_00C0;
const REG_DMA1CNT_L: u32 = 0x0400_00C4;
const REG_DMA1CNT_H: u32 = 0x0400_00C6;
const REG_DMA3SAD: u32 = 0x0400_00D4;
const REG_DMA3DAD: u32 = 0x0400_00D8;
const REG_DMA3CNT_L: u32 = 0x0400_00DC;
const REG_DMA3CNT_H: u32 = 0x0400_00DE;

/// Built-in clean-room Game Boy Advance demonstration ROMs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DemoRomKind {
    /// Mode 3 `240x160` RGB555 color bars / gradient testcard + DMG CH1 chime.
    Mode3Bars,
    /// Mode 0 tiled background + OAM sprite moved by `KEYINPUT` + A/B SFX.
    SpriteMover,
    /// Mode 4 + DMA3 VRAM blit + Timer 0 + DMA1 DirectSound FIFO A + `BLDY` fade.
    DmaDirectSound,
}

impl DemoRomKind {
    /// Canonical lowercase CLI slug for this demo ROM.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Mode3Bars => "mode3-bars",
            Self::SpriteMover => "sprite-mover",
            Self::DmaDirectSound => "dma-directsound",
        }
    }

    /// Parse a demo ROM slug (`mode3-bars`, `sprite-mover`, `dma-directsound`).
    pub fn from_slug(s: &str) -> Option<Self> {
        match s {
            "mode3-bars" => Some(Self::Mode3Bars),
            "sprite-mover" => Some(Self::SpriteMover),
            "dma-directsound" => Some(Self::DmaDirectSound),
            _ => None,
        }
    }

    /// Return all 3 built-in demo ROM variants in showcase order.
    pub const fn all() -> [Self; 3] {
        [Self::Mode3Bars, Self::SpriteMover, Self::DmaDirectSound]
    }
}

impl fmt::Display for DemoRomKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Errors raised while assembling a built-in clean-room GBA demo ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DemoRomError {
    /// Referenced an undefined ARM label.
    MissingLabel(String),
    /// Branch or PC-relative literal offset exceeded ARM encoding limits.
    OffsetOutOfRange(String),
    /// Cartridge header validation failed.
    Cartridge(GbaBusError),
}

impl fmt::Display for DemoRomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingLabel(lbl) => write!(f, "missing ARM label: {lbl}"),
            Self::OffsetOutOfRange(lbl) => write!(f, "ARM offset out of range: {lbl}"),
            Self::Cartridge(e) => write!(f, "GBA cartridge error: {e}"),
        }
    }
}

impl std::error::Error for DemoRomError {}

impl From<GbaBusError> for DemoRomError {
    fn from(value: GbaBusError) -> Self {
        Self::Cartridge(value)
    }
}

/// Build and validate the raw `.gba` ROM image for `kind`.
pub fn build_demo_rom(kind: DemoRomKind) -> Result<Vec<u8>, DemoRomError> {
    let bytes = match kind {
        DemoRomKind::Mode3Bars => build_mode3_bars_rom()?,
        DemoRomKind::SpriteMover => build_sprite_mover_rom()?,
        DemoRomKind::DmaDirectSound => build_dma_directsound_rom()?,
    };
    let _ = GbaCartridge::from_rom(&bytes)?;
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Clean-room ARM7TDMI mini-assembler
// ---------------------------------------------------------------------------

const COND_EQ: u32 = 0x0;
const COND_NE: u32 = 0x1;
const COND_LT: u32 = 0xB;
const COND_LE: u32 = 0xD;
const COND_AL: u32 = 0xE;

#[derive(Clone, Copy)]
enum FixupKind {
    Branch24,
    LdrLit12,
    AdrLit,
}

struct Fixup {
    offset: usize,
    label: &'static str,
    kind: FixupKind,
    rd: u32,
}

struct ArmAsm {
    buf: Vec<u8>,
    labels: BTreeMap<&'static str, usize>,
    fixups: Vec<Fixup>,
    addr_fixups: Vec<(usize, &'static str)>,
    literals: Vec<(&'static str, LiteralVal)>,
}

enum LiteralVal {
    Const(u32),
    LabelAddr(&'static str),
}

impl ArmAsm {
    fn new(title: &[u8], game_code: &[u8; 4], maker: &[u8; 2]) -> Self {
        let mut buf = vec![0u8; MIN_GBA_ROM_BYTES];
        // Clean-room geometric marker pattern in logo slot (0x04..0xA0)
        for (i, slot) in buf[0x04..0xA0].iter_mut().enumerate() {
            *slot = ((i.wrapping_mul(37)) ^ 0xA5) as u8;
        }
        let tlen = title.len().min(12);
        buf[0xA0..0xA0 + tlen].copy_from_slice(&title[..tlen]);
        buf[0xAC..0xB0].copy_from_slice(game_code);
        buf[0xB0..0xB2].copy_from_slice(maker);
        buf[HEADER_FIXED_UNIT_ADDR] = 0x96;
        buf[0xBC] = 0x00;

        let mut asm = Self {
            buf,
            labels: BTreeMap::new(),
            fixups: Vec::new(),
            addr_fixups: Vec::new(),
            literals: Vec::new(),
        };
        // Entry at 0x0000 branches to 0x00C0 (post-header)
        let entry_b = 0xEA00_002Eu32;
        asm.buf[0..4].copy_from_slice(&entry_b.to_le_bytes());
        asm
    }

    fn label(&mut self, name: &'static str) {
        self.labels.insert(name, self.buf.len());
    }

    fn align4(&mut self) {
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0);
        }
    }

    fn emit32(&mut self, word: u32) {
        self.buf.extend_from_slice(&word.to_le_bytes());
    }

    fn emit_u16(&mut self, hw: u16) {
        self.buf.extend_from_slice(&hw.to_le_bytes());
    }

    fn emit_bytes(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    // ARM Data Processing (immediate)
    fn dp_imm(&mut self, op_s: u32, rn: u32, rd: u32, imm8: u8, rot4: u8) {
        let word = (COND_AL << 28)
            | (1 << 25)
            | op_s
            | (rn << 16)
            | (rd << 12)
            | (u32::from(rot4 & 0xF) << 8)
            | u32::from(imm8);
        self.emit32(word);
    }

    // ARM Data Processing (register)
    fn dp_reg(&mut self, cond: u32, op: u32, s: bool, rn: u32, rd: u32, rm: u32) {
        let word = (cond << 28) | (op << 21) | (u32::from(s) << 20) | (rn << 16) | (rd << 12) | rm;
        self.emit32(word);
    }

    fn mov_imm(&mut self, rd: u32, imm8: u8) {
        self.dp_imm(0xD << 21, 0, rd, imm8, 0);
    }

    fn add_imm(&mut self, rd: u32, rn: u32, imm8: u8) {
        self.dp_imm(0x4 << 21, rn, rd, imm8, 0);
    }

    fn sub_imm(&mut self, rd: u32, rn: u32, imm8: u8) {
        self.dp_imm(0x2 << 21, rn, rd, imm8, 0);
    }

    fn add_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(COND_AL, 0x4, false, rn, rd, rm);
    }

    fn orr_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(COND_AL, 0xC, false, rn, rd, rm);
    }

    fn and_imm(&mut self, rd: u32, rn: u32, imm8: u8) {
        self.dp_imm(0x0 << 21, rn, rd, imm8, 0);
    }

    fn eor_imm(&mut self, rd: u32, rn: u32, imm8: u8) {
        self.dp_imm(0x1 << 21, rn, rd, imm8, 0);
    }

    fn cmp_imm(&mut self, rn: u32, imm8: u8) {
        self.dp_imm((0xA << 21) | (1 << 20), rn, 0, imm8, 0);
    }

    fn tst_imm(&mut self, rn: u32, imm8: u8, rot4: u8) {
        self.dp_imm((0x8 << 21) | (1 << 20), rn, 0, imm8, rot4);
    }

    fn mvn_reg(&mut self, rd: u32, rm: u32) {
        self.dp_reg(COND_AL, 0xF, false, 0, rd, rm);
    }

    fn lsl_imm(&mut self, rd: u32, rm: u32, shift: u32) {
        let word = (COND_AL << 28) | (0xD << 21) | (rd << 12) | ((shift & 0x1F) << 7) | rm;
        self.emit32(word);
    }

    fn ldr_imm(&mut self, rd: u32, rn: u32, offset12: i32) {
        let up = offset12 >= 0;
        let mag = offset12.unsigned_abs() & 0xFFF;
        let word = (COND_AL << 28)
            | (1 << 26)
            | (1 << 24)
            | (u32::from(up) << 23)
            | (1 << 20)
            | (rn << 16)
            | (rd << 12)
            | mag;
        self.emit32(word);
    }

    fn str_imm(&mut self, rd: u32, rn: u32, offset12: i32) {
        let up = offset12 >= 0;
        let mag = offset12.unsigned_abs() & 0xFFF;
        let word = (COND_AL << 28)
            | (1 << 26)
            | (1 << 24)
            | (u32::from(up) << 23)
            | (rn << 16)
            | (rd << 12)
            | mag;
        self.emit32(word);
    }

    fn ldrh_imm(&mut self, rd: u32, rn: u32, offset8: u8) {
        let hi = u32::from((offset8 >> 4) & 0xF);
        let lo = u32::from(offset8 & 0xF);
        let word = (COND_AL << 28)
            | (1 << 24)
            | (1 << 23)
            | (1 << 22)
            | (1 << 20)
            | (rn << 16)
            | (rd << 12)
            | (hi << 8)
            | 0xB0
            | lo;
        self.emit32(word);
    }

    fn strh_imm(&mut self, rd: u32, rn: u32, offset8: u8) {
        let hi = u32::from((offset8 >> 4) & 0xF);
        let lo = u32::from(offset8 & 0xF);
        let word = (COND_AL << 28)
            | (1 << 24)
            | (1 << 23)
            | (1 << 22)
            | (rn << 16)
            | (rd << 12)
            | (hi << 8)
            | 0xB0
            | lo;
        self.emit32(word);
    }

    fn ldr_lit(&mut self, rd: u32, label: &'static str) {
        let offset = self.buf.len();
        self.emit32(0);
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::LdrLit12,
            rd,
        });
    }

    fn ldr_const(&mut self, rd: u32, value: u32, lit_label: &'static str) {
        self.ldr_lit(rd, lit_label);
        self.literals.push((lit_label, LiteralVal::Const(value)));
    }

    fn ldr_rom_addr(&mut self, rd: u32, target_label: &'static str, lit_label: &'static str) {
        self.ldr_lit(rd, lit_label);
        self.literals
            .push((lit_label, LiteralVal::LabelAddr(target_label)));
    }

    fn adr_label(&mut self, rd: u32, label: &'static str) {
        let offset = self.buf.len();
        self.emit32(0);
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::AdrLit,
            rd,
        });
    }

    fn b(&mut self, label: &'static str) {
        self.b_cond(COND_AL, label);
    }

    fn b_cond(&mut self, cond: u32, label: &'static str) {
        let offset = self.buf.len();
        self.emit32(cond << 28);
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::Branch24,
            rd: 0,
        });
    }

    fn bx(&mut self, rm: u32) {
        self.emit32(0xE12F_FF10 | rm);
    }

    fn swi(&mut self, imm: u8) {
        self.emit32(0xEF00_0000 | u32::from(imm));
    }

    fn emit_literal_pool(&mut self) {
        self.align4();
        let lits = core::mem::take(&mut self.literals);
        for (lbl, val) in lits {
            self.label(lbl);
            match val {
                LiteralVal::Const(v) => self.emit32(v),
                LiteralVal::LabelAddr(target) => {
                    let off = self.buf.len();
                    self.emit32(0);
                    self.addr_fixups.push((off, target));
                }
            }
        }
    }

    /// Standard GBA IRQ handler acknowledging `REG_IF` and updating `BIOS_INTR_FLAGS_ADDR`.
    fn emit_irq_handler(&mut self, name: &'static str) {
        self.label(name);
        self.ldr_const(0, REG_IF, "lit_irq_reg_if");
        self.ldrh_imm(1, 0, 0);
        self.strh_imm(1, 0, 0);
        self.ldr_const(2, BIOS_INTR_FLAGS_ADDR, "lit_irq_bios_flags");
        self.ldrh_imm(3, 2, 0);
        self.orr_reg(3, 3, 1);
        self.strh_imm(3, 2, 0);
        self.bx(14);
    }

    fn install_irq_and_enable_vblank(&mut self, irq_label: &'static str) {
        self.adr_label(0, irq_label);
        self.ldr_const(1, BIOS_IRQ_HANDLER_ADDR, "lit_bios_irq_vec");
        self.str_imm(0, 1, 0);

        self.ldr_const(0, REG_DISPSTAT, "lit_dispstat");
        self.mov_imm(1, 0x08);
        self.strh_imm(1, 0, 0);

        self.ldr_const(0, REG_IE, "lit_reg_ie");
        self.mov_imm(1, IRQ_VBLANK as u8);
        self.strh_imm(1, 0, 0);

        self.ldr_const(0, REG_IME, "lit_reg_ime");
        self.mov_imm(1, 1);
        self.strh_imm(1, 0, 0);
    }

    fn finish(mut self) -> Result<Vec<u8>, DemoRomError> {
        for fx in &self.fixups {
            let target = *self
                .labels
                .get(fx.label)
                .ok_or_else(|| DemoRomError::MissingLabel(fx.label.to_string()))?;
            let pc_plus_8 = fx.offset + 8;
            let word = match fx.kind {
                FixupKind::Branch24 => {
                    let diff = (target as isize) - (pc_plus_8 as isize);
                    if diff.rem_euclid(4) != 0 {
                        return Err(DemoRomError::OffsetOutOfRange(fx.label.to_string()));
                    }
                    let imm24 = diff >> 2;
                    if !(-0x80_0000..=0x7F_FFFF).contains(&imm24) {
                        return Err(DemoRomError::OffsetOutOfRange(fx.label.to_string()));
                    }
                    let cond = u32::from_le_bytes([
                        self.buf[fx.offset],
                        self.buf[fx.offset + 1],
                        self.buf[fx.offset + 2],
                        self.buf[fx.offset + 3],
                    ]) & 0xF000_0000;
                    cond | (0x5 << 25) | ((imm24 as u32) & 0x00FF_FFFF)
                }
                FixupKind::LdrLit12 => {
                    let diff = (target as isize) - (pc_plus_8 as isize);
                    let up = diff >= 0;
                    let mag = diff.unsigned_abs();
                    if mag > 0xFFF {
                        return Err(DemoRomError::OffsetOutOfRange(fx.label.to_string()));
                    }
                    (COND_AL << 28)
                        | (1 << 26)
                        | (1 << 24)
                        | (u32::from(up) << 23)
                        | (1 << 20)
                        | (15 << 16)
                        | (fx.rd << 12)
                        | (mag as u32)
                }
                FixupKind::AdrLit => {
                    let diff = (target as isize) - (pc_plus_8 as isize);
                    let add = diff >= 0;
                    let mag = diff.unsigned_abs();
                    if mag > 0x3FC || (mag & 3) != 0 {
                        return Err(DemoRomError::OffsetOutOfRange(fx.label.to_string()));
                    }
                    let imm8 = (mag >> 2) as u8;
                    let op = if add { 0x4 } else { 0x2 };
                    // ADD/SUB Rd, PC, #(imm8 ROR 30) == imm8 << 2
                    (COND_AL << 28)
                        | (1 << 25)
                        | (op << 21)
                        | (15 << 16)
                        | (fx.rd << 12)
                        | (0xF << 8)
                        | u32::from(imm8)
                }
            };
            self.buf[fx.offset..fx.offset + 4].copy_from_slice(&word.to_le_bytes());
        }

        for &(off, label) in &self.addr_fixups {
            let target = *self
                .labels
                .get(label)
                .ok_or_else(|| DemoRomError::MissingLabel(label.to_string()))?;
            let addr = ROM_BASE.wrapping_add(target as u32);
            self.buf[off..off + 4].copy_from_slice(&addr.to_le_bytes());
        }

        let chk = compute_gba_header_checksum(&self.buf).unwrap_or(0);
        self.buf[HEADER_CHECKSUM_ADDR] = chk;
        Ok(self.buf)
    }
}

// ---------------------------------------------------------------------------
// 1. mode3-bars: Mode 3 240x160 RGB555 color bars / gradient + DMG CH1 chime
// ---------------------------------------------------------------------------

fn build_mode3_bars_rom() -> Result<Vec<u8>, DemoRomError> {
    let mut a = ArmAsm::new(b"MODE3BARS", b"GM3B", b"01");

    // Set DISPCNT = 0x0403 (Mode 3 + BG2)
    a.ldr_const(0, REG_DISPCNT, "m3_dispcnt");
    a.ldr_const(1, 0x0403, "m3_dispcnt_val");
    a.strh_imm(1, 0, 0);

    // Draw 160 scanlines by building each scanline in IWRAM (0x0300_0000) and
    // blitting 120 words via DMA3 to VRAM (0x0600_0000 + y * 480).
    // R4 = y (0..160), R5 = VRAM dst
    a.mov_imm(4, 0);
    a.ldr_const(5, VRAM_BASE, "m3_vram");

    a.label("m3_row_loop");
    // Build 8 bars of 30 pixels (15 words) in IWRAM 0x0300_0000
    a.ldr_const(6, 0x0300_0000, "m3_iwram_line");
    a.adr_label(7, "m3_bar_colors");
    a.mov_imm(8, 0); // bar index 0..8

    a.label("m3_bar_loop");
    a.lsl_imm(9, 8, 2); // offset = bar * 4
    a.add_reg(9, 7, 9);
    a.ldr_imm(10, 9, 0); // packed pair of RGB555 colors (base)

    // Modulate brightness subtly every 32 rows (checker/gradient band)
    a.tst_imm(4, 0x10, 0);
    a.b_cond(COND_EQ, "m3_no_dim");
    a.ldr_const(11, 0x3DEF_3DEF, "m3_dim_mask");
    a.dp_reg(COND_AL, 0x0, false, 10, 10, 11); // AND R10, R10, R11 (subtle vertical band)
    a.label("m3_no_dim");

    // Write 15 words (30 pixels) for this bar into IWRAM line buffer
    a.mov_imm(11, 15);
    a.label("m3_px_loop");
    a.str_imm(10, 6, 0);
    a.add_imm(6, 6, 4);
    a.dp_imm((0x2 << 21) | (1 << 20), 11, 11, 1, 0); // SUBS R11, R11, #1
    a.b_cond(COND_NE, "m3_px_loop");

    a.add_imm(8, 8, 1);
    a.cmp_imm(8, 8);
    a.b_cond(COND_LT, "m3_bar_loop");

    // DMA3 copy 120 words from 0x0300_0000 to R5 (VRAM row)
    a.ldr_const(0, REG_DMA3SAD, "m3_dma3sad");
    a.ldr_const(1, 0x0300_0000, "m3_iwram_src");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "m3_dma3dad");
    a.str_imm(5, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "m3_dma3cntl");
    a.mov_imm(1, 120);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "m3_dma3cnth");
    a.ldr_const(1, 0x8400, "m3_dma3_go"); // Enable | 32-bit
    a.strh_imm(1, 0, 0);

    a.ldr_const(1, 480, "m3_row_stride");
    a.add_reg(5, 5, 1);
    a.add_imm(4, 4, 1);
    a.cmp_imm(4, 160);
    a.b_cond(COND_LT, "m3_row_loop");

    // Configure DMG CH1 chime
    a.ldr_const(0, REG_SOUNDCNT_X, "m3_soundx");
    a.mov_imm(1, 0x80);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDCNT_L, "m3_soundl");
    a.ldr_const(1, 0xFF77, "m3_soundl_v");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDCNT_H, "m3_soundh");
    a.mov_imm(1, 0x02);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDBIAS, "m3_bias");
    a.ldr_const(1, 0x0200, "m3_bias_v");
    a.strh_imm(1, 0, 0);

    a.ldr_const(0, REG_SOUND1CNT_L, "m3_s1l");
    a.mov_imm(1, 0x11);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUND1CNT_H, "m3_s1h");
    a.ldr_const(1, 0xC080, "m3_s1h_v");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUND1CNT_X, "m3_s1x");
    a.ldr_const(1, 0x8400, "m3_s1x_v");
    a.strh_imm(1, 0, 0);

    a.install_irq_and_enable_vblank("m3_irq_handler");

    a.mov_imm(4, 0);
    a.label("m3_main_loop");
    a.swi(0x05); // VBlankIntrWait
    a.add_imm(4, 4, 1);
    a.and_imm(5, 4, 0x0F);
    a.cmp_imm(5, 0);
    a.b_cond(COND_NE, "m3_main_loop");
    a.ldr_const(0, REG_SOUND1CNT_X, "m3_s1x_re");
    a.ldr_const(1, 0x8420, "m3_s1x_re_v");
    a.strh_imm(1, 0, 0);
    a.b("m3_main_loop");

    a.emit_irq_handler("m3_irq_handler");

    a.align4();
    a.label("m3_bar_colors");
    let bars: [u16; 8] = [
        0x7FFF, // White
        0x03FF, // Yellow
        0x7FE0, // Cyan
        0x03E0, // Green
        0x7C1F, // Magenta
        0x001F, // Red
        0x7C00, // Blue
        0x2108, // Charcoal
    ];
    for c in bars {
        let pair = u32::from(c) | (u32::from(c) << 16);
        a.emit32(pair);
    }

    a.emit_literal_pool();
    a.finish()
}

// ---------------------------------------------------------------------------
// 2. sprite-mover: Mode 0 BG + OAM sprite driven by KEYINPUT + A/B SFX
// ---------------------------------------------------------------------------

fn build_sprite_mover_rom() -> Result<Vec<u8>, DemoRomError> {
    let mut a = ArmAsm::new(b"SPRTMOVR", b"GSPM", b"01");

    // DISPCNT = 0x1140 (Mode 0 | BG0 | OBJ | 1D OBJ)
    a.ldr_const(0, REG_DISPCNT, "sm_dispcnt");
    a.ldr_const(1, 0x1140, "sm_dispcnt_v");
    a.strh_imm(1, 0, 0);

    // BG0CNT = 0x0800 (charblock 0, screenblock 8, 4bpp, 32x32)
    a.ldr_const(0, REG_BG0CNT, "sm_bg0cnt");
    a.ldr_const(1, 0x0800, "sm_bg0cnt_v");
    a.strh_imm(1, 0, 0);

    // DMA3 copy PRAM (BG + OBJ palettes) from ROM
    a.ldr_const(0, REG_DMA3SAD, "sm_d3_pal_s");
    a.ldr_rom_addr(1, "sm_pal_data", "sm_pal_addr");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "sm_d3_pal_d");
    a.ldr_const(1, PRAM_BASE, "sm_pram");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "sm_d3_pal_l");
    a.mov_imm(1, 0); // 1024 bytes = 256 words (DMA3 CNT_L=256)
    a.ldr_const(1, 256, "sm_pal_words");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "sm_d3_pal_h");
    a.ldr_const(1, 0x8400, "sm_dma_go_1");
    a.strh_imm(1, 0, 0);

    // DMA3 copy 3 BG tiles (24 words) -> VRAM 0x0600_0000
    a.ldr_const(0, REG_DMA3SAD, "sm_d3_bgt_s");
    a.ldr_rom_addr(1, "sm_bg_tiles", "sm_bgt_addr");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "sm_d3_bgt_d");
    a.ldr_const(1, VRAM_BASE, "sm_vram_bg");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "sm_d3_bgt_l");
    a.mov_imm(1, 24);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "sm_d3_bgt_h");
    a.ldr_const(1, 0x8400, "sm_dma_go_2");
    a.strh_imm(1, 0, 0);

    // DMA3 copy 4 OBJ tiles (32 words) -> OBJ VRAM 0x0601_0000
    a.ldr_const(0, REG_DMA3SAD, "sm_d3_obj_s");
    a.ldr_rom_addr(1, "sm_obj_tiles", "sm_obj_addr");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "sm_d3_obj_d");
    a.ldr_const(1, VRAM_BASE + 0x1_0000, "sm_vram_obj");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "sm_d3_obj_l");
    a.mov_imm(1, 32);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "sm_d3_obj_h");
    a.ldr_const(1, 0x8400, "sm_dma_go_3");
    a.strh_imm(1, 0, 0);

    // DMA3 copy 32x32 BG0 tilemap (512 words) -> 0x0600_4000 (screenblock 8)
    a.ldr_const(0, REG_DMA3SAD, "sm_d3_map_s");
    a.ldr_rom_addr(1, "sm_bg_map", "sm_map_addr");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "sm_d3_map_d");
    a.ldr_const(1, VRAM_BASE + 0x4000, "sm_vram_map");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "sm_d3_map_l");
    a.ldr_const(1, 512, "sm_map_words");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "sm_d3_map_h");
    a.ldr_const(1, 0x8400, "sm_dma_go_4");
    a.strh_imm(1, 0, 0);

    // Enable DMG sound
    a.ldr_const(0, REG_SOUNDCNT_X, "sm_sndx");
    a.mov_imm(1, 0x80);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDCNT_L, "sm_sndl");
    a.ldr_const(1, 0xFF77, "sm_sndl_v");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDCNT_H, "sm_sndh");
    a.mov_imm(1, 0x02);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDBIAS, "sm_bias");
    a.ldr_const(1, 0x0200, "sm_bias_v");
    a.strh_imm(1, 0, 0);

    a.install_irq_and_enable_vblank("sm_irq_handler");

    // State in registers: R4 = sprite X (112), R5 = sprite Y (72), R6 = bg_scroll_x (0), R7 = pal_bank (0)
    a.mov_imm(4, 112);
    a.mov_imm(5, 72);
    a.mov_imm(6, 0);
    a.mov_imm(7, 0);

    a.label("sm_main_loop");
    // Poll KEYINPUT (0x0400_0130, active-low) -> R8 = (!KEYINPUT) & 0x03FF
    a.ldr_const(0, REG_KEYINPUT, "sm_keyinput");
    a.ldrh_imm(8, 0, 0);
    a.mvn_reg(8, 8);
    a.ldr_const(9, 0x03FF, "sm_keymask");
    a.dp_reg(COND_AL, 0x0, false, 8, 8, 9);

    // Right (bit 4 = 0x10)
    a.tst_imm(8, 0x10, 0);
    a.b_cond(COND_EQ, "sm_no_right");
    a.add_imm(4, 4, 2);
    a.cmp_imm(4, 224);
    a.b_cond(COND_LE, "sm_no_right");
    a.mov_imm(4, 224);
    a.label("sm_no_right");

    // Left (bit 5 = 0x20)
    a.tst_imm(8, 0x20, 0);
    a.b_cond(COND_EQ, "sm_no_left");
    a.cmp_imm(4, 2);
    a.b_cond(COND_LT, "sm_clamp_left");
    a.sub_imm(4, 4, 2);
    a.b("sm_no_left");
    a.label("sm_clamp_left");
    a.mov_imm(4, 0);
    a.label("sm_no_left");

    // Up (bit 6 = 0x40)
    a.tst_imm(8, 0x40, 0);
    a.b_cond(COND_EQ, "sm_no_up");
    a.cmp_imm(5, 2);
    a.b_cond(COND_LT, "sm_clamp_up");
    a.sub_imm(5, 5, 2);
    a.b("sm_no_up");
    a.label("sm_clamp_up");
    a.mov_imm(5, 0);
    a.label("sm_no_up");

    // Down (bit 7 = 0x80)
    a.tst_imm(8, 0x80, 0);
    a.b_cond(COND_EQ, "sm_no_down");
    a.add_imm(5, 5, 2);
    a.cmp_imm(5, 144);
    a.b_cond(COND_LE, "sm_no_down");
    a.mov_imm(5, 144);
    a.label("sm_no_down");

    // R shoulder (bit 8 = 0x100) -> scroll BG0HOFS right
    a.tst_imm(8, 1, 12); // 1 ROR 24 = 0x100
    a.b_cond(COND_EQ, "sm_no_r");
    a.add_imm(6, 6, 1);
    a.label("sm_no_r");

    // L shoulder (bit 9 = 0x200) -> scroll BG0HOFS left
    a.tst_imm(8, 2, 12); // 2 ROR 24 = 0x200
    a.b_cond(COND_EQ, "sm_no_l");
    a.sub_imm(6, 6, 1);
    a.label("sm_no_l");

    // Select (bit 2 = 0x04) -> recenter sprite
    a.tst_imm(8, 0x04, 0);
    a.b_cond(COND_EQ, "sm_no_sel");
    a.mov_imm(4, 112);
    a.mov_imm(5, 72);
    a.label("sm_no_sel");

    // Start (bit 3 = 0x08) -> toggle palette bank 0/1
    a.tst_imm(8, 0x08, 0);
    a.b_cond(COND_EQ, "sm_no_start");
    a.eor_imm(7, 7, 1);
    a.label("sm_no_start");

    // A (bit 0 = 0x01) -> DMG CH1 pulse SFX
    a.tst_imm(8, 0x01, 0);
    a.b_cond(COND_EQ, "sm_no_a");
    a.ldr_const(0, REG_SOUND1CNT_L, "sm_s1l");
    a.mov_imm(1, 0x15);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUND1CNT_H, "sm_s1h");
    a.ldr_const(1, 0xC080, "sm_s1h_v");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUND1CNT_X, "sm_s1x");
    a.ldr_const(1, 0x8520, "sm_s1x_v");
    a.strh_imm(1, 0, 0);
    a.label("sm_no_a");

    // B (bit 1 = 0x02) -> DMG CH4 noise SFX
    a.tst_imm(8, 0x02, 0);
    a.b_cond(COND_EQ, "sm_no_b");
    a.ldr_const(0, REG_SOUND4CNT_L, "sm_s4l");
    a.ldr_const(1, 0xC000, "sm_s4l_v");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUND4CNT_H, "sm_s4h");
    a.ldr_const(1, 0x8021, "sm_s4h_v");
    a.strh_imm(1, 0, 0);
    a.label("sm_no_b");

    // Update BG0HOFS
    a.ldr_const(0, REG_BG0HOFS, "sm_bg0hofs");
    a.strh_imm(6, 0, 0);

    // Update OAM Slot 0 (0x0700_0000): attr0 = Y, attr1 = 0x4000 | X (16x16), attr2 = pal_bank << 12
    a.ldr_const(0, OAM_BASE, "sm_oam");
    a.and_imm(9, 5, 0xFF);
    a.strh_imm(9, 0, 0);
    a.ldr_const(9, 0x4000, "sm_oam_sz16");
    a.orr_reg(9, 9, 4);
    a.strh_imm(9, 0, 2);
    a.lsl_imm(9, 7, 12);
    a.strh_imm(9, 0, 4);

    a.swi(0x05); // VBlankIntrWait
    a.b("sm_main_loop");

    a.emit_irq_handler("sm_irq_handler");
    a.emit_literal_pool();

    // Embedded palette, tiles, and tilemap (4-byte aligned)
    a.align4();
    a.label("sm_pal_data");
    let mut pram = [0u16; 512];
    // BG palette 0
    pram[0] = 0x1882;
    pram[1] = 0x2D4A;
    pram[2] = 0x5AA5;
    pram[3] = 0x7F58;
    // OBJ palette 0 (offset 256)
    pram[256 + 1] = 0x02BF;
    pram[256 + 2] = 0x03FF;
    pram[256 + 3] = 0x7FFF;
    // OBJ palette 1 (offset 272)
    pram[272 + 1] = 0x7C1F;
    pram[272 + 2] = 0x7FE0;
    pram[272 + 3] = 0x7FFF;
    for c in pram {
        a.emit_u16(c);
    }

    a.align4();
    a.label("sm_bg_tiles");
    // Tile 0: solid color 0 (32 bytes)
    a.emit_bytes(&[0u8; 32]);
    // Tile 1: subtle dot/grid using color 1 (32 bytes)
    for row in 0..8 {
        let word: u32 = if row == 0 { 0x1111_1111 } else { 0x0000_0001 };
        a.emit32(word);
    }
    // Tile 2: bright border block using colors 2 and 3 (32 bytes)
    for row in 0..8 {
        let word: u32 = if row == 0 || row == 7 {
            0x3333_3333
        } else {
            0x3222_2223
        };
        a.emit32(word);
    }

    a.align4();
    a.label("sm_obj_tiles");
    // 4 tiles (16x16 4bpp sprite = 128 bytes) forming a bright diamond/ship
    for ty in 0..2 {
        for tx in 0..2 {
            for py in 0..8 {
                let mut row_val = 0u32;
                for px in 0..8 {
                    let gx = tx * 8 + px;
                    let gy = ty * 8 + py;
                    let dx = (gx - 7_i32).abs();
                    let dy = (gy - 7_i32).abs();
                    let dist = dx + dy;
                    let nib = if dist <= 2 {
                        3u32
                    } else if dist <= 5 {
                        2u32
                    } else if dist <= 7 {
                        1u32
                    } else {
                        0u32
                    };
                    row_val |= nib << (px * 4);
                }
                a.emit32(row_val);
            }
        }
    }

    a.align4();
    a.label("sm_bg_map");
    for y in 0..32u16 {
        for x in 0..32u16 {
            let tile = if x == 0 || x == 29 || y == 0 || y == 19 {
                2u16
            } else if ((x + y) & 1) == 0 {
                1u16
            } else {
                0u16
            };
            a.emit_u16(tile);
        }
    }

    a.finish()
}

// ---------------------------------------------------------------------------
// 3. dma-directsound: Mode 4 + DMA3 VRAM blit + Timer 0 + DMA1 FIFO A + BLDY
// ---------------------------------------------------------------------------

fn build_dma_directsound_rom() -> Result<Vec<u8>, DemoRomError> {
    let mut a = ArmAsm::new(b"DMADSNDD", b"GMDS", b"01");

    // DISPCNT = 0x0404 (Mode 4 8bpp bitmap + BG2)
    a.ldr_const(0, REG_DISPCNT, "ds_dispcnt");
    a.ldr_const(1, 0x0404, "ds_dispcnt_v");
    a.strh_imm(1, 0, 0);

    // DMA3 copy 256-color palette (128 words) -> PRAM 0x0500_0000
    a.ldr_const(0, REG_DMA3SAD, "ds_d3_pal_s");
    a.ldr_rom_addr(1, "ds_pal_256", "ds_pal_addr");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "ds_d3_pal_d");
    a.ldr_const(1, PRAM_BASE, "ds_pram");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "ds_d3_pal_l");
    a.mov_imm(1, 128);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "ds_d3_pal_h");
    a.ldr_const(1, 0x8400, "ds_dma3_go1");
    a.strh_imm(1, 0, 0);

    // DMA3 copy 240x160 8bpp Mode 4 bitmap (9600 words) -> VRAM 0x0600_0000
    a.ldr_const(0, REG_DMA3SAD, "ds_d3_bmp_s");
    a.ldr_rom_addr(1, "ds_mode4_bitmap", "ds_bmp_addr");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3DAD, "ds_d3_bmp_d");
    a.ldr_const(1, VRAM_BASE, "ds_vram");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_L, "ds_d3_bmp_l");
    a.ldr_const(1, 9_600, "ds_bmp_words");
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA3CNT_H, "ds_d3_bmp_h");
    a.ldr_const(1, 0x8400, "ds_dma3_go2");
    a.strh_imm(1, 0, 0);

    // Configure BLDCNT = 0x0084 (1st target = BG2 bit 2, effect = BrightnessIncrease 2<<6)
    a.ldr_const(0, REG_BLDCNT, "ds_bldcnt");
    a.mov_imm(1, 0x84);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_BLDY, "ds_bldy");
    a.mov_imm(1, 0);
    a.strh_imm(1, 0, 0);

    // Configure DirectSound FIFO A + SOUNDCNT_X + SOUNDBIAS
    a.ldr_const(0, REG_SOUNDCNT_X, "ds_sndx");
    a.mov_imm(1, 0x80);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_SOUNDBIAS, "ds_bias");
    a.ldr_const(1, 0x0200, "ds_bias_v");
    a.strh_imm(1, 0, 0);
    // DirectSound A 100% vol (bit 2), Right (bit 8), Left (bit 9), Timer 0 (bit 10=0), Reset FIFO A (bit 11)
    a.ldr_const(0, REG_SOUNDCNT_H, "ds_sndh");
    a.ldr_const(1, 0x0B04, "ds_sndh_v");
    a.strh_imm(1, 0, 0);

    // Configure DMA1: SAD = ds_pcm_wave, DAD = REG_FIFO_A, Repeat | 32-bit | Special | Enable (0xB600)
    a.ldr_rom_addr(5, "ds_pcm_wave", "ds_pcm_addr");
    a.ldr_const(0, REG_DMA1SAD, "ds_d1_sad");
    a.str_imm(5, 0, 0);
    a.ldr_const(0, REG_DMA1DAD, "ds_d1_dad");
    a.ldr_const(1, REG_FIFO_A, "ds_fifo_a");
    a.str_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA1CNT_L, "ds_d1_cntl");
    a.mov_imm(1, 0);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA1CNT_H, "ds_d1_cnth");
    a.ldr_const(1, 0xB600, "ds_dma1_go");
    a.strh_imm(1, 0, 0);

    // Configure Timer 0: reload 0xFE00 (512 cycles => 32,768 Hz), control 0x0080 (Enable)
    a.ldr_const(0, REG_TM0CNT_L, "ds_tm0");
    a.ldr_const(1, 0x0080_FE00, "ds_tm0_v");
    a.str_imm(1, 0, 0);

    a.install_irq_and_enable_vblank("ds_irq_handler");

    // Main loop: animate BLDY (0..=7) and re-arm DMA1 every 2 frames to loop PCM smoothly
    a.mov_imm(4, 0);
    a.label("ds_main_loop");
    a.swi(0x05); // VBlankIntrWait
    a.add_imm(4, 4, 1);

    a.and_imm(1, 4, 0x07);
    a.ldr_const(0, REG_BLDY, "ds_bldy_loop");
    a.strh_imm(1, 0, 0);

    a.and_imm(1, 4, 0x01);
    a.cmp_imm(1, 0);
    a.b_cond(COND_NE, "ds_main_loop");

    // Re-arm DMA1 source pointer back to ds_pcm_wave
    a.ldr_const(0, REG_DMA1CNT_H, "ds_d1_rst_h");
    a.mov_imm(1, 0);
    a.strh_imm(1, 0, 0);
    a.ldr_const(0, REG_DMA1SAD, "ds_d1_rst_s");
    a.str_imm(5, 0, 0);
    a.ldr_const(0, REG_DMA1CNT_H, "ds_d1_rst_go");
    a.ldr_const(1, 0xB600, "ds_dma1_go2");
    a.strh_imm(1, 0, 0);
    a.b("ds_main_loop");

    a.emit_irq_handler("ds_irq_handler");
    a.emit_literal_pool();

    // 256-color RGB555 gradient palette (512 bytes)
    a.align4();
    a.label("ds_pal_256");
    for i in 0..256u16 {
        let r = (i >> 3) & 0x1F;
        let g = ((i.wrapping_mul(3)) >> 4) & 0x1F;
        let b = (31 - (i >> 3)) & 0x1F;
        let rgb555 = r | (g << 5) | (b << 10);
        a.emit_u16(rgb555);
    }

    // 2,048-byte signed 8-bit PCM DirectSound waveform (multi-harmonic synth tone)
    a.align4();
    a.label("ds_pcm_wave");
    for i in 0..2048usize {
        let phase = (i % 64) as i32;
        let tri = if phase < 32 {
            (phase * 6) - 96
        } else {
            ((64 - phase) * 6) - 96
        };
        let harmonic = if (i & 16) == 0 { 16 } else { -16 };
        let sample = (tri + harmonic).clamp(-112, 112) as i8;
        a.buf.push(sample as u8);
    }

    // 240x160 8bpp Mode 4 bitmap (38,400 bytes)
    a.align4();
    a.label("ds_mode4_bitmap");
    for y in 0..160u32 {
        for x in 0..240u32 {
            let pattern = ((x ^ y).wrapping_add(x / 2).wrapping_add(y)) & 0xFF;
            let idx = if pattern == 0 { 1 } else { pattern as u8 };
            a.buf.push(idx);
        }
    }

    a.finish()
}

/// Helper to build a ROM image with `ROM_BASE` entry header for unit tests.
pub const fn rom_entry_address() -> u32 {
    ROM_BASE
}
