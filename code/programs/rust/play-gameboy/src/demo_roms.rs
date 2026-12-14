//! Clean-room built-in DMG demo ROMs (`testcard`, `sprite-mover`, `stat-raster`).
//!
//! Each ROM is assembled in memory from verified Sharp SM83 machine code and
//! packaged as a valid DMG cartridge image (`32 KiB` `ROM-ONLY`, `64 KiB` `MBC1`,
//! `64 KiB` `MBC5`) with official Nintendo logo bytes and valid `$014D` header
//! checksums verified via [`GameBoyCartridge::from_rom`].

use sim_gameboy_apu_mbc::{
    compute_header_checksum, ApuMbcError, GameBoyCartridge, HEADER_CART_TYPE_ADDR,
    HEADER_CHECKSUM_ADDR, HEADER_RAM_SIZE_ADDR, HEADER_ROM_SIZE_ADDR, ROM_BANK_SIZE,
};
use std::collections::BTreeMap;
use std::fmt;

/// Official 48-byte DMG cartridge Nintendo logo bitmap (`$0104..=$0133`).
const DMG_NINTENDO_LOGO: [u8; 48] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
    0x00, 0x08, 0x11, 0x1F, 0x88, 0x89, 0x00, 0x0E, 0xDC, 0xCC, 0x6E, 0xE6, 0xDD, 0xDD, 0xD9, 0x99,
    0xBB, 0xBB, 0x67, 0x63, 0x6E, 0x0E, 0xEC, 0xCC, 0xDD, 0xDC, 0x99, 0x9F, 0xBB, 0xB9, 0x33, 0x3E,
];

/// Built-in clean-room Game Boy (DMG) demonstration ROMs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DemoRomKind {
    /// `ROM-ONLY` (`0x00`): 160x144 4-shade DMG test pattern + APU CH1 square chime.
    Testcard,
    /// `MBC1` (`0x01`): Joypad (`$FF00`) sprite mover + `$FF46` OAM DMA + CH1/CH4 SFX.
    SpriteMover,
    /// `MBC5` (`0x19`): `LYC`/`STAT` raster split + Window HUD + `TIMA` IRQ + multi-channel APU.
    StatRaster,
}

impl DemoRomKind {
    /// Canonical lowercase CLI slug for this demo ROM.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Testcard => "testcard",
            Self::SpriteMover => "sprite-mover",
            Self::StatRaster => "stat-raster",
        }
    }

    /// Parse a demo ROM slug (`testcard`, `sprite-mover`, `stat-raster`).
    pub fn from_slug(s: &str) -> Option<Self> {
        match s {
            "testcard" => Some(Self::Testcard),
            "sprite-mover" => Some(Self::SpriteMover),
            "stat-raster" => Some(Self::StatRaster),
            _ => None,
        }
    }

    /// Return all 3 built-in demo ROM variants in showcase order.
    pub const fn all() -> [Self; 3] {
        [Self::Testcard, Self::SpriteMover, Self::StatRaster]
    }
}

impl fmt::Display for DemoRomKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Errors raised while assembling a built-in clean-room SM83 demo ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DemoRomError {
    /// Code or data overflowed the target ROM bank.
    OutOfBounds(&'static str),
    /// Referenced an undefined SM83 label.
    MissingLabel(String),
    /// Relative `JR` branch target exceeded signed 8-bit displacement (`-128..=127`).
    BranchOutOfRange(String),
    /// Cartridge validation error from `sim-gameboy-apu-mbc`.
    Cartridge(ApuMbcError),
}

impl fmt::Display for DemoRomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds(ctx) => write!(f, "demo ROM layout out of bounds: {ctx}"),
            Self::MissingLabel(lbl) => write!(f, "missing SM83 label: {lbl}"),
            Self::BranchOutOfRange(lbl) => write!(f, "SM83 branch out of range: {lbl}"),
            Self::Cartridge(e) => write!(f, "cartridge validation error: {e}"),
        }
    }
}

impl std::error::Error for DemoRomError {}

impl From<ApuMbcError> for DemoRomError {
    fn from(value: ApuMbcError) -> Self {
        Self::Cartridge(value)
    }
}

/// Build and validate the raw DMG `.gb` ROM image for `kind`.
pub fn build_demo_rom(kind: DemoRomKind) -> Result<Vec<u8>, DemoRomError> {
    let bytes = match kind {
        DemoRomKind::Testcard => build_testcard_rom()?,
        DemoRomKind::SpriteMover => build_sprite_mover_rom()?,
        DemoRomKind::StatRaster => build_stat_raster_rom()?,
    };
    let _ = GameBoyCartridge::from_rom(&bytes)?;
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Clean-room SM83 mini-assembler
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum FixupKind {
    Abs16,
    Rel8,
}

struct Fixup {
    offset: usize,
    label: &'static str,
    kind: FixupKind,
}

struct AsmSm83 {
    rom: Vec<u8>,
    cursor: usize,
    labels: BTreeMap<&'static str, u16>,
    fixups: Vec<Fixup>,
}

impl AsmSm83 {
    fn new(rom_size: usize) -> Self {
        Self {
            rom: vec![0xFFu8; rom_size],
            cursor: 0x0150,
            labels: BTreeMap::new(),
            fixups: Vec::new(),
        }
    }

    fn org(&mut self, addr: usize) -> Result<(), DemoRomError> {
        if addr >= self.rom.len() {
            return Err(DemoRomError::OutOfBounds("origin exceeds ROM length"));
        }
        self.cursor = addr;
        Ok(())
    }

    fn pc(&self) -> u16 {
        (self.cursor & 0xFFFF) as u16
    }

    fn label(&mut self, name: &'static str) -> Result<(), DemoRomError> {
        self.labels.insert(name, self.pc());
        Ok(())
    }

    fn emit(&mut self, bytes: &[u8]) -> Result<(), DemoRomError> {
        let end = self
            .cursor
            .checked_add(bytes.len())
            .ok_or(DemoRomError::OutOfBounds("emit overflow"))?;
        if end > self.rom.len() {
            return Err(DemoRomError::OutOfBounds("ROM section overflow"));
        }
        self.rom[self.cursor..end].copy_from_slice(bytes);
        self.cursor = end;
        Ok(())
    }

    fn emit1(&mut self, op: u8) -> Result<(), DemoRomError> {
        self.emit(&[op])
    }

    fn emit2(&mut self, op: u8, imm: u8) -> Result<(), DemoRomError> {
        self.emit(&[op, imm])
    }

    fn emit3(&mut self, op: u8, word: u16) -> Result<(), DemoRomError> {
        self.emit(&[op, (word & 0xFF) as u8, (word >> 8) as u8])
    }

    fn emit_abs_ref(&mut self, op: u8, label: &'static str) -> Result<(), DemoRomError> {
        self.emit1(op)?;
        let offset = self.cursor;
        self.emit(&[0, 0])?;
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::Abs16,
        });
        Ok(())
    }

    fn emit_rel_ref(&mut self, op: u8, label: &'static str) -> Result<(), DemoRomError> {
        self.emit1(op)?;
        let offset = self.cursor;
        self.emit1(0)?;
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::Rel8,
        });
        Ok(())
    }

    // SM83 instruction helpers
    fn nop(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x00)
    }
    fn di(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xF3)
    }
    fn ei(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xFB)
    }
    fn halt(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x76)
    }
    fn reti(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xD9)
    }
    fn cpl(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x2F)
    }
    fn xor_a(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xAF)
    }
    fn and_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0xE6, v)
    }
    fn or_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0xF6, v)
    }
    fn add_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0xC6, v)
    }
    fn sub_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0xD6, v)
    }
    fn cp_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0xFE, v)
    }
    fn ld_a_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0x3E, v)
    }
    fn ld_b_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0x06, v)
    }
    fn ld_c_imm(&mut self, v: u8) -> Result<(), DemoRomError> {
        self.emit2(0x0E, v)
    }
    fn ld_bc_imm(&mut self, w: u16) -> Result<(), DemoRomError> {
        self.emit3(0x01, w)
    }
    fn ld_de_imm(&mut self, w: u16) -> Result<(), DemoRomError> {
        self.emit3(0x11, w)
    }
    fn ld_hl_imm(&mut self, w: u16) -> Result<(), DemoRomError> {
        self.emit3(0x21, w)
    }
    fn ld_sp_imm(&mut self, w: u16) -> Result<(), DemoRomError> {
        self.emit3(0x31, w)
    }
    fn ld_hl_label(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_abs_ref(0x21, label)
    }
    fn ld_a_mem(&mut self, addr: u16) -> Result<(), DemoRomError> {
        self.emit3(0xFA, addr)
    }
    fn ld_mem_a(&mut self, addr: u16) -> Result<(), DemoRomError> {
        self.emit3(0xEA, addr)
    }
    fn ldh_a8_a(&mut self, ff_offset: u8) -> Result<(), DemoRomError> {
        self.emit2(0xE0, ff_offset)
    }
    fn ldh_a_a8(&mut self, ff_offset: u8) -> Result<(), DemoRomError> {
        self.emit2(0xF0, ff_offset)
    }
    fn ld_hl_inc_a(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x22)
    }
    fn ld_a_hl_inc(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x2A)
    }
    fn ld_de_a(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x12)
    }
    fn inc_a(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x3C)
    }
    fn dec_b(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x05)
    }
    fn dec_c(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x0D)
    }
    fn inc_de(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x13)
    }
    fn dec_bc(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x0B)
    }
    fn ld_a_b(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x78)
    }
    fn or_c(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xB1)
    }
    fn add_hl_de(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0x19)
    }
    fn push_af(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xF5)
    }
    fn pop_af(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xF1)
    }
    fn push_bc(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xC5)
    }
    fn pop_bc(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xC1)
    }
    fn push_hl(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xE5)
    }
    fn pop_hl(&mut self) -> Result<(), DemoRomError> {
        self.emit1(0xE1)
    }
    fn bit_a(&mut self, bit: u8) -> Result<(), DemoRomError> {
        self.emit2(0xCB, 0x47 | ((bit & 0x07) << 3))
    }
    fn jp(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_abs_ref(0xC3, label)
    }
    fn jr(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_rel_ref(0x18, label)
    }
    fn jr_nz(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_rel_ref(0x20, label)
    }
    fn jr_z(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_rel_ref(0x28, label)
    }
    fn jr_nc(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_rel_ref(0x30, label)
    }
    fn jr_c(&mut self, label: &'static str) -> Result<(), DemoRomError> {
        self.emit_rel_ref(0x38, label)
    }

    fn finalize(
        mut self,
        title: &[u8],
        cart_type: u8,
        rom_code: u8,
        ram_code: u8,
    ) -> Result<Vec<u8>, DemoRomError> {
        for fix in self.fixups {
            let target = *self
                .labels
                .get(fix.label)
                .ok_or_else(|| DemoRomError::MissingLabel(fix.label.to_string()))?;
            match fix.kind {
                FixupKind::Abs16 => {
                    self.rom[fix.offset] = (target & 0xFF) as u8;
                    self.rom[fix.offset + 1] = (target >> 8) as u8;
                }
                FixupKind::Rel8 => {
                    let next_pc = ((fix.offset + 1) & 0xFFFF) as i32;
                    let delta = i32::from(target) - next_pc;
                    if !(-128..=127).contains(&delta) {
                        return Err(DemoRomError::BranchOutOfRange(fix.label.to_string()));
                    }
                    self.rom[fix.offset] = (delta as i8) as u8;
                }
            }
        }

        // Standard DMG header ($0104..=$014F)
        self.rom[0x0104..=0x0133].copy_from_slice(&DMG_NINTENDO_LOGO);
        for slot in &mut self.rom[0x0134..=0x0143] {
            *slot = 0x00;
        }
        let title_len = title.len().min(16);
        self.rom[0x0134..0x0134 + title_len].copy_from_slice(&title[..title_len]);

        self.rom[HEADER_CART_TYPE_ADDR] = cart_type;
        self.rom[HEADER_ROM_SIZE_ADDR] = rom_code;
        self.rom[HEADER_RAM_SIZE_ADDR] = ram_code;

        let hdr_sum = compute_header_checksum(&self.rom)?;
        self.rom[HEADER_CHECKSUM_ADDR] = hdr_sum;

        // Global 16-bit checksum ($014E..=$014F)
        self.rom[0x014E] = 0;
        self.rom[0x014F] = 0;
        let mut global_sum: u16 = 0;
        for &b in &self.rom {
            global_sum = global_sum.wrapping_add(u16::from(b));
        }
        self.rom[0x014E] = (global_sum >> 8) as u8;
        self.rom[0x014F] = (global_sum & 0xFF) as u8;

        Ok(self.rom)
    }
}

/// Helper: emit `memcpy` from `HL` -> `DE`, length `BC` (requires `BC > 0`).
fn emit_memcpy(asm: &mut AsmSm83, loop_lbl: &'static str) -> Result<(), DemoRomError> {
    asm.label(loop_lbl)?;
    asm.ld_a_hl_inc()?;
    asm.ld_de_a()?;
    asm.inc_de()?;
    asm.dec_bc()?;
    asm.ld_a_b()?;
    asm.or_c()?;
    asm.jr_nz(loop_lbl)?;
    Ok(())
}

/// Build clean-room `testcard` ROM (`ROM-ONLY`, 32 KiB).
fn build_testcard_rom() -> Result<Vec<u8>, DemoRomError> {
    let mut asm = AsmSm83::new(2 * ROM_BANK_SIZE);

    // VBlank interrupt vector ($0040)
    asm.org(0x0040)?;
    asm.jp("vblank_isr")?;

    // Cartridge entry ($0100)
    asm.org(0x0100)?;
    asm.nop()?;
    asm.jp("start")?;

    asm.org(0x0150)?;
    asm.label("start")?;
    asm.di()?;
    asm.ld_sp_imm(0xFFFE)?;

    // LCD OFF to unlock VRAM/OAM cleanly
    asm.xor_a()?;
    asm.ldh_a8_a(0x40)?;

    // Copy 6 tiles (96 bytes) into VRAM $8000
    asm.ld_hl_label("tile_data")?;
    asm.ld_de_imm(0x8000)?;
    asm.ld_bc_imm(96)?;
    emit_memcpy(&mut asm, "copy_tiles")?;

    // Copy 18 rows x 20 visible columns from testcard_map into $9800 BG map (stride 32)
    asm.ld_hl_label("testcard_map")?;
    asm.ld_de_imm(0x9800)?;
    asm.ld_b_imm(18)?;
    asm.label("row_loop")?;
    asm.ld_c_imm(20)?;
    asm.label("col_loop")?;
    asm.ld_a_hl_inc()?;
    asm.ld_de_a()?;
    asm.inc_de()?;
    asm.dec_c()?;
    asm.jr_nz("col_loop")?;
    // Advance DE by 12 to next 32-tile row
    asm.push_hl()?;
    asm.ld_hl_imm(12)?;
    asm.add_hl_de()?;
    // Move HL -> DE via D=H, E=L
    asm.emit1(0x54)?; // LD D, H
    asm.emit1(0x5D)?; // LD E, L
    asm.pop_hl()?;
    asm.dec_b()?;
    asm.jr_nz("row_loop")?;

    // Configure BGP palette and scroll
    asm.ld_a_imm(0xE4)?;
    asm.ldh_a8_a(0x47)?;
    asm.xor_a()?;
    asm.ldh_a8_a(0x42)?;
    asm.ldh_a8_a(0x43)?;
    asm.ldh_a8_a(0x80)?; // HRAM frame counter

    // Turn LCD ON (LCD + BG + $8000 unsigned tiles)
    asm.ld_a_imm(0x91)?;
    asm.ldh_a8_a(0x40)?;

    // Power APU ON and play CH1 square-wave chime
    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x26)?;
    asm.ld_a_imm(0x77)?;
    asm.ldh_a8_a(0x24)?;
    asm.ld_a_imm(0xFF)?;
    asm.ldh_a8_a(0x25)?;
    asm.ld_a_imm(0x15)?;
    asm.ldh_a8_a(0x10)?;
    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x11)?;
    asm.ld_a_imm(0xF3)?;
    asm.ldh_a8_a(0x12)?;
    asm.ld_a_imm(0x00)?;
    asm.ldh_a8_a(0x13)?;
    asm.ld_a_imm(0x87)?;
    asm.ldh_a8_a(0x14)?;

    // Enable VBlank IRQ
    asm.ld_a_imm(0x01)?;
    asm.ldh_a8_a(0xFF)?;
    asm.ei()?;

    asm.label("main_loop")?;
    asm.halt()?;
    asm.jr("main_loop")?;

    // VBlank handler: tick HRAM frame counter and re-trigger CH1 every 8 frames
    asm.label("vblank_isr")?;
    asm.push_af()?;
    asm.ldh_a_a8(0x80)?;
    asm.inc_a()?;
    asm.ldh_a8_a(0x80)?;
    asm.and_imm(0x07)?;
    asm.jr_nz("vb_done")?;
    asm.ld_a_imm(0x87)?;
    asm.ldh_a8_a(0x14)?;
    asm.label("vb_done")?;
    asm.pop_af()?;
    asm.reti()?;

    // 6 DMG 2bpp tiles (16 bytes each)
    asm.label("tile_data")?;
    let mut tiles = [0u8; 96];
    // Tile 0: solid shade 0 (all 0)
    // Tile 1: solid shade 1 (lo=0xFF, hi=0x00)
    for row in 0..8 {
        tiles[16 + row * 2] = 0xFF;
    }
    // Tile 2: solid shade 2 (lo=0x00, hi=0xFF)
    for row in 0..8 {
        tiles[32 + row * 2 + 1] = 0xFF;
    }
    // Tile 3: solid shade 3 (lo=0xFF, hi=0xFF)
    for row in 0..8 {
        tiles[48 + row * 2] = 0xFF;
        tiles[48 + row * 2 + 1] = 0xFF;
    }
    // Tile 4: checkerboard (alternating shade 0 and shade 3)
    for row in 0..8 {
        let pat = if (row & 1) == 0 { 0xAA } else { 0x55 };
        tiles[64 + row * 2] = pat;
        tiles[64 + row * 2 + 1] = pat;
    }
    // Tile 5: crisp framed reticle tile
    for row in 0..8 {
        let (lo, hi) = if row == 0 || row == 7 {
            (0xFF, 0xFF)
        } else if row == 3 || row == 4 {
            (0x99, 0xFF)
        } else {
            (0x81, 0x99)
        };
        tiles[80 + row * 2] = lo;
        tiles[80 + row * 2 + 1] = hi;
    }
    asm.emit(&tiles)?;

    // 20x18 visible testcard map: outer border tile 4, 4 shade quadrants, center reticle tile 5
    asm.label("testcard_map")?;
    let mut map = [0u8; 20 * 18];
    for y in 0..18usize {
        for x in 0..20usize {
            let tile = if x == 0 || x == 19 || y == 0 || y == 17 {
                4
            } else if (x == 9 || x == 10) && (y == 8 || y == 9) {
                5
            } else if y < 9 {
                if x < 10 {
                    1
                } else {
                    2
                }
            } else if x < 10 {
                3
            } else {
                0
            };
            map[y * 20 + x] = tile;
        }
    }
    asm.emit(&map)?;

    asm.finalize(b"PLAYGB-TESTCARD", 0x00, 0x00, 0x00)
}

/// Build clean-room `sprite-mover` ROM (`MBC1`, 64 KiB = 4 banks).
fn build_sprite_mover_rom() -> Result<Vec<u8>, DemoRomError> {
    let mut asm = AsmSm83::new(4 * ROM_BANK_SIZE);

    asm.org(0x0040)?;
    asm.jp("vblank_isr")?;

    asm.org(0x0100)?;
    asm.nop()?;
    asm.jp("start")?;

    asm.org(0x0150)?;
    asm.label("start")?;
    asm.di()?;
    asm.ld_sp_imm(0xFFFE)?;

    // Select MBC1 ROM Bank 1 at $4000..=$7FFF
    asm.ld_a_imm(0x01)?;
    asm.ld_mem_a(0x2000)?;

    // LCD OFF
    asm.xor_a()?;
    asm.ldh_a8_a(0x40)?;

    // Copy 3 tiles (48 bytes) from Bank 1 ($4000) into VRAM $8000
    asm.ld_hl_imm(0x4000)?;
    asm.ld_de_imm(0x8000)?;
    asm.ld_bc_imm(48)?;
    emit_memcpy(&mut asm, "copy_spr_tiles")?;

    // Fill $9800..=$9BFF (1024 bytes = 256 * 4) with BG grid tile 1
    asm.ld_hl_imm(0x9800)?;
    asm.ld_b_imm(0)?; // 256 iterations
    asm.ld_a_imm(1)?;
    asm.label("fill_bg")?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.dec_b()?;
    asm.jr_nz("fill_bg")?;

    // Clear shadow OAM ($C000..=$C09F)
    asm.ld_hl_imm(0xC000)?;
    asm.ld_b_imm(160)?;
    asm.xor_a()?;
    asm.label("clear_oam")?;
    asm.ld_hl_inc_a()?;
    asm.dec_b()?;
    asm.jr_nz("clear_oam")?;

    // Initial sprite position in HRAM: X=76 ($FF80), Y=68 ($FF81)
    asm.ld_a_imm(76)?;
    asm.ldh_a8_a(0x80)?;
    asm.ld_a_imm(68)?;
    asm.ldh_a8_a(0x81)?;

    // Write Sprite 0 to shadow OAM ($C000) and run $FF46 DMA
    asm.ld_a_imm(68 + 16)?;
    asm.ld_mem_a(0xC000)?;
    asm.ld_a_imm(76 + 8)?;
    asm.ld_mem_a(0xC001)?;
    asm.ld_a_imm(2)?;
    asm.ld_mem_a(0xC002)?;
    asm.xor_a()?;
    asm.ld_mem_a(0xC003)?;
    asm.ld_a_imm(0xC0)?;
    asm.ldh_a8_a(0x46)?;

    // Palettes & LCD ON (LCD + BG + OBJ + $8000 tiles)
    asm.ld_a_imm(0xE4)?;
    asm.ldh_a8_a(0x47)?;
    asm.ldh_a8_a(0x48)?;
    asm.ld_a_imm(0x93)?;
    asm.ldh_a8_a(0x40)?;

    // Power APU ON
    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x26)?;
    asm.ld_a_imm(0x77)?;
    asm.ldh_a8_a(0x24)?;
    asm.ld_a_imm(0xFF)?;
    asm.ldh_a8_a(0x25)?;

    // Enable VBlank IRQ
    asm.ld_a_imm(0x01)?;
    asm.ldh_a8_a(0xFF)?;
    asm.ei()?;

    asm.label("idle")?;
    asm.halt()?;
    asm.jr("idle")?;

    // VBlank ISR: poll $FF00 D-pad & A/B buttons, update Sprite 0, run $FF46 OAM DMA
    asm.label("vblank_isr")?;
    asm.push_af()?;
    asm.push_bc()?;

    // Select D-pad (P14 = 0, write 0x20 to $FF00)
    asm.ld_a_imm(0x20)?;
    asm.ldh_a8_a(0x00)?;
    asm.ldh_a_a8(0x00)?;
    asm.cpl()?;
    asm.and_imm(0x0F)?;
    asm.emit1(0x47)?; // LD B, A (B = active-high D-pad bits: 0=R,1=L,2=U,3=D)

    // Right (bit 0)
    asm.bit_a(0)?;
    asm.jr_z("chk_left")?;
    asm.ldh_a_a8(0x80)?;
    asm.cp_imm(150)?;
    asm.jr_nc("chk_left")?;
    asm.add_imm(2)?;
    asm.ldh_a8_a(0x80)?;

    asm.label("chk_left")?;
    asm.ld_a_b()?;
    asm.bit_a(1)?;
    asm.jr_z("chk_up")?;
    asm.ldh_a_a8(0x80)?;
    asm.cp_imm(2)?;
    asm.jr_c("chk_up")?;
    asm.sub_imm(2)?;
    asm.ldh_a8_a(0x80)?;

    asm.label("chk_up")?;
    asm.ld_a_b()?;
    asm.bit_a(2)?;
    asm.jr_z("chk_down")?;
    asm.ldh_a_a8(0x81)?;
    asm.cp_imm(2)?;
    asm.jr_c("chk_down")?;
    asm.sub_imm(2)?;
    asm.ldh_a8_a(0x81)?;

    asm.label("chk_down")?;
    asm.ld_a_b()?;
    asm.bit_a(3)?;
    asm.jr_z("update_oam")?;
    asm.ldh_a_a8(0x81)?;
    asm.cp_imm(134)?;
    asm.jr_nc("update_oam")?;
    asm.add_imm(2)?;
    asm.ldh_a8_a(0x81)?;

    asm.label("update_oam")?;
    asm.ldh_a_a8(0x81)?;
    asm.add_imm(16)?;
    asm.ld_mem_a(0xC000)?;
    asm.ldh_a_a8(0x80)?;
    asm.add_imm(8)?;
    asm.ld_mem_a(0xC001)?;
    asm.ld_a_imm(0xC0)?;
    asm.ldh_a8_a(0x46)?;

    // Select Buttons (P15 = 0, write 0x10 to $FF00)
    asm.ld_a_imm(0x10)?;
    asm.ldh_a8_a(0x00)?;
    asm.ldh_a_a8(0x00)?;
    asm.cpl()?;
    asm.and_imm(0x0F)?;
    asm.emit1(0x47)?; // LD B, A (0=A, 1=B, 2=Sel, 3=Start)

    // A button -> CH1 pulse SFX (reads pitch byte from MBC1 Bank 2 $4000!)
    asm.bit_a(0)?;
    asm.jr_z("chk_b")?;
    asm.ld_a_imm(0x02)?;
    asm.ld_mem_a(0x2000)?;
    asm.ld_a_mem(0x4000)?;
    asm.ldh_a8_a(0x13)?;
    asm.ld_a_imm(0x01)?;
    asm.ld_mem_a(0x2000)?;
    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x11)?;
    asm.ld_a_imm(0xF3)?;
    asm.ldh_a8_a(0x12)?;
    asm.ld_a_imm(0x86)?;
    asm.ldh_a8_a(0x14)?;

    asm.label("chk_b")?;
    asm.ld_a_b()?;
    asm.bit_a(1)?;
    asm.jr_z("isr_done")?;
    asm.ld_a_imm(0x10)?;
    asm.ldh_a8_a(0x20)?;
    asm.ld_a_imm(0xF2)?;
    asm.ldh_a8_a(0x21)?;
    asm.ld_a_imm(0x32)?;
    asm.ldh_a8_a(0x22)?;
    asm.ld_a_imm(0xC0)?;
    asm.ldh_a8_a(0x23)?;

    asm.label("isr_done")?;
    asm.pop_bc()?;
    asm.pop_af()?;
    asm.reti()?;

    // Bank 1 ($4000): 3 tiles (48 bytes)
    asm.org(ROM_BANK_SIZE)?;
    let mut bank1_tiles = [0u8; 48];
    // Tile 1: subtle BG grid (dot in top-left corner)
    bank1_tiles[16] = 0x80;
    // Tile 2: bold 8x8 sprite block with inner shade 2 and outer border shade 3
    for row in 0..8 {
        if row == 0 || row == 7 {
            bank1_tiles[32 + row * 2] = 0xFF;
            bank1_tiles[32 + row * 2 + 1] = 0xFF;
        } else {
            bank1_tiles[32 + row * 2] = 0x81;
            bank1_tiles[32 + row * 2 + 1] = 0xFF;
        }
    }
    asm.emit(&bank1_tiles)?;

    // Bank 2 ($8000 file offset -> $4000 mapped): CH1 pitch byte for A button
    asm.org(2 * ROM_BANK_SIZE)?;
    asm.emit(&[0x55])?;

    asm.finalize(b"PLAYGB-SPRITEMV", 0x01, 0x01, 0x00)
}

/// Build clean-room `stat-raster` ROM (`MBC5`, 64 KiB = 4 banks).
fn build_stat_raster_rom() -> Result<Vec<u8>, DemoRomError> {
    let mut asm = AsmSm83::new(4 * ROM_BANK_SIZE);

    asm.org(0x0040)?;
    asm.jp("vblank_isr")?;

    asm.org(0x0048)?;
    asm.jp("stat_isr")?;

    asm.org(0x0050)?;
    asm.jp("timer_isr")?;

    asm.org(0x0100)?;
    asm.nop()?;
    asm.jp("start")?;

    asm.org(0x0150)?;
    asm.label("start")?;
    asm.di()?;
    asm.ld_sp_imm(0xFFFE)?;

    // Select MBC5 ROM Bank 2 ($2000 = 2, $3000 = 0)
    asm.xor_a()?;
    asm.ld_mem_a(0x3000)?;
    asm.ld_a_imm(0x02)?;
    asm.ld_mem_a(0x2000)?;

    // LCD OFF
    asm.xor_a()?;
    asm.ldh_a8_a(0x40)?;

    // Copy 4 tiles (64 bytes) from Bank 2 ($4000) into VRAM $8000
    asm.ld_hl_imm(0x4000)?;
    asm.ld_de_imm(0x8000)?;
    asm.ld_bc_imm(64)?;
    emit_memcpy(&mut asm, "copy_raster_tiles")?;

    // Fill visible BG map $9800 (18 rows x 32 cols, 8x4 unrolled per row) with alternating tile 1 / tile 2
    asm.ld_hl_imm(0x9800)?;
    asm.ld_b_imm(18)?;
    asm.label("bg_row")?;
    asm.ld_a_b()?;
    asm.and_imm(0x01)?;
    asm.add_imm(1)?;
    asm.ld_c_imm(8)?;
    asm.label("bg_col")?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.dec_c()?;
    asm.jr_nz("bg_col")?;
    asm.dec_b()?;
    asm.jr_nz("bg_row")?;

    // Fill visible Window map $9C00 (4 rows x 32 cols = 128 bytes = 32 x 4) with tile 3 (HUD stripe)
    asm.ld_hl_imm(0x9C00)?;
    asm.ld_b_imm(32)?;
    asm.ld_a_imm(3)?;
    asm.label("fill_win")?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.ld_hl_inc_a()?;
    asm.dec_b()?;
    asm.jr_nz("fill_win")?;

    // Configure Window (WY=112, WX=7) & initial LYC=64 / STAT LYC=LY IRQ
    asm.ld_a_imm(112)?;
    asm.ldh_a8_a(0x4A)?;
    asm.ld_a_imm(7)?;
    asm.ldh_a8_a(0x4B)?;
    asm.ld_a_imm(64)?;
    asm.ldh_a8_a(0x45)?;
    asm.ld_a_imm(0x40)?;
    asm.ldh_a8_a(0x41)?;

    // Palette & HRAM counters
    asm.ld_a_imm(0xE4)?;
    asm.ldh_a8_a(0x47)?;
    asm.xor_a()?;
    asm.ldh_a8_a(0x80)?; // frame counter
    asm.ldh_a8_a(0x81)?; // timer tick counter

    // Power APU ON & load 16-byte Wave RAM from Bank 2 ($4040)
    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x26)?;
    asm.ld_a_imm(0x77)?;
    asm.ldh_a8_a(0x24)?;
    asm.ld_a_imm(0xFF)?;
    asm.ldh_a8_a(0x25)?;

    asm.ld_hl_imm(0x4040)?;
    asm.ld_de_imm(0xFF30)?;
    asm.ld_bc_imm(16)?;
    emit_memcpy(&mut asm, "copy_wave")?;

    // Start CH1 + CH2 + CH3 + CH4
    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x11)?;
    asm.ld_a_imm(0xF1)?;
    asm.ldh_a8_a(0x12)?;
    asm.ld_a_imm(0x40)?;
    asm.ldh_a8_a(0x13)?;
    asm.ld_a_imm(0x86)?;
    asm.ldh_a8_a(0x14)?;

    asm.ld_a_imm(0x40)?;
    asm.ldh_a8_a(0x16)?;
    asm.ld_a_imm(0xF2)?;
    asm.ldh_a8_a(0x17)?;
    asm.ld_a_imm(0x20)?;
    asm.ldh_a8_a(0x18)?;
    asm.ld_a_imm(0x87)?;
    asm.ldh_a8_a(0x19)?;

    asm.ld_a_imm(0x80)?;
    asm.ldh_a8_a(0x1A)?;
    asm.ld_a_imm(0x20)?;
    asm.ldh_a8_a(0x1C)?;
    asm.ld_a_imm(0x00)?;
    asm.ldh_a8_a(0x1D)?;
    asm.ld_a_imm(0x86)?;
    asm.ldh_a8_a(0x1E)?;

    // Configure TIMA/TMA/TAC (262 kHz fast timer -> regular Timer IRQs)
    asm.ld_a_imm(0xE0)?;
    asm.ldh_a8_a(0x06)?;
    asm.ldh_a8_a(0x05)?;
    asm.ld_a_imm(0x05)?;
    asm.ldh_a8_a(0x07)?;

    // LCD ON (LCD + WinMap $9C00 + WinOn + TileData $8000 + BGOn)
    asm.ld_a_imm(0xE1)?;
    asm.ldh_a8_a(0x40)?;

    // Enable VBlank + STAT + Timer IRQs (IE = 0x07)
    asm.ld_a_imm(0x07)?;
    asm.ldh_a8_a(0xFF)?;
    asm.ei()?;

    asm.label("main")?;
    asm.halt()?;
    asm.jr("main")?;

    // VBlank ISR: update frame scroll and reset LYC=64
    asm.label("vblank_isr")?;
    asm.push_af()?;
    asm.ldh_a_a8(0x80)?;
    asm.inc_a()?;
    asm.ldh_a8_a(0x80)?;
    asm.ldh_a8_a(0x43)?; // SCX = frame_counter
    asm.ld_a_imm(0xE4)?;
    asm.ldh_a8_a(0x47)?;
    asm.ld_a_imm(64)?;
    asm.ldh_a8_a(0x45)?;
    asm.pop_af()?;
    asm.reti()?;

    // STAT LYC=LY raster split ISR: flip palette & SCX at LY=64, restore at LY=112
    asm.label("stat_isr")?;
    asm.push_af()?;
    asm.ldh_a_a8(0x44)?;
    asm.cp_imm(80)?;
    asm.jr_nc("stat_lower")?;
    asm.ld_a_imm(0x1B)?;
    asm.ldh_a8_a(0x47)?;
    asm.ldh_a_a8(0x80)?;
    asm.cpl()?;
    asm.ldh_a8_a(0x43)?;
    asm.ld_a_imm(112)?;
    asm.ldh_a8_a(0x45)?;
    asm.jr("stat_done")?;
    asm.label("stat_lower")?;
    asm.ld_a_imm(0xE4)?;
    asm.ldh_a8_a(0x47)?;
    asm.xor_a()?;
    asm.ldh_a8_a(0x43)?;
    asm.ld_a_imm(64)?;
    asm.ldh_a8_a(0x45)?;
    asm.label("stat_done")?;
    asm.pop_af()?;
    asm.reti()?;

    // Timer ISR: modulate CH2 frequency from timer tick counter
    asm.label("timer_isr")?;
    asm.push_af()?;
    asm.ldh_a_a8(0x81)?;
    asm.inc_a()?;
    asm.ldh_a8_a(0x81)?;
    asm.and_imm(0x3F)?;
    asm.or_imm(0x20)?;
    asm.ldh_a8_a(0x18)?;
    asm.pop_af()?;
    asm.reti()?;

    // Bank 2 ($8000 file offset -> $4000 mapped): 4 tiles (64 bytes) + 16-byte Wave RAM
    asm.org(2 * ROM_BANK_SIZE)?;
    let mut bank2_tiles = [0u8; 64];
    // Tile 1: diagonal raster stripe
    for row in 0..8 {
        let pat = 0xCCu8.rotate_right(row as u32);
        bank2_tiles[16 + row * 2] = pat;
        bank2_tiles[16 + row * 2 + 1] = pat;
    }
    // Tile 2: shade 2 horizontal bars
    for row in 0..8 {
        let val = if (row & 1) == 0 { 0xFF } else { 0x00 };
        bank2_tiles[32 + row * 2 + 1] = val;
    }
    // Tile 3: Window HUD chevron pattern
    for row in 0..8 {
        bank2_tiles[48 + row * 2] = if row == 0 || row == 7 { 0xFF } else { 0x55 };
        bank2_tiles[48 + row * 2 + 1] = if row == 0 || row == 7 { 0xFF } else { 0xAA };
    }
    asm.emit(&bank2_tiles)?;

    // Wave RAM at $4040 (triangle wave)
    asm.emit(&[
        0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ])?;

    asm.finalize(b"PLAYGB-STATRAST", 0x19, 0x01, 0x00)
}
