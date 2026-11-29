//! # Ricoh 2C02 NTSC Master Palette, Palette RAM Mirroring & Color Emphasis
//!
//! The NES Ricoh 2C02 Picture Processing Unit renders pixels using a 6-bit
//! color index (`0x00..=0x3F`) into a fixed hardware NTSC chroma/luma master
//! table of 64 colors.
//!
//! ## Palette RAM Layout (`$3F00`–`$3F1F`, mirrored to `$3FFF`)
//!
//! ```text
//! $3F00        Universal background color (backdrop)
//! $3F01–$3F03  Background palette 0 (colors 1..3)
//! $3F04        Unused backdrop slot (mirrors? no — $3F04/$08/$0C hold values,
//!              $3F14/$18/$1C mirror $3F04/$08/$0C; $3F10 mirrors $3F00!)
//! $3F05–$3F07  Background palette 1
//! $3F09–$3F0B  Background palette 2
//! $3F0D–$3F0F  Background palette 3
//! $3F10/$14/$18/$1C  Backdrop mirrors -> $3F00/$04/$08/$0C
//! $3F11–$3F13  Sprite palette 0
//! $3F15–$3F17  Sprite palette 1
//! $3F19–$3F1B  Sprite palette 2
//! $3F1D–$3F1F  Sprite palette 3
//! ```
//!
//! ## Greyscale & Color Emphasis (`PPUMASK` `$2001`)
//!
//! - Bit 0 (`0x01`): Greyscale mode masks the 6-bit color index with `& 0x30`,
//!   collapsing every hue column to column `0x00`/`0x10`/`0x20`/`0x30`.
//! - Bits 5–7 (`0xE0`): NTSC color emphasis (`R = bit 5`, `G = bit 6`,
//!   `B = bit 7`). When any emphasis bit is set, non-emphasized channels are
//!   attenuated deterministically using integer fixed-point scaling (`190 / 256`),
//!   avoiding floating-point drift across platforms.

use palette_indexed::{BitDepth, Palette, Rgba8};

/// Number of entries in the Ricoh 2C02 hardware master palette.
pub const MASTER_PALETTE_LEN: usize = 64;

/// Size in bytes of the PPU's internal palette RAM (`$3F00`–`$3F1F`).
pub const PALETTE_RAM_LEN: usize = 32;

/// Canonical 64-entry Ricoh 2C02 NTSC RGBA8 master palette.
///
/// Indices `0x0E`, `0x0F`, `0x1E`, `0x1F`, `0x2E`, `0x2F`, `0x3E`, `0x3F`, and
/// `0x0D` map to black (`[0, 0, 0, 255]`) matching NTSC 2C02 video output.
const MASTER_PALETTE_2C02: [Rgba8; MASTER_PALETTE_LEN] = [
    // 0x00..=0x0F
    [84, 84, 84, 255],
    [0, 30, 116, 255],
    [8, 16, 144, 255],
    [48, 0, 136, 255],
    [68, 0, 100, 255],
    [92, 0, 48, 255],
    [84, 4, 0, 255],
    [60, 24, 0, 255],
    [32, 42, 0, 255],
    [8, 58, 0, 255],
    [0, 64, 0, 255],
    [0, 60, 0, 255],
    [0, 50, 60, 255],
    [0, 0, 0, 255],
    [0, 0, 0, 255],
    [0, 0, 0, 255],
    // 0x10..=0x1F
    [152, 150, 152, 255],
    [8, 76, 196, 255],
    [48, 50, 236, 255],
    [92, 30, 228, 255],
    [136, 20, 176, 255],
    [160, 20, 100, 255],
    [152, 34, 32, 255],
    [120, 60, 0, 255],
    [84, 90, 0, 255],
    [40, 114, 0, 255],
    [8, 124, 0, 255],
    [0, 118, 40, 255],
    [0, 102, 120, 255],
    [0, 0, 0, 255],
    [0, 0, 0, 255],
    [0, 0, 0, 255],
    // 0x20..=0x2F
    [236, 238, 236, 255],
    [76, 154, 236, 255],
    [120, 124, 236, 255],
    [176, 98, 236, 255],
    [228, 84, 236, 255],
    [236, 88, 180, 255],
    [236, 106, 100, 255],
    [212, 136, 32, 255],
    [160, 170, 0, 255],
    [116, 196, 0, 255],
    [76, 208, 32, 255],
    [56, 204, 108, 255],
    [56, 180, 204, 255],
    [60, 60, 60, 255],
    [0, 0, 0, 255],
    [0, 0, 0, 255],
    // 0x30..=0x3F
    [236, 238, 236, 255],
    [168, 204, 236, 255],
    [188, 188, 236, 255],
    [212, 178, 236, 255],
    [236, 174, 236, 255],
    [236, 174, 212, 255],
    [236, 180, 176, 255],
    [228, 196, 144, 255],
    [204, 210, 120, 255],
    [180, 222, 120, 255],
    [168, 226, 144, 255],
    [152, 226, 180, 255],
    [160, 214, 228, 255],
    [160, 162, 160, 255],
    [0, 0, 0, 255],
    [0, 0, 0, 255],
];

/// Looks up one entry in the 64-color Ricoh 2C02 NTSC master palette.
///
/// Only the lower 6 bits (`index & 0x3F`) are significant.
pub const fn master_palette_entry(index: u8) -> Rgba8 {
    MASTER_PALETTE_2C02[(index & 0x3F) as usize]
}

/// Builds a [`palette_indexed::Palette`] (`BitDepth::Bpp8`) populated with the
/// 64-entry Ricoh 2C02 NTSC master palette in slots `0..=63`.
pub fn build_master_palette() -> Palette {
    let mut pal = Palette::blank(BitDepth::Bpp8);
    let mut i = 0usize;
    while i < MASTER_PALETTE_LEN {
        let _ = pal.set_entry(i as u8, MASTER_PALETTE_2C02[i]);
        i += 1;
    }
    pal
}

/// Maps a PPU palette address (`$3F00`–`$3FFF`) to the 32-byte internal
/// palette RAM index (`0..32`), applying hardware backdrop aliasing
/// (`$3F10/$3F14/$3F18/$3F1C -> $3F00/$3F04/$3F08/$3F0C`).
pub const fn mask_palette_address(addr: u16) -> usize {
    let idx = (addr & 0x001F) as usize;
    if (idx & 0x13) == 0x10 {
        idx & !0x10
    } else {
        idx
    }
}

/// Applies NTSC 2C02 `PPUMASK` RGB emphasis bits (`bits 0..=2` representing
/// `PPUMASK` bits `5..=7`: red, green, blue) using deterministic integer
/// attenuation (`190 / 256`, approx. `0.742`) on non-emphasized channels.
pub const fn apply_color_emphasis(color: Rgba8, emphasis_bits: u8) -> Rgba8 {
    let emp = emphasis_bits & 0x07;
    if emp == 0 {
        return color;
    }
    let r = if (emp & 0x01) != 0 {
        color[0]
    } else {
        ((color[0] as u16 * 190) >> 8) as u8
    };
    let g = if (emp & 0x02) != 0 {
        color[1]
    } else {
        ((color[1] as u16 * 190) >> 8) as u8
    };
    let b = if (emp & 0x04) != 0 {
        color[2]
    } else {
        ((color[2] as u16 * 190) >> 8) as u8
    };
    [r, g, b, color[3]]
}
