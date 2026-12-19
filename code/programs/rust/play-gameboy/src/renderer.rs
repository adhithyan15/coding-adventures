//! Framebuffer blitting, SHA-256 frame digests, luminance ASCII downsampling,
//! sanitized 1-row HUD strips, and DMG stereo audio meter formatting.

use coding_adventures_sha256::sha256;
use pixel_container::PixelContainer;
use sim_gameboy_ppu::{
    GameBoyPpu, GameBoyPpuError, Palette, FRAME_PIXEL_COUNT, LCD_HEIGHT, LCD_WIDTH,
};
use std::fmt;

/// Total RGBA8 byte size of one `160x144` DMG LCD framebuffer (`92_160`).
pub const FRAME_RGBA_BYTES: usize = FRAME_PIXEL_COUNT * 4;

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
    /// Underlying `sim-gameboy-ppu` blit error.
    Ppu(GameBoyPpuError),
    /// Framebuffer dimensions or backing length did not match `160x144` RGBA8.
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
            Self::Ppu(e) => write!(f, "PPU blit error: {e}"),
            Self::InvalidFramebuffer {
                width,
                height,
                bytes,
            } => {
                write!(
                    f,
                    "invalid DMG framebuffer {width}x{height} ({bytes} bytes, expected {FRAME_RGBA_BYTES})"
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

impl From<GameBoyPpuError> for RenderError {
    fn from(value: GameBoyPpuError) -> Self {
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
    /// Current SM83 program counter (`PC`).
    pub pc: u16,
    /// Cumulative VBlank IRQ dispatches (`$0040`).
    pub vblank_count: u64,
    /// Cumulative STAT IRQ dispatches (`$0048`).
    pub stat_count: u64,
    /// Cumulative Timer IRQ dispatches (`$0050`).
    pub timer_count: u64,
    /// Live Joypad bitmask (`Start|Sel|B|A|D|U|L|R`).
    pub pad_mask: u8,
    /// Canonical SHA-256 digest of the `160x144` RGBA8 frame.
    pub frame_sha256: [u8; 32],
}

/// Allocate a `160x144` RGBA8 [`PixelContainer`] sized for the DMG LCD frame.
pub fn allocate_gb_framebuffer() -> PixelContainer {
    PixelContainer::from_data(
        u32::from(LCD_WIDTH),
        u32::from(LCD_HEIGHT),
        vec![0u8; FRAME_RGBA_BYTES],
    )
}

/// Blit the current DMG PPU frame into `fb` using `palette` (zero heap allocations)
/// and return its canonical SHA-256 RGBA digest.
pub fn blit_ppu_and_hash(
    ppu: &GameBoyPpu,
    palette: &Palette,
    fb: &mut PixelContainer,
) -> Result<[u8; 32], RenderError> {
    if fb.width != u32::from(LCD_WIDTH)
        || fb.height != u32::from(LCD_HEIGHT)
        || fb.data.len() != FRAME_RGBA_BYTES
    {
        return Err(RenderError::InvalidFramebuffer {
            width: fb.width,
            height: fb.height,
            bytes: fb.data.len(),
        });
    }
    let _ = ppu.ppu_blit_with_palette(palette, fb)?;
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

/// Sanitize untrusted labels (such as `--gb` filenames) so terminal control
/// characters, ANSI escapes, pipes, and newlines can never reach stdout.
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

/// Format the 1-row sanitized HUD strip (`rom | f=N | pc=$XXXX | vb/st/tm | pad=XX | sha`).
pub fn format_hud_strip(hud: &HudMetadata<'_>, cols: u16) -> String {
    let rom = sanitize_hud_label(hud.rom_label, 18);
    let mut sha_short = String::with_capacity(8);
    for &b in &hud.frame_sha256[..4] {
        sha_short.push(nibble_to_hex((b >> 4) & 0x0F));
        sha_short.push(nibble_to_hex(b & 0x0F));
    }
    let raw = format!(
        "{rom} | f={} | pc=${:04X} | {}/{}/{} | pad={:02X} | {sha_short}",
        hud.frame, hud.pc, hud.vblank_count, hud.stat_count, hud.timer_count, hud.pad_mask
    );
    let max_cols = cols as usize;
    let mut trimmed = String::with_capacity(max_cols);
    for ch in raw.chars().take(max_cols) {
        trimmed.push(ch);
    }
    trimmed
}

/// Downsample the `160x144` RGBA8 framebuffer into `(cols, rows - 1)` ASCII art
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
            width: u32::from(LCD_WIDTH),
            height: u32::from(LCD_HEIGHT),
            bytes: rgba.len(),
        });
    }

    let c = cols as usize;
    let art_rows = (rows as usize).saturating_sub(1);
    let scr_w = usize::from(LCD_WIDTH);
    let scr_h = usize::from(LCD_HEIGHT);
    let mut out = String::with_capacity((c + 1) * (rows as usize));

    for row in 0..art_rows {
        let y0 = (row * scr_h) / art_rows;
        let y1 = (((row + 1) * scr_h) / art_rows).max(y0 + 1);
        for col in 0..c {
            let x0 = (col * scr_w) / c;
            let x1 = (((col + 1) * scr_w) / c).max(x0 + 1);

            let mut lum_sum: u64 = 0;
            let mut count: u64 = 0;
            for py in y0..y1.min(scr_h) {
                let row_base = py * scr_w * 4;
                for px in x0..x1.min(scr_w) {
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

/// Format a deterministic single-line DMG stereo audio meter report for `--audio-meter`.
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
