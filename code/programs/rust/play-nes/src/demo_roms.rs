//! Clean-room built-in NES demo ROMs (`testcard`, `sprite-mover`, `mmc3-scanline`).
//!
//! Each ROM is assembled in memory from verified 6502 machine code and packaged
//! as a valid iNES (`NES\x1a`) image via [`sim_nes_apu_mappers::build_ines_rom`].
//! All three ROMs exercise real Ricoh 2C02 PPU rendering, `$4014` OAM DMA,
//! `$4016` joypad polling, Ricoh 2A03 APU audio synthesis, and their respective
//! cartridge mapper (`NROM` 0, `MMC1` 1, `MMC3` 4).

use sim_nes_apu_mappers::{
    build_ines_rom, NesApuMapperError, CHR_ROM_BANK_SIZE, PRG_ROM_BANK_SIZE,
};
use sim_nes_ppu::MirroringMode;
use std::collections::BTreeMap;
use std::fmt;

/// Built-in clean-room NES demonstration ROMs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DemoRomKind {
    /// Mapper 0 (`NROM`): PPU test card, Sprite 0 hit, `$4016` scroll, Pulse/Triangle chiptune.
    Testcard,
    /// Mapper 1 (`MMC1`): joypad-driven Sprite 0 mover, OAM DMA, Pulse/Noise SFX, CHR banking.
    SpriteMover,
    /// Mapper 4 (`MMC3`): PRG/CHR banking, A12 scanline IRQ mid-screen split scroll, audio tone.
    Mmc3Scanline,
}

impl DemoRomKind {
    /// Canonical lowercase CLI slug for this demo ROM.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Testcard => "testcard",
            Self::SpriteMover => "sprite-mover",
            Self::Mmc3Scanline => "mmc3-scanline",
        }
    }

    /// Parse a demo ROM slug (`testcard`, `sprite-mover`, `mmc3-scanline`).
    pub fn from_slug(s: &str) -> Option<Self> {
        match s {
            "testcard" => Some(Self::Testcard),
            "sprite-mover" => Some(Self::SpriteMover),
            "mmc3-scanline" => Some(Self::Mmc3Scanline),
            _ => None,
        }
    }

    /// Expected iNES mapper number (`0`, `1`, or `4`).
    pub const fn mapper_id(self) -> u16 {
        match self {
            Self::Testcard => 0,
            Self::SpriteMover => 1,
            Self::Mmc3Scanline => 4,
        }
    }
}

impl fmt::Display for DemoRomKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Errors that can occur while assembling a built-in demo ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DemoRomError {
    /// Program or data overflowed the target PRG-ROM bank.
    OutOfBounds(&'static str),
    /// Referenced an undefined 6502 label.
    MissingLabel(String),
    /// Relative branch target exceeded signed 8-bit displacement (`-128..=127`).
    BranchOutOfRange(String),
    /// Underlying `build_ines_rom` validation failed.
    Ines(NesApuMapperError),
}

impl fmt::Display for DemoRomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds(ctx) => write!(f, "demo ROM layout out of bounds: {ctx}"),
            Self::MissingLabel(lbl) => write!(f, "missing 6502 label: {lbl}"),
            Self::BranchOutOfRange(lbl) => write!(f, "6502 branch out of range: {lbl}"),
            Self::Ines(e) => write!(f, "iNES builder error: {e}"),
        }
    }
}

impl std::error::Error for DemoRomError {}

impl From<NesApuMapperError> for DemoRomError {
    fn from(value: NesApuMapperError) -> Self {
        Self::Ines(value)
    }
}

/// Build the complete iNES (`NES\x1a`) byte image for `kind`.
pub fn build_demo_rom(kind: DemoRomKind) -> Result<Vec<u8>, DemoRomError> {
    match kind {
        DemoRomKind::Testcard => build_testcard_nrom(),
        DemoRomKind::SpriteMover => build_sprite_mover_mmc1(),
        DemoRomKind::Mmc3Scanline => build_mmc3_scanline(),
    }
}

// ---------------------------------------------------------------------------
// Clean-room 6502 mini-assembler
// ---------------------------------------------------------------------------

struct Fixup {
    offset: usize,
    label: &'static str,
    kind: FixupKind,
}

#[derive(Clone, Copy)]
enum FixupKind {
    Abs16,
    Rel8,
}

struct Asm6502 {
    base_addr: u16,
    code: Vec<u8>,
    labels: BTreeMap<&'static str, u16>,
    fixups: Vec<Fixup>,
}

impl Asm6502 {
    fn new(base_addr: u16) -> Self {
        Self {
            base_addr,
            code: Vec::with_capacity(1024),
            labels: BTreeMap::new(),
            fixups: Vec::new(),
        }
    }

    fn pc(&self) -> Result<u16, DemoRomError> {
        let off = u16::try_from(self.code.len())
            .map_err(|_| DemoRomError::OutOfBounds("6502 PC overflow"))?;
        self.base_addr
            .checked_add(off)
            .ok_or(DemoRomError::OutOfBounds("6502 address wrap"))
    }

    fn label(&mut self, name: &'static str) -> Result<(), DemoRomError> {
        let addr = self.pc()?;
        self.labels.insert(name, addr);
        Ok(())
    }

    fn emit(&mut self, bytes: &[u8]) {
        self.code.extend_from_slice(bytes);
    }

    fn emit1(&mut self, op: u8) {
        self.code.push(op);
    }

    fn emit2(&mut self, op: u8, imm: u8) {
        self.code.push(op);
        self.code.push(imm);
    }

    fn emit3(&mut self, op: u8, addr: u16) {
        let lo = (addr & 0xFF) as u8;
        let hi = (addr >> 8) as u8;
        self.code.extend_from_slice(&[op, lo, hi]);
    }

    fn lda_imm(&mut self, v: u8) {
        self.emit2(0xA9, v);
    }
    fn ldx_imm(&mut self, v: u8) {
        self.emit2(0xA2, v);
    }
    fn ldy_imm(&mut self, v: u8) {
        self.emit2(0xA0, v);
    }
    fn lda_zp(&mut self, zp: u8) {
        self.emit2(0xA5, zp);
    }
    fn sta_zp(&mut self, zp: u8) {
        self.emit2(0x85, zp);
    }
    fn inc_zp(&mut self, zp: u8) {
        self.emit2(0xE6, zp);
    }
    fn dec_zp(&mut self, zp: u8) {
        self.emit2(0xC6, zp);
    }
    fn lda_abs(&mut self, addr: u16) {
        self.emit3(0xAD, addr);
    }
    fn sta_abs(&mut self, addr: u16) {
        self.emit3(0x8D, addr);
    }
    fn sta_abx(&mut self, addr: u16) {
        self.emit3(0x9D, addr);
    }
    fn inc_abs(&mut self, addr: u16) {
        self.emit3(0xEE, addr);
    }
    fn dec_abs(&mut self, addr: u16) {
        self.emit3(0xCE, addr);
    }
    fn and_imm(&mut self, v: u8) {
        self.emit2(0x29, v);
    }
    fn ora_imm(&mut self, v: u8) {
        self.emit2(0x09, v);
    }
    fn eor_imm(&mut self, v: u8) {
        self.emit2(0x49, v);
    }
    fn cmp_imm(&mut self, v: u8) {
        self.emit2(0xC9, v);
    }
    fn cpx_imm(&mut self, v: u8) {
        self.emit2(0xE0, v);
    }
    fn cpy_imm(&mut self, v: u8) {
        self.emit2(0xC0, v);
    }
    fn adc_imm(&mut self, v: u8) {
        self.emit2(0x69, v);
    }
    fn lsr_a(&mut self) {
        self.emit1(0x4A);
    }
    fn ror_zp(&mut self, zp: u8) {
        self.emit2(0x66, zp);
    }
    fn clc(&mut self) {
        self.emit1(0x18);
    }
    fn sei(&mut self) {
        self.emit1(0x78);
    }
    fn cli(&mut self) {
        self.emit1(0x58);
    }
    fn cld(&mut self) {
        self.emit1(0xD8);
    }
    fn txs(&mut self) {
        self.emit1(0x9A);
    }
    fn tax(&mut self) {
        self.emit1(0xAA);
    }
    fn txa(&mut self) {
        self.emit1(0x8A);
    }
    fn pha(&mut self) {
        self.emit1(0x48);
    }
    fn pla(&mut self) {
        self.emit1(0x68);
    }
    fn inx(&mut self) {
        self.emit1(0xE8);
    }
    fn dex(&mut self) {
        self.emit1(0xCA);
    }
    fn iny(&mut self) {
        self.emit1(0xC8);
    }
    fn rti(&mut self) {
        self.emit1(0x40);
    }
    fn rts(&mut self) {
        self.emit1(0x60);
    }

    fn jmp_label(&mut self, label: &'static str) {
        self.emit1(0x4C);
        let offset = self.code.len();
        self.emit(&[0x00, 0x00]);
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::Abs16,
        });
    }

    fn jsr_label(&mut self, label: &'static str) {
        self.emit1(0x20);
        let offset = self.code.len();
        self.emit(&[0x00, 0x00]);
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::Abs16,
        });
    }

    fn branch(&mut self, op: u8, label: &'static str) {
        self.emit1(op);
        let offset = self.code.len();
        self.emit1(0x00);
        self.fixups.push(Fixup {
            offset,
            label,
            kind: FixupKind::Rel8,
        });
    }

    fn bne(&mut self, label: &'static str) {
        self.branch(0xD0, label);
    }
    fn beq(&mut self, label: &'static str) {
        self.branch(0xF0, label);
    }
    fn bpl(&mut self, label: &'static str) {
        self.branch(0x10, label);
    }

    fn finish(mut self) -> Result<(Vec<u8>, BTreeMap<&'static str, u16>), DemoRomError> {
        for fix in &self.fixups {
            let target = *self
                .labels
                .get(fix.label)
                .ok_or_else(|| DemoRomError::MissingLabel(fix.label.to_string()))?;
            match fix.kind {
                FixupKind::Abs16 => {
                    self.code[fix.offset] = (target & 0xFF) as u8;
                    self.code[fix.offset + 1] = (target >> 8) as u8;
                }
                FixupKind::Rel8 => {
                    let origin = self
                        .base_addr
                        .checked_add((fix.offset + 1) as u16)
                        .ok_or(DemoRomError::OutOfBounds("branch origin"))?;
                    let delta = (target as i32) - (origin as i32);
                    if !(-128..=127).contains(&delta) {
                        return Err(DemoRomError::BranchOutOfRange(fix.label.to_string()));
                    }
                    self.code[fix.offset] = (delta as i8) as u8;
                }
            }
        }
        Ok((self.code, self.labels))
    }
}

fn write_tile(chr: &mut [u8], tile_idx: usize, plane0: [u8; 8], plane1: [u8; 8]) {
    let base = tile_idx * 16;
    if base + 16 <= chr.len() {
        chr[base..base + 8].copy_from_slice(&plane0);
        chr[base + 8..base + 16].copy_from_slice(&plane1);
    }
}

fn build_demo_chr_bank() -> Vec<u8> {
    let mut chr = vec![0u8; CHR_ROM_BANK_SIZE];
    // Tile 0: empty backdrop
    // Tile 1: solid bright block (color index 3)
    write_tile(&mut chr, 1, [0xFF; 8], [0xFF; 8]);
    // Tile 2: checkerboard (alternating color 1 / color 2)
    write_tile(
        &mut chr,
        2,
        [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55],
        [0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA],
    );
    // Tile 3: horizontal scanline stripe
    write_tile(
        &mut chr,
        3,
        [0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00],
        [0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF],
    );
    // Tile 4: Sprite 0 diamond/ship glyph (opaque center)
    write_tile(
        &mut chr,
        4,
        [0x18, 0x3C, 0x7E, 0xFF, 0xFF, 0x7E, 0x3C, 0x18],
        [0x00, 0x18, 0x3C, 0x7E, 0x7E, 0x3C, 0x18, 0x00],
    );
    // Tile 5: Crosshair / target glyph
    write_tile(
        &mut chr,
        5,
        [0x18, 0x18, 0xFF, 0xFF, 0xFF, 0xFF, 0x18, 0x18],
        [0x3C, 0x24, 0x24, 0xE7, 0xE7, 0x24, 0x24, 0x3C],
    );
    // Mirror tiles 0..=5 into pattern table $1000..=$1FFF as well (tiles 256..=261)
    for t in 0..6usize {
        let src = t * 16;
        let dst = 0x1000 + src;
        let mut p0 = [0u8; 8];
        let mut p1 = [0u8; 8];
        p0.copy_from_slice(&chr[src..src + 8]);
        p1.copy_from_slice(&chr[src + 8..src + 16]);
        if dst + 16 <= chr.len() {
            chr[dst..dst + 8].copy_from_slice(&p0);
            chr[dst + 8..dst + 16].copy_from_slice(&p1);
        }
    }
    chr
}

fn patch_bank_bytes(
    prg: &mut [u8],
    bank_offset: usize,
    code: &[u8],
    reset_addr: u16,
    nmi_addr: u16,
    irq_addr: u16,
) -> Result<(), DemoRomError> {
    if bank_offset + code.len() > prg.len() || bank_offset + 0x4000 > prg.len() {
        return Err(DemoRomError::OutOfBounds("PRG bank slice"));
    }
    prg[bank_offset..bank_offset + code.len()].copy_from_slice(code);
    // Vectors sit at the top of the 16 KiB window mapped to $C000..$FFFF
    let vec_base = bank_offset + 0x3FFA;
    prg[vec_base] = (nmi_addr & 0xFF) as u8;
    prg[vec_base + 1] = (nmi_addr >> 8) as u8;
    prg[vec_base + 2] = (reset_addr & 0xFF) as u8;
    prg[vec_base + 3] = (reset_addr >> 8) as u8;
    prg[vec_base + 4] = (irq_addr & 0xFF) as u8;
    prg[vec_base + 5] = (irq_addr >> 8) as u8;
    Ok(())
}

fn emit_joypad_read_into_zp1(a: &mut Asm6502) -> Result<(), DemoRomError> {
    // Strobe $4016 (1 then 0), then read 8 bits into zero-page $01.
    // Bits are shifted into $01 from bit 7 down using LSR A; ROR $01 so after
    // 8 reads: bit0=A, bit1=B, bit2=Sel, bit3=Start, bit4=U, bit5=D, bit6=L, bit7=R.
    a.lda_imm(0x01);
    a.sta_abs(0x4016);
    a.lda_imm(0x00);
    a.sta_abs(0x4016);
    a.sta_zp(0x01);
    a.ldx_imm(0x08);
    a.label("joy_loop")?;
    a.lda_abs(0x4016);
    a.lsr_a();
    a.ror_zp(0x01);
    a.dex();
    a.bne("joy_loop");
    Ok(())
}

// Emit 32 palette bytes directly via immediate loads (clean, relocatable, no table fixup needed)
fn emit_inline_palette(a: &mut Asm6502, palette: &[u8; 32]) {
    a.lda_abs(0x2002);
    a.lda_imm(0x3F);
    a.sta_abs(0x2006);
    a.lda_imm(0x00);
    a.sta_abs(0x2006);
    for &c in palette {
        a.lda_imm(c);
        a.sta_abs(0x2007);
    }
}

fn build_testcard_nrom() -> Result<Vec<u8>, DemoRomError> {
    // 16 KiB PRG mapped at $C000..=$FFFF (and mirrored at $8000..=$BFFF)
    let mut a = Asm6502::new(0xC000);

    a.label("reset")?;
    a.sei();
    a.cld();
    a.lda_imm(0x40);
    a.sta_abs(0x4017); // inhibit APU frame IRQ
    a.ldx_imm(0xFF);
    a.txs();
    a.lda_imm(0x00);
    a.sta_abs(0x2000);
    a.sta_abs(0x2001);
    a.sta_zp(0x00); // frame counter
    a.sta_zp(0x01); // joypad
    a.sta_zp(0x02); // scroll_x
    a.sta_zp(0x03); // scroll_y

    // Clear shadow OAM ($0200..=$02FF) with $FF
    a.ldx_imm(0x00);
    a.lda_imm(0xFF);
    a.label("clr_oam")?;
    a.sta_abx(0x0200);
    a.inx();
    a.bne("clr_oam");

    // Populate palette ($3F00..=$3F1F)
    let palette: [u8; 32] = [
        0x0F, 0x00, 0x10, 0x30, // BG0: black, dark gray, light gray, white
        0x0F, 0x16, 0x27, 0x37, // BG1: black, red, orange, cream
        0x0F, 0x1A, 0x2A, 0x3A, // BG2: black, green, bright green, pale green
        0x0F, 0x12, 0x21, 0x31, // BG3: black, blue, cyan, ice
        0x0F, 0x16, 0x28, 0x30, // SP0: black, red, yellow, white
        0x0F, 0x12, 0x21, 0x30, // SP1
        0x0F, 0x1A, 0x2A, 0x30, // SP2
        0x0F, 0x14, 0x24, 0x30, // SP3
    ];
    emit_inline_palette(&mut a, &palette);

    // Fill Nametable 0 ($2000..=$23BF, 960 bytes = 30 rows x 32 cols) with test card tiles
    // Rows 0..=3: solid border (tile 1)
    // Rows 4..=11: test pattern (tile 1 on cols 4..=15 so Sprite 0 at x=40,y=40 hits opaque BG!)
    // Rows 12..=23: checkerboard (tile 2) + stripes (tile 3)
    // Rows 24..=29: solid bars (tile 1)
    a.lda_abs(0x2002);
    a.lda_imm(0x20);
    a.sta_abs(0x2006);
    a.lda_imm(0x00);
    a.sta_abs(0x2006);

    // Write 30 rows via Y=0..30, X=0..32
    a.ldy_imm(0x00);
    a.label("nt_row")?;
    a.ldx_imm(0x00);
    a.label("nt_col")?;
    a.cpy_imm(0x08);
    a.bne("nt_check_mid");
    a.lda_imm(0x01); // solid opaque row 8
    a.jmp_label("nt_write_tile");
    a.label("nt_check_mid")?;
    a.cpy_imm(0x05); // row 5 (y=40..47): fill solid tile 1 across row for guaranteed Sprite 0 hit
    a.bne("nt_check_band2");
    a.lda_imm(0x01);
    a.jmp_label("nt_write_tile");
    a.label("nt_check_band2")?;
    a.cpy_imm(0x10);
    a.bpl("nt_band_bottom");
    a.lda_imm(0x02); // checkerboard top half
    a.jmp_label("nt_write_tile");
    a.label("nt_band_bottom")?;
    a.lda_imm(0x03); // stripe bottom half
    a.label("nt_write_tile")?;
    a.sta_abs(0x2007);
    a.inx();
    a.cpx_imm(32);
    a.bne("nt_col");
    a.iny();
    a.cpy_imm(30);
    a.bne("nt_row");

    // Fill 64 attribute bytes ($23C0..=$23FF) cycling palettes 0..=3
    a.ldx_imm(0x00);
    a.label("at_loop")?;
    a.txa();
    a.and_imm(0x03);
    a.beq("at_p0");
    a.cmp_imm(0x01);
    a.beq("at_p1");
    a.cmp_imm(0x02);
    a.beq("at_p2");
    a.lda_imm(0xFF); // palette 3
    a.jmp_label("at_write");
    a.label("at_p0")?;
    a.lda_imm(0x00);
    a.jmp_label("at_write");
    a.label("at_p1")?;
    a.lda_imm(0x55);
    a.jmp_label("at_write");
    a.label("at_p2")?;
    a.lda_imm(0xAA);
    a.label("at_write")?;
    a.sta_abs(0x2007);
    a.inx();
    a.cpx_imm(64);
    a.bne("at_loop");

    // Place Sprite 0 at Y=39 (screen y=40), Tile=4, Attr=0, X=40 -> hits row 5 solid tile 1!
    a.lda_imm(39);
    a.sta_abs(0x0200);
    a.lda_imm(4);
    a.sta_abs(0x0201);
    a.lda_imm(0x00);
    a.sta_abs(0x0202);
    a.lda_imm(40);
    a.sta_abs(0x0203);

    // Place Sprite 1 (animated bouncing marker) at Y=100, Tile=5, Attr=1, X=120
    a.lda_imm(100);
    a.sta_abs(0x0204);
    a.lda_imm(5);
    a.sta_abs(0x0205);
    a.lda_imm(0x01);
    a.sta_abs(0x0206);
    a.lda_imm(120);
    a.sta_abs(0x0207);

    // Trigger initial OAM DMA ($4014 = $02)
    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    // Initialize 2A03 APU Pulse 1 + Triangle chiptune
    a.lda_imm(0x0F);
    a.sta_abs(0x4015);
    a.lda_imm(0xBF); // Pulse 1: 50% duty, constant vol 15, halt
    a.sta_abs(0x4000);
    a.lda_imm(0x00);
    a.sta_abs(0x4001);
    a.lda_imm(0xFD);
    a.sta_abs(0x4002);
    a.lda_imm(0x08);
    a.sta_abs(0x4003);
    a.lda_imm(0xFF); // Triangle linear counter max + control
    a.sta_abs(0x4008);
    a.lda_imm(0xA0);
    a.sta_abs(0x400A);
    a.lda_imm(0x08);
    a.sta_abs(0x400B);

    // Enable PPU NMI ($2000=$80) + rendering ($2001=$1E) + initial scroll (0, 0)
    a.lda_abs(0x2002);
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.sta_abs(0x2005);
    a.lda_imm(0x80);
    a.sta_abs(0x2000);
    a.lda_imm(0x1E);
    a.sta_abs(0x2001);

    a.label("main_loop")?;
    a.jmp_label("main_loop");

    // NMI handler
    a.label("nmi")?;
    a.pha();
    a.txa();
    a.pha();

    // OAM DMA
    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    // Poll Joypad 1 into $01
    emit_joypad_read_into_zp1(&mut a)?;

    // Right ($80) -> scroll_x++
    a.lda_zp(0x01);
    a.and_imm(0x80);
    a.beq("chk_left");
    a.inc_zp(0x02);
    a.label("chk_left")?;
    a.lda_zp(0x01);
    a.and_imm(0x40);
    a.beq("chk_down");
    a.dec_zp(0x02);
    a.label("chk_down")?;
    a.lda_zp(0x01);
    a.and_imm(0x20);
    a.beq("chk_up");
    a.inc_zp(0x03);
    a.label("chk_up")?;
    a.lda_zp(0x01);
    a.and_imm(0x10);
    a.beq("after_pad");
    a.dec_zp(0x03);
    a.label("after_pad")?;

    // Animate Sprite 1 X position each frame
    a.inc_abs(0x0207);

    // Advance chiptune frame counter $00 and step Pulse 1 note periodically
    a.inc_zp(0x00);
    a.lda_zp(0x00);
    a.and_imm(0x03);
    a.bne("skip_note");
    a.lda_zp(0x00);
    a.and_imm(0x1C);
    a.clc();
    a.adc_imm(0x80);
    a.sta_abs(0x4002);
    a.lda_imm(0x08);
    a.sta_abs(0x4003);
    a.label("skip_note")?;

    // Refresh scroll & PPUCTRL/PPUMASK
    a.lda_abs(0x2002);
    a.lda_zp(0x02);
    a.sta_abs(0x2005);
    a.lda_zp(0x03);
    a.sta_abs(0x2005);
    a.lda_imm(0x80);
    a.sta_abs(0x2000);
    a.lda_imm(0x1E);
    a.sta_abs(0x2001);

    a.pla();
    a.tax();
    a.pla();
    a.rti();

    a.label("irq")?;
    a.rti();

    // Wait: emit_palette_init was unused placeholder; remove dead function cleanly below.
    let (code, labels) = a.finish()?;
    let reset_addr = *labels
        .get("reset")
        .ok_or_else(|| DemoRomError::MissingLabel("reset".to_string()))?;
    let nmi_addr = *labels
        .get("nmi")
        .ok_or_else(|| DemoRomError::MissingLabel("nmi".to_string()))?;
    let irq_addr = *labels
        .get("irq")
        .ok_or_else(|| DemoRomError::MissingLabel("irq".to_string()))?;

    let mut prg = vec![0xEAu8; PRG_ROM_BANK_SIZE];
    patch_bank_bytes(&mut prg, 0, &code, reset_addr, nmi_addr, irq_addr)?;
    let chr = build_demo_chr_bank();
    Ok(build_ines_rom(
        0,
        MirroringMode::Horizontal,
        false,
        &prg,
        &chr,
    )?)
}

fn emit_mmc1_write(a: &mut Asm6502, reg_addr: u16, val: u8) {
    // Shift 5 bits LSB-first into MMC1 serial register at `reg_addr`.
    for bit in 0..5u8 {
        let b = (val >> bit) & 0x01;
        a.lda_imm(b);
        a.sta_abs(reg_addr);
    }
}

fn build_sprite_mover_mmc1() -> Result<Vec<u8>, DemoRomError> {
    // 32 KiB PRG (two 16 KiB banks); last bank fixed at $C000..=$FFFF
    let mut a = Asm6502::new(0xC000);

    a.label("reset")?;
    a.sei();
    a.cld();
    a.lda_imm(0x40);
    a.sta_abs(0x4017);
    a.ldx_imm(0xFF);
    a.txs();
    a.lda_imm(0x00);
    a.sta_abs(0x2000);
    a.sta_abs(0x2001);
    a.sta_zp(0x00); // frame counter
    a.sta_zp(0x01); // joypad
    a.sta_zp(0x04); // chr bank toggle

    // Reset MMC1 & set control = 0x1C (4 KiB CHR banking, fixed last PRG bank, vertical mirroring)
    a.lda_imm(0x80);
    a.sta_abs(0x8000);
    emit_mmc1_write(&mut a, 0x8000, 0x1C);
    emit_mmc1_write(&mut a, 0xA000, 0x00); // CHR bank 0 -> 4K bank 0
    emit_mmc1_write(&mut a, 0xC000, 0x01); // CHR bank 1 -> 4K bank 1
    emit_mmc1_write(&mut a, 0xE000, 0x00); // PRG bank 0 at $8000

    // Clear shadow OAM
    a.ldx_imm(0x00);
    a.lda_imm(0xFF);
    a.label("clr_oam")?;
    a.sta_abx(0x0200);
    a.inx();
    a.bne("clr_oam");

    let palette: [u8; 32] = [
        0x0F, 0x01, 0x11, 0x21, // BG0: blue sky
        0x0F, 0x09, 0x1A, 0x2A, // BG1: green
        0x0F, 0x06, 0x16, 0x26, // BG2: red
        0x0F, 0x00, 0x10, 0x30, // BG3: gray
        0x0F, 0x16, 0x28, 0x30, // SP0: player hero (red/gold/white)
        0x0F, 0x12, 0x22, 0x30, // SP1: companion
        0x0F, 0x1A, 0x2A, 0x30, // SP2
        0x0F, 0x14, 0x24, 0x30, // SP3
    ];
    emit_inline_palette(&mut a, &palette);

    // Fill Nametable 0 with open arena + border (tile 2) and center target (tile 1)
    a.lda_abs(0x2002);
    a.lda_imm(0x20);
    a.sta_abs(0x2006);
    a.lda_imm(0x00);
    a.sta_abs(0x2006);

    a.ldy_imm(0x00);
    a.label("nt_row")?;
    a.ldx_imm(0x00);
    a.label("nt_col")?;
    a.cpy_imm(0x00);
    a.beq("border_tile");
    a.cpy_imm(29);
    a.beq("border_tile");
    a.cpx_imm(0x00);
    a.beq("border_tile");
    a.cpx_imm(31);
    a.beq("border_tile");
    a.cpy_imm(14);
    a.bne("empty_tile");
    a.lda_imm(0x03); // center horizontal stripe
    a.jmp_label("write_nt");
    a.label("border_tile")?;
    a.lda_imm(0x02);
    a.jmp_label("write_nt");
    a.label("empty_tile")?;
    a.lda_imm(0x00);
    a.label("write_nt")?;
    a.sta_abs(0x2007);
    a.inx();
    a.cpx_imm(32);
    a.bne("nt_col");
    a.iny();
    a.cpy_imm(30);
    a.bne("nt_row");

    // Sprite 0 (player controlled via Joypad 1): start at X=120, Y=111 (hits row 14 y=112!)
    a.lda_imm(111);
    a.sta_abs(0x0200);
    a.lda_imm(4);
    a.sta_abs(0x0201);
    a.lda_imm(0x00);
    a.sta_abs(0x0202);
    a.lda_imm(120);
    a.sta_abs(0x0203);

    // Companion Sprite 1
    a.lda_imm(111);
    a.sta_abs(0x0204);
    a.lda_imm(5);
    a.sta_abs(0x0205);
    a.lda_imm(0x01);
    a.sta_abs(0x0206);
    a.lda_imm(132);
    a.sta_abs(0x0207);

    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    // Enable APU Pulse 1 + Noise
    a.lda_imm(0x09);
    a.sta_abs(0x4015);

    a.lda_abs(0x2002);
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.sta_abs(0x2005);
    a.lda_imm(0x80);
    a.sta_abs(0x2000);
    a.lda_imm(0x1E);
    a.sta_abs(0x2001);

    a.label("main_loop")?;
    a.jmp_label("main_loop");

    // NMI handler: OAM DMA + Joypad 1 move Sprite 0 + Pulse/Noise SFX on A/B
    a.label("nmi")?;
    a.pha();
    a.txa();
    a.pha();

    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    emit_joypad_read_into_zp1(&mut a)?;

    // Right ($80): Sprite 0 X += 2
    a.lda_zp(0x01);
    a.and_imm(0x80);
    a.beq("mv_left");
    a.inc_abs(0x0203);
    a.inc_abs(0x0203);
    a.label("mv_left")?;
    a.lda_zp(0x01);
    a.and_imm(0x40);
    a.beq("mv_down");
    a.dec_abs(0x0203);
    a.dec_abs(0x0203);
    a.label("mv_down")?;
    a.lda_zp(0x01);
    a.and_imm(0x20);
    a.beq("mv_up");
    a.inc_abs(0x0200);
    a.inc_abs(0x0200);
    a.label("mv_up")?;
    a.lda_zp(0x01);
    a.and_imm(0x10);
    a.beq("chk_a_sfx");
    a.dec_abs(0x0200);
    a.dec_abs(0x0200);

    // A ($01) -> Pulse 1 laser/jump SFX
    a.label("chk_a_sfx")?;
    a.lda_zp(0x01);
    a.and_imm(0x01);
    a.beq("chk_b_sfx");
    a.lda_imm(0x9F);
    a.sta_abs(0x4000);
    a.lda_imm(0x00);
    a.sta_abs(0x4001);
    a.lda_imm(0x68);
    a.sta_abs(0x4002);
    a.lda_imm(0x10);
    a.sta_abs(0x4003);

    // B ($02) -> Noise SFX
    a.label("chk_b_sfx")?;
    a.lda_zp(0x01);
    a.and_imm(0x02);
    a.beq("chk_sel_bank");
    a.lda_imm(0x1F);
    a.sta_abs(0x400C);
    a.lda_imm(0x05);
    a.sta_abs(0x400E);
    a.lda_imm(0x10);
    a.sta_abs(0x400F);

    // Select ($04) -> swap MMC1 CHR bank 0 between 0 and 2
    a.label("chk_sel_bank")?;
    a.lda_zp(0x01);
    a.and_imm(0x04);
    a.beq("after_input");
    a.lda_zp(0x04);
    a.eor_imm(0x02);
    a.sta_zp(0x04);
    a.jsr_label("apply_chr_bank0");

    a.label("after_input")?;
    // Companion sprite patrols horizontally via $00
    a.inc_zp(0x00);
    a.inc_abs(0x0207);

    a.lda_abs(0x2002);
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.sta_abs(0x2005);
    a.lda_imm(0x80);
    a.sta_abs(0x2000);
    a.lda_imm(0x1E);
    a.sta_abs(0x2001);

    a.pla();
    a.tax();
    a.pla();
    a.rti();

    // Subroutine: write 5-bit value in A to MMC1 CHR bank 0 ($A000)
    a.label("apply_chr_bank0")?;
    for _ in 0..5 {
        a.sta_abs(0xA000);
        a.lsr_a();
    }
    a.rts();

    a.label("irq")?;
    a.rti();

    let (code, labels) = a.finish()?;
    let reset_addr = *labels
        .get("reset")
        .ok_or_else(|| DemoRomError::MissingLabel("reset".to_string()))?;
    let nmi_addr = *labels
        .get("nmi")
        .ok_or_else(|| DemoRomError::MissingLabel("nmi".to_string()))?;
    let irq_addr = *labels
        .get("irq")
        .ok_or_else(|| DemoRomError::MissingLabel("irq".to_string()))?;

    let mut prg = vec![0xEAu8; 2 * PRG_ROM_BANK_SIZE];
    // Put code + vectors in bank 1 (offset 0x4000, fixed at $C000..=$FFFF)
    patch_bank_bytes(
        &mut prg,
        PRG_ROM_BANK_SIZE,
        &code,
        reset_addr,
        nmi_addr,
        irq_addr,
    )?;

    let mut chr = build_demo_chr_bank();
    let mut chr_alt = build_demo_chr_bank();
    // Invert tile 4 glyph in alternate CHR bank for visible bank switch
    write_tile(
        &mut chr_alt,
        4,
        [0xFF, 0x81, 0xBD, 0xA5, 0xA5, 0xBD, 0x81, 0xFF],
        [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
    );
    chr.extend_from_slice(&chr_alt);

    Ok(build_ines_rom(
        1,
        MirroringMode::Vertical,
        false,
        &prg,
        &chr,
    )?)
}

fn build_mmc3_scanline() -> Result<Vec<u8>, DemoRomError> {
    // 32 KiB PRG (four 8 KiB banks); last 8 KiB bank fixed at $E000..=$FFFF (offset 0x6000)
    let mut a = Asm6502::new(0xE000);

    a.label("reset")?;
    a.sei();
    a.cld();
    a.lda_imm(0x40);
    a.sta_abs(0x4017);
    a.ldx_imm(0xFF);
    a.txs();
    a.lda_imm(0x00);
    a.sta_abs(0x2000);
    a.sta_abs(0x2001);
    a.sta_abs(0xE000); // disable + ack MMC3 IRQ
    a.sta_zp(0x00); // frame counter
    a.sta_zp(0x01); // joypad
    a.sta_zp(0x02); // top scroll
    a.sta_zp(0x03); // bottom split scroll
    a.sta_zp(0x04); // IRQ counter

    // Configure MMC3 PRG & CHR banking ($8000/$8001)
    let mmc3_regs: [(u8, u8); 8] = [
        (0, 0), // R0: 2 KiB CHR at $0000 -> bank 0
        (1, 2), // R1: 2 KiB CHR at $0800 -> bank 2
        (2, 4), // R2: 1 KiB CHR at $1000 -> bank 4 (sprite pattern table!)
        (3, 5), // R3: 1 KiB CHR at $1400 -> bank 5
        (4, 6), // R4: 1 KiB CHR at $1800 -> bank 6
        (5, 7), // R5: 1 KiB CHR at $1C00 -> bank 7
        (6, 0), // R6: 8 KiB PRG at $8000 -> bank 0
        (7, 1), // R7: 8 KiB PRG at $A000 -> bank 1
    ];
    for (reg, bank) in mmc3_regs {
        a.lda_imm(reg);
        a.sta_abs(0x8000);
        a.lda_imm(bank);
        a.sta_abs(0x8001);
    }
    a.lda_imm(0x01);
    a.sta_abs(0xA000); // Horizontal mirroring

    // Clear shadow OAM
    a.ldx_imm(0x00);
    a.lda_imm(0xFF);
    a.label("clr_oam")?;
    a.sta_abx(0x0200);
    a.inx();
    a.bne("clr_oam");

    let palette: [u8; 32] = [
        0x0F, 0x11, 0x21, 0x31, // BG0: cool cyan/blue
        0x0F, 0x16, 0x27, 0x37, // BG1: warm sunset
        0x0F, 0x1A, 0x2A, 0x3A, // BG2: emerald
        0x0F, 0x00, 0x10, 0x30, // BG3: grayscale
        0x0F, 0x16, 0x28, 0x30, // SP0
        0x0F, 0x12, 0x22, 0x30, // SP1
        0x0F, 0x1A, 0x2A, 0x30, // SP2
        0x0F, 0x14, 0x24, 0x30, // SP3
    ];
    emit_inline_palette(&mut a, &palette);

    // Fill Nametable 0: top half (rows 0..15) checkerboard, bottom half (rows 15..30) stripes
    a.lda_abs(0x2002);
    a.lda_imm(0x20);
    a.sta_abs(0x2006);
    a.lda_imm(0x00);
    a.sta_abs(0x2006);

    a.ldy_imm(0x00);
    a.label("nt_row")?;
    a.ldx_imm(0x00);
    a.label("nt_col")?;
    a.cpy_imm(15);
    a.bpl("nt_lower");
    a.lda_imm(0x02);
    a.jmp_label("nt_store");
    a.label("nt_lower")?;
    a.lda_imm(0x03);
    a.label("nt_store")?;
    a.sta_abs(0x2007);
    a.inx();
    a.cpx_imm(32);
    a.bne("nt_col");
    a.iny();
    a.cpy_imm(30);
    a.bne("nt_row");

    // Place Sprite 0 at Y=39, Tile=4, Attr=0, X=40 (sprite pattern table is $1000 -> A12 rising edge!)
    a.lda_imm(39);
    a.sta_abs(0x0200);
    a.lda_imm(4);
    a.sta_abs(0x0201);
    a.lda_imm(0x00);
    a.sta_abs(0x0202);
    a.lda_imm(40);
    a.sta_abs(0x0203);

    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    // Enable APU Pulse 1 + Pulse 2 tones
    a.lda_imm(0x03);
    a.sta_abs(0x4015);
    a.lda_imm(0x7F);
    a.sta_abs(0x4000);
    a.lda_imm(0x00);
    a.sta_abs(0x4001);
    a.lda_imm(0xD5);
    a.sta_abs(0x4002);
    a.lda_imm(0x08);
    a.sta_abs(0x4003);

    a.lda_imm(0xBF);
    a.sta_abs(0x4004);
    a.lda_imm(0x00);
    a.sta_abs(0x4005);
    a.lda_imm(0x8E);
    a.sta_abs(0x4006);
    a.lda_imm(0x08);
    a.sta_abs(0x4007);

    // Arm MMC3 scanline counter for mid-screen split (scanline 120)
    a.lda_imm(119);
    a.sta_abs(0xC000);
    a.sta_abs(0xC001);
    a.sta_abs(0xE001);

    // PPUCTRL = $88 (NMI on, BG at $0000, Sprites at $1000 so A12 rises every visible scanline!)
    a.lda_abs(0x2002);
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.sta_abs(0x2005);
    a.lda_imm(0x88);
    a.sta_abs(0x2000);
    a.lda_imm(0x1E);
    a.sta_abs(0x2001);

    a.cli(); // Enable CPU IRQ for MMC3 scanline counter!
    a.label("main_loop")?;
    a.jmp_label("main_loop");

    // NMI handler: reset top scroll, OAM DMA, re-arm MMC3 scanline IRQ, poll joypad
    a.label("nmi")?;
    a.pha();
    a.txa();
    a.pha();

    a.lda_imm(0x02);
    a.sta_abs(0x4014);

    emit_joypad_read_into_zp1(&mut a)?;
    a.lda_zp(0x01);
    a.and_imm(0x80);
    a.beq("mmc3_no_r");
    a.inc_zp(0x02);
    a.label("mmc3_no_r")?;
    a.lda_zp(0x01);
    a.and_imm(0x40);
    a.beq("mmc3_no_l");
    a.dec_zp(0x02);
    a.label("mmc3_no_l")?;

    a.inc_zp(0x00);
    a.inc_abs(0x0203);

    // Top scroll = $02, 0
    a.lda_abs(0x2002);
    a.lda_zp(0x02);
    a.sta_abs(0x2005);
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.lda_imm(0x88);
    a.sta_abs(0x2000);
    a.lda_imm(0x1E);
    a.sta_abs(0x2001);

    // Re-arm MMC3 IRQ for scanline 120
    a.lda_imm(119);
    a.sta_abs(0xC000);
    a.sta_abs(0xC001);
    a.sta_abs(0xE001);

    a.pla();
    a.tax();
    a.pla();
    a.rti();

    // IRQ handler: ack MMC3 IRQ, apply bottom-half parallax split scroll & Pulse 2 shift
    a.label("irq")?;
    a.pha();
    a.sta_abs(0xE000); // acknowledge + disable MMC3 IRQ until next NMI
    a.inc_zp(0x04);
    a.lda_zp(0x03);
    a.clc();
    a.adc_imm(0x03);
    a.sta_zp(0x03);
    a.sta_abs(0x2005); // split X scroll
    a.lda_imm(0x00);
    a.sta_abs(0x2005);
    a.lda_zp(0x04);
    a.and_imm(0x0F);
    a.ora_imm(0x80);
    a.sta_abs(0x4006); // modulate Pulse 2 timer
    a.pla();
    a.rti();

    let (code, labels) = a.finish()?;
    let reset_addr = *labels
        .get("reset")
        .ok_or_else(|| DemoRomError::MissingLabel("reset".to_string()))?;
    let nmi_addr = *labels
        .get("nmi")
        .ok_or_else(|| DemoRomError::MissingLabel("nmi".to_string()))?;
    let irq_addr = *labels
        .get("irq")
        .ok_or_else(|| DemoRomError::MissingLabel("irq".to_string()))?;

    // 32 KiB PRG (two 16 KiB halves = four 8 KiB banks); $E000..=$FFFF sits at 0x6000..=0x7FFF
    let mut prg = vec![0xEAu8; 2 * PRG_ROM_BANK_SIZE];
    let last_8k_offset = 0x6000usize;
    if last_8k_offset + code.len() > prg.len() {
        return Err(DemoRomError::OutOfBounds("MMC3 fixed 8K bank"));
    }
    prg[last_8k_offset..last_8k_offset + code.len()].copy_from_slice(&code);
    // Vectors at 0x7FFA..=0x7FFF
    let vec_base = 0x7FFAusize;
    prg[vec_base] = (nmi_addr & 0xFF) as u8;
    prg[vec_base + 1] = (nmi_addr >> 8) as u8;
    prg[vec_base + 2] = (reset_addr & 0xFF) as u8;
    prg[vec_base + 3] = (reset_addr >> 8) as u8;
    prg[vec_base + 4] = (irq_addr & 0xFF) as u8;
    prg[vec_base + 5] = (irq_addr >> 8) as u8;

    // 16 KiB CHR (two 8 KiB halves = 16 x 1 KiB banks)
    let mut chr = build_demo_chr_bank();
    chr.extend_from_slice(&build_demo_chr_bank());

    Ok(build_ines_rom(
        4,
        MirroringMode::Horizontal,
        false,
        &prg,
        &chr,
    )?)
}
