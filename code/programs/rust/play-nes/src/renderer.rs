//! Framebuffer blitting, SHA-256 frame digests, luminance ASCII downsampling,
//! sanitized 1-row HUD strips, and 2A03 audio meter formatting.

use coding_adventures_sha256::sha256;
use pixel_container::PixelContainer;
use sim_nes_ppu::{Ppu2C02, PpuError, FRAME_RGBA_BYTES, SCREEN_HEIGHT, SCREEN_WIDTH};
use std::fmt;

/// Minimum terminal ASCII width in columns (`16`).
pub const MIN_ASCII_WIDTH: u16 = 16;

/// Maximum terminal ASCII width in columns (`160`).
pub const MAX_ASCII_WIDTH: u16 = 160;

/// Default terminal ASCII width in columns (`80`).
pub const DEFAULT_ASCII_WIDTH: u16 = 80;

/// Minimum terminal ASCII height in rows (`8`).
pub const MIN_ASCII_HEIGHT: u16 = 8;

/// Maximum terminal ASCII height in rows (`64`).
pub const MAX_ASCII_HEIGHT: u16 = 64;

/// Default terminal ASCII height in rows (`24`).
pub const DEFAULT_ASCII_HEIGHT: u16 = 24;

/// 10-step ASCII luminance ramp from darkest to brightest.
const LUMINANCE_RAMP: &[u8; 10] = b" .:-=+*#%@";

/// Errors raised by framebuffer blitting or ASCII rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// Underlying `sim-nes-ppu` blit error.
    Ppu(PpuError),
    /// Framebuffer dimensions or backing length did not match `256x240` RGBA8.
    InvalidFramebuffer {
        /// Actual width.
        width: u32,
        /// Actual height.
        height: u32,
        /// Actual backing byte count.
        bytes: usize,
    },
    /// Requested ASCII viewport dimensions were outside `16..=160` x `8..=64`.
    InvalidAsciiDimensions {
        /// Requested columns.
        cols: u16,
        /// Requested rows.
        rows: u16,
    },
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ppu(e) => write!(f, "PPU blit error: {e:?}"),
            Self::InvalidFramebuffer {
                width,
                height,
                bytes,
            } => {
                write!(
                    f,
                    "invalid NES framebuffer {width}x{height} ({bytes} bytes, expected {FRAME_RGBA_BYTES})"
                )
            }
            Self::InvalidAsciiDimensions { cols, rows } => {
                write!(
                    f,
                    "ASCII dimensions {cols}x{rows} out of bounds ({MIN_ASCII_WIDTH}..={MAX_ASCII_WIDTH} x {MIN_ASCII_HEIGHT}..={MAX_ASCII_HEIGHT})"
                )
            }
        }
    }
}

impl std::error::Error for RenderError {}

impl From<PpuError> for RenderError {
    fn from(value: PpuError) -> Self {
        Self::Ppu(value)
    }
}

/// Snapshot metadata rendered into the sanitized 1-row HUD strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudMetadata<'a> {
    /// Display label for the loaded ROM or demo.
    pub rom_label: &'a str,
    /// Current simulated frame index.
    pub frame: u64,
    /// Current 6502 program counter (`PC`).
    pub pc: u16,
    /// Cumulative NMI count.
    pub nmi_count: u64,
    /// Cumulative IRQ count.
    pub irq_count: u64,
    /// Whether `PPUSTATUS.sprite_0_hit` is currently asserted.
    pub sprite_0_hit: bool,
    /// Live Joypad 1 button bitmask (`A|B|Sel|Start|U|D|L|R`).
    pub pad1_mask: u8,
    /// Canonical SHA-256 digest of the `256x240` RGBA8 frame.
    pub frame_sha256: [u8; 32],
}

/// Allocate a `256x240` RGBA8 [`PixelContainer`] sized for the Ricoh 2C02 frame.
pub fn allocate_nes_framebuffer() -> PixelContainer {
    PixelContainer::from_data(
        SCREEN_WIDTH as u32,
        SCREEN_HEIGHT as u32,
        vec![0u8; FRAME_RGBA_BYTES],
    )
}

/// Blit the current 2C02 frame into `fb` via [`Ppu2C02::ppu_blit_to_rgba_slice`]
/// and return its canonical SHA-256 RGBA digest.
pub fn blit_ppu_and_hash(ppu: &Ppu2C02, fb: &mut PixelContainer) -> Result<[u8; 32], RenderError> {
    if fb.width != SCREEN_WIDTH as u32
        || fb.height != SCREEN_HEIGHT as u32
        || fb.data.len() != FRAME_RGBA_BYTES
    {
        return Err(RenderError::InvalidFramebuffer {
            width: fb.width,
            height: fb.height,
            bytes: fb.data.len(),
        });
    }
    let _ = ppu.ppu_blit_to_rgba_slice(&mut fb.data)?;
    Ok(sha256(&fb.data))
}

/// Validate ASCII viewport bounds (`16..=160` columns x `8..=64` rows).
pub const fn validate_ascii_dimensions(cols: u16, rows: u16) -> Result<(), RenderError> {
    if cols < MIN_ASCII_WIDTH
        || cols > MAX_ASCII_WIDTH
        || rows < MIN_ASCII_HEIGHT
        || rows > MAX_ASCII_HEIGHT
    {
        return Err(RenderError::InvalidAsciiDimensions { cols, rows });
    }
    Ok(())
}

/// Format a 32-byte SHA-256 digest as a 64-character lowercase hex string.
pub fn format_sha256_hex(digest: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for &b in digest {
        let hi = nibble_to_hex((b >> 4) & 0x0F);
        let lo = nibble_to_hex(b & 0x0F);
        out.push(hi);
        out.push(lo);
    }
    out
}

const fn nibble_to_hex(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'a' + (n - 10)) as char,
        _ => '0',
    }
}

/// Sanitize untrusted labels (such as `--nes` filenames) so terminal control
/// characters, ANSI escapes, and newlines can never reach stdout.
pub fn sanitize_hud_label(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    for ch in raw.chars() {
        if out.len() >= max_len {
            break;
        }
        if ch.is_ascii() && (0x20..=0x7E).contains(&(ch as u8)) && ch != '|' {
            out.push(ch);
        } else if !ch.is_ascii_control() && ch != '|' {
            out.push('?');
        }
    }
    if out.is_empty() {
        out.push_str("rom");
    }
    out
}

/// Format the 1-row sanitized HUD strip (`rom | f=N | pc=$XXXX | nmi/irq/s0 | pad | sha`).
pub fn format_hud_strip(hud: &HudMetadata<'_>, cols: u16) -> String {
    let rom = sanitize_hud_label(hud.rom_label, 18);
    let mut sha_short = String::with_capacity(8);
    for &b in &hud.frame_sha256[..4] {
        sha_short.push(nibble_to_hex((b >> 4) & 0x0F));
        sha_short.push(nibble_to_hex(b & 0x0F));
    }
    let s0 = u8::from(hud.sprite_0_hit);
    let raw = format!(
        "{rom} | f={} | pc=${:04X} | {}/{}/{} | pad={:02X} | {sha_short}",
        hud.frame, hud.pc, hud.nmi_count, hud.irq_count, s0, hud.pad1_mask
    );
    let max_cols = cols as usize;
    let mut trimmed = String::with_capacity(max_cols);
    for ch in raw.chars().take(max_cols) {
        trimmed.push(ch);
    }
    trimmed
}

/// Downsample the `256x240` RGBA8 framebuffer into `(cols, rows - 1)` ASCII art
/// using a luminance ramp, followed by a 1-row sanitized HUD strip.
pub fn render_rgba_to_ascii(
    rgba: &[u8],
    cols: u16,
    rows: u16,
    hud: &HudMetadata<'_>,
) -> Result<String, RenderError> {
    validate_ascii_dimensions(cols, rows)?;
    if rgba.len() != FRAME_RGBA_BYTES {
        return Err(RenderError::InvalidFramebuffer {
            width: SCREEN_WIDTH as u32,
            height: SCREEN_HEIGHT as u32,
            bytes: rgba.len(),
        });
    }

    let c = cols as usize;
    let art_rows = (rows as usize).saturating_sub(1);
    let mut out = String::with_capacity((c + 1) * (rows as usize));

    for row in 0..art_rows {
        let y0 = (row * SCREEN_HEIGHT) / art_rows;
        let y1 = (((row + 1) * SCREEN_HEIGHT) / art_rows).max(y0 + 1);
        for col in 0..c {
            let x0 = (col * SCREEN_WIDTH) / c;
            let x1 = (((col + 1) * SCREEN_WIDTH) / c).max(x0 + 1);

            let mut lum_sum: u64 = 0;
            let mut count: u64 = 0;
            for py in y0..y1.min(SCREEN_HEIGHT) {
                let row_base = py * SCREEN_WIDTH * 4;
                for px in x0..x1.min(SCREEN_WIDTH) {
                    let idx = row_base + px * 4;
                    let r = u64::from(rgba[idx]);
                    let g = u64::from(rgba[idx + 1]);
                    let b = u64::from(rgba[idx + 2]);
                    let lum = (299 * r + 587 * g + 114 * b) / 1000;
                    lum_sum += lum;
                    count += 1;
                }
            }
            let avg_lum = lum_sum.checked_div(count).unwrap_or(0).min(255) as usize;
            let ramp_idx = (avg_lum * (LUMINANCE_RAMP.len() - 1)) / 255;
            out.push(LUMINANCE_RAMP[ramp_idx] as char);
        }
        out.push('\n');
    }

    out.push_str(&format_hud_strip(hud, cols));
    Ok(out)
}

/// Format a deterministic single-line 2A03 audio meter report for `--audio-meter`.
pub fn format_audio_meter_line(
    sample_rate_hz: u32,
    total_samples: u64,
    peak_norm: f32,
    rms_norm: f32,
    audio_sha256: &[u8; 32],
) -> String {
    let clamped_peak = if peak_norm.is_finite() {
        peak_norm.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let clamped_rms = if rms_norm.is_finite() {
        rms_norm.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = ((clamped_peak * 16.0).round() as usize).min(16);
    let mut bar = String::with_capacity(18);
    bar.push('[');
    for i in 0..16 {
        bar.push(if i < filled { '#' } else { '-' });
    }
    bar.push(']');
    let sha_hex = format_sha256_hex(audio_sha256);
    format!(
        "audio-meter rate={}Hz samples={} peak={:.4} rms={:.4} {} audio_sha256={}\n",
        sample_rate_hz, total_samples, clamped_peak, clamped_rms, bar, sha_hex
    )
}
