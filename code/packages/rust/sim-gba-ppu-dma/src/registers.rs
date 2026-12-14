//! GBA PPU MMIO register definitions (`0x0400_0000`–`0x0400_005F`) and decoding.

use crate::types::{check_alignment, sign_extend_28, BlendEffect, GbaError};

/// `DISPCNT` (LCD Control, 16-bit R/W).
pub const REG_DISPCNT: u32 = 0x0400_0000;
/// `GREENSWP` (Green Swap, 16-bit R/W).
pub const REG_GREENSWP: u32 = 0x0400_0002;
/// `DISPSTAT` (General LCD Status, 16-bit R/W with read-only status bits 0..=2).
pub const REG_DISPSTAT: u32 = 0x0400_0004;
/// `VCOUNT` (Vertical Counter, 16-bit R-only).
pub const REG_VCOUNT: u32 = 0x0400_0006;
/// `BG0CNT` (BG0 Control, 16-bit R/W).
pub const REG_BG0CNT: u32 = 0x0400_0008;
/// `BG1CNT` (BG1 Control, 16-bit R/W).
pub const REG_BG1CNT: u32 = 0x0400_000A;
/// `BG2CNT` (BG2 Control, 16-bit R/W).
pub const REG_BG2CNT: u32 = 0x0400_000C;
/// `BG3CNT` (BG3 Control, 16-bit R/W).
pub const REG_BG3CNT: u32 = 0x0400_000E;
/// `BG0HOFS` (BG0 X-Offset, 16-bit W-only).
pub const REG_BG0HOFS: u32 = 0x0400_0010;
/// `BG0VOFS` (BG0 Y-Offset, 16-bit W-only).
pub const REG_BG0VOFS: u32 = 0x0400_0012;
/// `BG1HOFS` (BG1 X-Offset, 16-bit W-only).
pub const REG_BG1HOFS: u32 = 0x0400_0014;
/// `BG1VOFS` (BG1 Y-Offset, 16-bit W-only).
pub const REG_BG1VOFS: u32 = 0x0400_0016;
/// `BG2HOFS` (BG2 X-Offset, 16-bit W-only).
pub const REG_BG2HOFS: u32 = 0x0400_0018;
/// `BG2VOFS` (BG2 Y-Offset, 16-bit W-only).
pub const REG_BG2VOFS: u32 = 0x0400_001A;
/// `BG3HOFS` (BG3 X-Offset, 16-bit W-only).
pub const REG_BG3HOFS: u32 = 0x0400_001C;
/// `BG3VOFS` (BG3 Y-Offset, 16-bit W-only).
pub const REG_BG3VOFS: u32 = 0x0400_001E;
/// `BG2PA` (BG2 Affine Parameter A, 16-bit W-only).
pub const REG_BG2PA: u32 = 0x0400_0020;
/// `BG2PB` (BG2 Affine Parameter B, 16-bit W-only).
pub const REG_BG2PB: u32 = 0x0400_0022;
/// `BG2PC` (BG2 Affine Parameter C, 16-bit W-only).
pub const REG_BG2PC: u32 = 0x0400_0024;
/// `BG2PD` (BG2 Affine Parameter D, 16-bit W-only).
pub const REG_BG2PD: u32 = 0x0400_0026;
/// `BG2X` (BG2 Reference Point X, 32-bit W-only).
pub const REG_BG2X: u32 = 0x0400_0028;
/// `BG2X_H` (upper 16 bits of `BG2X`).
pub const REG_BG2X_H: u32 = 0x0400_002A;
/// `BG2Y` (BG2 Reference Point Y, 32-bit W-only).
pub const REG_BG2Y: u32 = 0x0400_002C;
/// `BG2Y_H` (upper 16 bits of `BG2Y`).
pub const REG_BG2Y_H: u32 = 0x0400_002E;
/// `BG3PA` (BG3 Affine Parameter A, 16-bit W-only).
pub const REG_BG3PA: u32 = 0x0400_0030;
/// `BG3PB` (BG3 Affine Parameter B, 16-bit W-only).
pub const REG_BG3PB: u32 = 0x0400_0032;
/// `BG3PC` (BG3 Affine Parameter C, 16-bit W-only).
pub const REG_BG3PC: u32 = 0x0400_0034;
/// `BG3PD` (BG3 Affine Parameter D, 16-bit W-only).
pub const REG_BG3PD: u32 = 0x0400_0036;
/// `BG3X` (BG3 Reference Point X, 32-bit W-only).
pub const REG_BG3X: u32 = 0x0400_0038;
/// `BG3X_H` (upper 16 bits of `BG3X`).
pub const REG_BG3X_H: u32 = 0x0400_003A;
/// `BG3Y` (BG3 Reference Point Y, 32-bit W-only).
pub const REG_BG3Y: u32 = 0x0400_003C;
/// `BG3Y_H` (upper 16 bits of `BG3Y`).
pub const REG_BG3Y_H: u32 = 0x0400_003E;
/// `WIN0H` (Window 0 Horizontal Dimensions, 16-bit W-only).
pub const REG_WIN0H: u32 = 0x0400_0040;
/// `WIN1H` (Window 1 Horizontal Dimensions, 16-bit W-only).
pub const REG_WIN1H: u32 = 0x0400_0042;
/// `WIN0V` (Window 0 Vertical Dimensions, 16-bit W-only).
pub const REG_WIN0V: u32 = 0x0400_0044;
/// `WIN1V` (Window 1 Vertical Dimensions, 16-bit W-only).
pub const REG_WIN1V: u32 = 0x0400_0046;
/// `WININ` (Control of Inside of Window(s), 16-bit R/W).
pub const REG_WININ: u32 = 0x0400_0048;
/// `WINOUT` (Control of Outside of Windows & Inside of OBJ Window, 16-bit R/W).
pub const REG_WINOUT: u32 = 0x0400_004A;
/// `MOSAIC` (Mosaic Size, 16-bit W-only).
pub const REG_MOSAIC: u32 = 0x0400_004C;
/// `BLDCNT` (Color Special Effects Selection, 16-bit R/W).
pub const REG_BLDCNT: u32 = 0x0400_0050;
/// `BLDALPHA` (Alpha Blending Coefficients, 16-bit R/W).
pub const REG_BLDALPHA: u32 = 0x0400_0052;
/// `BLDY` (Brightness Coefficient, 16-bit W-only).
pub const REG_BLDY: u32 = 0x0400_0054;

/// Decoded `BGxCNT` register fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BgControl {
    /// Priority (`0..=3`, 0 highest).
    pub priority: u8,
    /// Character base block (`0..=3`, 16 KiB steps).
    pub char_base_block: u8,
    /// Mosaic enable flag.
    pub mosaic: bool,
    /// `true` for 256-color (8bpp), `false` for 16-color/16-palette (4bpp).
    pub is_8bpp: bool,
    /// Screen base block (`0..=31`, 2 KiB steps).
    pub screen_base_block: u8,
    /// Wraparound flag for affine backgrounds (BG2/BG3).
    pub wraparound: bool,
    /// Screen size code (`0..=3`).
    pub screen_size: u8,
}

impl BgControl {
    /// Decodes a raw `BGxCNT` halfword.
    #[inline]
    pub const fn from_raw(raw: u16) -> Self {
        Self {
            priority: (raw & 0x3) as u8,
            char_base_block: ((raw >> 2) & 0x3) as u8,
            mosaic: (raw & (1 << 6)) != 0,
            is_8bpp: (raw & (1 << 7)) != 0,
            screen_base_block: ((raw >> 8) & 0x1F) as u8,
            wraparound: (raw & (1 << 13)) != 0,
            screen_size: ((raw >> 14) & 0x3) as u8,
        }
    }
}

/// Complete GBA PPU register bank + internal affine reference latches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PpuRegisters {
    /// `DISPCNT` (`0x0400_0000`).
    pub dispcnt: u16,
    /// `GREENSWP` (`0x0400_0002`).
    pub greenswp: u16,
    /// `DISPSTAT` (`0x0400_0004`, bits 0..=2 managed by PPU hardware).
    pub dispstat: u16,
    /// `VCOUNT` (`0x0400_0006`, `0..=227`).
    pub vcount: u16,
    /// `BG0CNT`..`BG3CNT` (`0x0400_0008`..=`0x0400_000E`).
    pub bgcnt: [u16; 4],
    /// `BG0HOFS`..`BG3HOFS` (9-bit masked `0..=511`).
    pub bghofs: [u16; 4],
    /// `BG0VOFS`..`BG3VOFS` (9-bit masked `0..=511`).
    pub bgvofs: [u16; 4],
    /// `BG2PA`..`BG2PD` signed 8.8 fixed point.
    pub bg2_pa: i16,
    /// `BG2PB` signed 8.8 fixed point.
    pub bg2_pb: i16,
    /// `BG2PC` signed 8.8 fixed point.
    pub bg2_pc: i16,
    /// `BG2PD` signed 8.8 fixed point.
    pub bg2_pd: i16,
    /// Raw 28-bit `BG2X` register value.
    pub bg2_x_raw: u32,
    /// Raw 28-bit `BG2Y` register value.
    pub bg2_y_raw: u32,
    /// Latched internal 20.8 X reference point for BG2.
    pub bg2_ref_x: i32,
    /// Latched internal 20.8 Y reference point for BG2.
    pub bg2_ref_y: i32,
    /// `BG3PA` signed 8.8 fixed point.
    pub bg3_pa: i16,
    /// `BG3PB` signed 8.8 fixed point.
    pub bg3_pb: i16,
    /// `BG3PC` signed 8.8 fixed point.
    pub bg3_pc: i16,
    /// `BG3PD` signed 8.8 fixed point.
    pub bg3_pd: i16,
    /// Raw 28-bit `BG3X` register value.
    pub bg3_x_raw: u32,
    /// Raw 28-bit `BG3Y` register value.
    pub bg3_y_raw: u32,
    /// Latched internal 20.8 X reference point for BG3.
    pub bg3_ref_x: i32,
    /// Latched internal 20.8 Y reference point for BG3.
    pub bg3_ref_y: i32,
    /// `WIN0H` (`0x0400_0040`).
    pub win0h: u16,
    /// `WIN1H` (`0x0400_0042`).
    pub win1h: u16,
    /// `WIN0V` (`0x0400_0044`).
    pub win0v: u16,
    /// `WIN1V` (`0x0400_0046`).
    pub win1v: u16,
    /// `WININ` (`0x0400_0048`).
    pub winin: u16,
    /// `WINOUT` (`0x0400_004A`).
    pub winout: u16,
    /// `MOSAIC` (`0x0400_004C`).
    pub mosaic: u16,
    /// `BLDCNT` (`0x0400_0050`).
    pub bldcnt: u16,
    /// `BLDALPHA` (`0x0400_0052`).
    pub bldalpha: u16,
    /// `BLDY` (`0x0400_0054`).
    pub bldy: u16,
}

impl Default for PpuRegisters {
    fn default() -> Self {
        Self::new()
    }
}

impl PpuRegisters {
    /// Creates zeroed registers with identity affine matrices (`PA = PD = 256` on hardware init?
    /// Note: GBA power-on leaves `BGxPA`/`BGxPD` = `0x0100` in BIOS, whereas raw hardware reset
    /// zeroes MMIO; we zero all MMIO cleanly on reset and expose explicit register writes).
    pub const fn new() -> Self {
        Self {
            dispcnt: 0,
            greenswp: 0,
            dispstat: 0,
            vcount: 0,
            bgcnt: [0; 4],
            bghofs: [0; 4],
            bgvofs: [0; 4],
            bg2_pa: 0,
            bg2_pb: 0,
            bg2_pc: 0,
            bg2_pd: 0,
            bg2_x_raw: 0,
            bg2_y_raw: 0,
            bg2_ref_x: 0,
            bg2_ref_y: 0,
            bg3_pa: 0,
            bg3_pb: 0,
            bg3_pc: 0,
            bg3_pd: 0,
            bg3_x_raw: 0,
            bg3_y_raw: 0,
            bg3_ref_x: 0,
            bg3_ref_y: 0,
            win0h: 0,
            win1h: 0,
            win0v: 0,
            win1v: 0,
            winin: 0,
            winout: 0,
            mosaic: 0,
            bldcnt: 0,
            bldalpha: 0,
            bldy: 0,
        }
    }

    /// Resets all register fields to zero in place.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Returns the raw 3-bit BG mode (`0..=7`) from `DISPCNT`.
    #[inline]
    pub const fn video_mode_bits(&self) -> u8 {
        (self.dispcnt & 0x7) as u8
    }

    /// Returns `true` if `DISPCNT` bit 4 selects Frame 1 (`0x0600_A000`).
    #[inline]
    pub const fn frame_select(&self) -> bool {
        (self.dispcnt & (1 << 4)) != 0
    }

    /// Returns `true` if `DISPCNT` bit 6 selects 1D OBJ VRAM character mapping.
    #[inline]
    pub const fn obj_1d_mapping(&self) -> bool {
        (self.dispcnt & (1 << 6)) != 0
    }

    /// Returns `true` if `DISPCNT` bit 7 forces blank (white output).
    #[inline]
    pub const fn forced_blank(&self) -> bool {
        (self.dispcnt & (1 << 7)) != 0
    }

    /// Returns `true` if background `bg` (`0..=3`) is enabled in `DISPCNT`.
    #[inline]
    pub const fn bg_enabled(&self, bg: usize) -> bool {
        bg < 4 && (self.dispcnt & (1 << (8 + bg))) != 0
    }

    /// Returns `true` if sprites (`OBJ`) are enabled in `DISPCNT`.
    #[inline]
    pub const fn obj_enabled(&self) -> bool {
        (self.dispcnt & (1 << 12)) != 0
    }

    /// Returns `true` if Window 0 is enabled in `DISPCNT`.
    #[inline]
    pub const fn win0_enabled(&self) -> bool {
        (self.dispcnt & (1 << 13)) != 0
    }

    /// Returns `true` if Window 1 is enabled in `DISPCNT`.
    #[inline]
    pub const fn win1_enabled(&self) -> bool {
        (self.dispcnt & (1 << 14)) != 0
    }

    /// Returns `true` if the OBJ Window is enabled in `DISPCNT`.
    #[inline]
    pub const fn obj_win_enabled(&self) -> bool {
        (self.dispcnt & (1 << 15)) != 0
    }

    /// Returns `true` if any window (`WIN0`, `WIN1`, `OBJWIN`) is enabled in `DISPCNT`.
    #[inline]
    pub const fn any_window_enabled(&self) -> bool {
        (self.dispcnt & (0b111 << 13)) != 0
    }

    /// Returns the `LYC` VCount match setting (`DISPSTAT` bits 8..=15).
    #[inline]
    pub const fn lyc(&self) -> u16 {
        (self.dispstat >> 8) & 0xFF
    }

    /// Returns `true` if VBlank IRQ is enabled (`DISPSTAT` bit 3).
    #[inline]
    pub const fn vblank_irq_enabled(&self) -> bool {
        (self.dispstat & (1 << 3)) != 0
    }

    /// Returns `true` if HBlank IRQ is enabled (`DISPSTAT` bit 4).
    #[inline]
    pub const fn hblank_irq_enabled(&self) -> bool {
        (self.dispstat & (1 << 4)) != 0
    }

    /// Returns `true` if VCount Match IRQ is enabled (`DISPSTAT` bit 5).
    #[inline]
    pub const fn vcount_irq_enabled(&self) -> bool {
        (self.dispstat & (1 << 5)) != 0
    }

    /// Returns `BLDCNT` color effect mode.
    #[inline]
    pub const fn blend_effect(&self) -> BlendEffect {
        BlendEffect::from_bits(self.bldcnt)
    }

    /// Returns clamped `EVA` (`0..=16`) from `BLDALPHA`.
    #[inline]
    pub const fn eva(&self) -> u16 {
        let raw = self.bldalpha & 0x1F;
        if raw > 16 {
            16
        } else {
            raw
        }
    }

    /// Returns clamped `EVB` (`0..=16`) from `BLDALPHA`.
    #[inline]
    pub const fn evb(&self) -> u16 {
        let raw = (self.bldalpha >> 8) & 0x1F;
        if raw > 16 {
            16
        } else {
            raw
        }
    }

    /// Returns clamped `EVY` (`0..=16`) from `BLDY`.
    #[inline]
    pub const fn evy(&self) -> u16 {
        let raw = self.bldy & 0x1F;
        if raw > 16 {
            16
        } else {
            raw
        }
    }

    /// Reloads internal BG2/BG3 affine reference latches from `BGxX`/`BGxY`.
    pub fn reload_affine_refs(&mut self) {
        self.bg2_ref_x = sign_extend_28(self.bg2_x_raw);
        self.bg2_ref_y = sign_extend_28(self.bg2_y_raw);
        self.bg3_ref_x = sign_extend_28(self.bg3_x_raw);
        self.bg3_ref_y = sign_extend_28(self.bg3_y_raw);
    }

    /// Advances internal BG2/BG3 affine reference latches by one scanline (`PB`/`PD`).
    pub fn advance_affine_scanline(&mut self) {
        self.bg2_ref_x = self.bg2_ref_x.wrapping_add(i32::from(self.bg2_pb));
        self.bg2_ref_y = self.bg2_ref_y.wrapping_add(i32::from(self.bg2_pd));
        self.bg3_ref_x = self.bg3_ref_x.wrapping_add(i32::from(self.bg3_pb));
        self.bg3_ref_y = self.bg3_ref_y.wrapping_add(i32::from(self.bg3_pd));
    }

    /// Reads an aligned 16-bit PPU register (`0x0400_0000`–`0x0400_005E`).
    pub fn read_u16(&self, addr: u32) -> Result<u16, GbaError> {
        check_alignment(addr, 2)?;
        match addr {
            REG_DISPCNT => Ok(self.dispcnt),
            REG_GREENSWP => Ok(self.greenswp),
            REG_DISPSTAT => Ok(self.dispstat),
            REG_VCOUNT => Ok(self.vcount),
            REG_BG0CNT => Ok(self.bgcnt[0]),
            REG_BG1CNT => Ok(self.bgcnt[1]),
            REG_BG2CNT => Ok(self.bgcnt[2]),
            REG_BG3CNT => Ok(self.bgcnt[3]),
            REG_WININ => Ok(self.winin),
            REG_WINOUT => Ok(self.winout),
            REG_BLDCNT => Ok(self.bldcnt),
            REG_BLDALPHA => Ok(self.bldalpha),
            // Write-only / unmapped PPU registers return 0 on read.
            0x0400_0010..=0x0400_004E | 0x0400_0054..=0x0400_005E => Ok(0),
            _ => Err(GbaError::BusFault { address: addr }),
        }
    }

    /// Writes an aligned 16-bit PPU register (`0x0400_0000`–`0x0400_005E`).
    pub fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        check_alignment(addr, 2)?;
        match addr {
            REG_DISPCNT => self.dispcnt = value,
            REG_GREENSWP => self.greenswp = value,
            REG_DISPSTAT => {
                // Preserve read-only hardware status flags (bits 0..=2).
                let ro = self.dispstat & 0x0007;
                self.dispstat = ro | (value & 0xFF38);
            }
            REG_VCOUNT => {
                // VCOUNT is read-only; writes are ignored.
            }
            REG_BG0CNT => self.bgcnt[0] = value & 0xDFCF,
            REG_BG1CNT => self.bgcnt[1] = value & 0xDFCF,
            REG_BG2CNT => self.bgcnt[2] = value,
            REG_BG3CNT => self.bgcnt[3] = value,
            REG_BG0HOFS => self.bghofs[0] = value & 0x01FF,
            REG_BG0VOFS => self.bgvofs[0] = value & 0x01FF,
            REG_BG1HOFS => self.bghofs[1] = value & 0x01FF,
            REG_BG1VOFS => self.bgvofs[1] = value & 0x01FF,
            REG_BG2HOFS => self.bghofs[2] = value & 0x01FF,
            REG_BG2VOFS => self.bgvofs[2] = value & 0x01FF,
            REG_BG3HOFS => self.bghofs[3] = value & 0x01FF,
            REG_BG3VOFS => self.bgvofs[3] = value & 0x01FF,
            REG_BG2PA => self.bg2_pa = value as i16,
            REG_BG2PB => self.bg2_pb = value as i16,
            REG_BG2PC => self.bg2_pc = value as i16,
            REG_BG2PD => self.bg2_pd = value as i16,
            REG_BG2X => {
                self.bg2_x_raw = (self.bg2_x_raw & 0x0FFF_0000) | u32::from(value);
                self.bg2_ref_x = sign_extend_28(self.bg2_x_raw);
            }
            REG_BG2X_H => {
                self.bg2_x_raw =
                    (self.bg2_x_raw & 0x0000_FFFF) | ((u32::from(value) & 0x0FFF) << 16);
                self.bg2_ref_x = sign_extend_28(self.bg2_x_raw);
            }
            REG_BG2Y => {
                self.bg2_y_raw = (self.bg2_y_raw & 0x0FFF_0000) | u32::from(value);
                self.bg2_ref_y = sign_extend_28(self.bg2_y_raw);
            }
            REG_BG2Y_H => {
                self.bg2_y_raw =
                    (self.bg2_y_raw & 0x0000_FFFF) | ((u32::from(value) & 0x0FFF) << 16);
                self.bg2_ref_y = sign_extend_28(self.bg2_y_raw);
            }
            REG_BG3PA => self.bg3_pa = value as i16,
            REG_BG3PB => self.bg3_pb = value as i16,
            REG_BG3PC => self.bg3_pc = value as i16,
            REG_BG3PD => self.bg3_pd = value as i16,
            REG_BG3X => {
                self.bg3_x_raw = (self.bg3_x_raw & 0x0FFF_0000) | u32::from(value);
                self.bg3_ref_x = sign_extend_28(self.bg3_x_raw);
            }
            REG_BG3X_H => {
                self.bg3_x_raw =
                    (self.bg3_x_raw & 0x0000_FFFF) | ((u32::from(value) & 0x0FFF) << 16);
                self.bg3_ref_x = sign_extend_28(self.bg3_x_raw);
            }
            REG_BG3Y => {
                self.bg3_y_raw = (self.bg3_y_raw & 0x0FFF_0000) | u32::from(value);
                self.bg3_ref_y = sign_extend_28(self.bg3_y_raw);
            }
            REG_BG3Y_H => {
                self.bg3_y_raw =
                    (self.bg3_y_raw & 0x0000_FFFF) | ((u32::from(value) & 0x0FFF) << 16);
                self.bg3_ref_y = sign_extend_28(self.bg3_y_raw);
            }
            REG_WIN0H => self.win0h = value,
            REG_WIN1H => self.win1h = value,
            REG_WIN0V => self.win0v = value,
            REG_WIN1V => self.win1v = value,
            REG_WININ => self.winin = value & 0x3F3F,
            REG_WINOUT => self.winout = value & 0x3F3F,
            REG_MOSAIC => self.mosaic = value,
            REG_BLDCNT => self.bldcnt = value & 0x3FFF,
            REG_BLDALPHA => self.bldalpha = value & 0x1F1F,
            REG_BLDY => self.bldy = value & 0x001F,
            // Unused gaps in 0x4E, 0x56..=0x5E are harmlessly ignored.
            0x0400_004E | 0x0400_0056..=0x0400_005E => {}
            _ => return Err(GbaError::BusFault { address: addr }),
        }
        Ok(())
    }

    /// Reads an aligned 32-bit PPU register (`0x0400_0000`–`0x0400_005C`).
    pub fn read_u32(&self, addr: u32) -> Result<u32, GbaError> {
        check_alignment(addr, 4)?;
        let lo = u32::from(self.read_u16(addr)?);
        let hi = u32::from(self.read_u16(addr + 2)?);
        Ok(lo | (hi << 16))
    }

    /// Writes an aligned 32-bit PPU register (`0x0400_0000`–`0x0400_005C`).
    pub fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        check_alignment(addr, 4)?;
        self.write_u16(addr, (value & 0xFFFF) as u16)?;
        self.write_u16(addr + 2, (value >> 16) as u16)?;
        Ok(())
    }
}
