//! DMG 4-shade palette presets and zero-allocation `palette-indexed` blitting.

use palette_indexed::{
    blit_scanline_to_container, pack_row_into, BitDepth, Palette, PixelContainer, BLIT_OPAQUE,
};

use crate::ppu::{GameBoyPpuError, LCD_HEIGHT, LCD_WIDTH};

/// Packed bytes needed for one 160-pixel 2bpp DMG scanline (`160 / 4 = 40`).
pub const PACKED_SCANLINE_BYTES: usize = 40;

/// Selectable 4-shade DMG hardware display palette presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmgPalettePreset {
    /// Original olive-green DMG-01 dot-matrix LCD shades (0 = lightest, 3 = darkest).
    DmgGreen,
    /// Neutral monochrome greyscale shades (Game Boy Pocket / MGB style).
    DmgGrey,
}

impl DmgPalettePreset {
    /// Build a `palette-indexed` [`Palette`] (`BitDepth::Bpp2`) for this preset.
    ///
    /// Returns an error only if `palette-indexed` rejects the 4-color table (never for
    /// these built-in 4-entry palettes).
    pub fn build_palette(self) -> Result<Palette, GameBoyPpuError> {
        let colors = match self {
            Self::DmgGreen => [
                [155, 188, 15, 255],
                [139, 172, 15, 255],
                [48, 98, 48, 255],
                [15, 56, 15, 255],
            ],
            Self::DmgGrey => [
                [255, 255, 255, 255],
                [170, 170, 170, 255],
                [85, 85, 85, 255],
                [0, 0, 0, 255],
            ],
        };
        Palette::from_colors(BitDepth::Bpp2, &colors).map_err(|_| GameBoyPpuError::InvalidPalette)
    }
}

/// Pack and blit a `160x144` DMG shade buffer (`0..=3` per pixel) into a caller-owned
/// [`PixelContainer`] using `palette-indexed` (`BitDepth::Bpp2`), performing zero heap
/// allocations.
///
/// Validates `shades.len() == 160 * 144`, `palette.palette_depth() == BitDepth::Bpp2`,
/// and `dst` dimensions (`160x144`, `dst.data.len() == 160 * 144 * 4`) before writing
/// any pixel to `dst`.
pub fn blit_dmg_shades_to_container(
    shades: &[u8],
    palette: &Palette,
    dst: &mut PixelContainer,
) -> Result<usize, GameBoyPpuError> {
    let w = LCD_WIDTH as usize;
    let h = LCD_HEIGHT as usize;
    let expected_shades = w * h;
    if shades.len() < expected_shades {
        return Err(GameBoyPpuError::BufferTooSmall {
            required: expected_shades,
            actual: shades.len(),
        });
    }
    if palette.palette_depth() != BitDepth::Bpp2 {
        return Err(GameBoyPpuError::InvalidPalette);
    }
    if dst.width != u32::from(LCD_WIDTH) || dst.height != u32::from(LCD_HEIGHT) {
        return Err(GameBoyPpuError::ContainerDimensionsMismatch {
            width: dst.width,
            height: dst.height,
        });
    }
    let expected_rgba = expected_shades * 4;
    if dst.data.len() != expected_rgba {
        return Err(GameBoyPpuError::BufferTooSmall {
            required: expected_rgba,
            actual: dst.data.len(),
        });
    }

    // Validate all shade indices up front so `dst` stays untouched on any invalid shade.
    for &shade in &shades[..expected_shades] {
        if shade > 3 {
            return Err(GameBoyPpuError::InvalidPaletteShade { shade });
        }
    }

    let mut packed_row = [0u8; PACKED_SCANLINE_BYTES];
    let mut written = 0usize;
    for y in 0..h {
        let start = y * w;
        let row = &shades[start..start + w];
        pack_row_into(BitDepth::Bpp2, row, &mut packed_row)
            .map_err(|_| GameBoyPpuError::InvalidPalette)?;
        let img = palette_indexed::IndexedImage::view(
            BitDepth::Bpp2,
            u32::from(LCD_WIDTH),
            1,
            PACKED_SCANLINE_BYTES,
            &packed_row,
        )
        .map_err(|_| GameBoyPpuError::InvalidPalette)?;
        written += blit_scanline_to_container(&img, 0, palette, BLIT_OPAQUE, dst, 0, y as i32)
            .map_err(|_| GameBoyPpuError::InvalidPalette)?;
    }

    Ok(written)
}
