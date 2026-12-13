//! # Presentation & ASCII Viewport Pipeline (`play-3d`)
//!
//! Provides bounded RGBA8 software framebuffer & Z-buffer allocation,
//! deterministic FNV-1a framebuffer hashing, luminance-downsampled 3D ASCII
//! projection, and `paint-vm-ascii` HUD lowering for both `game-labyrinth3d`
//! and `cockpit-hud-paint` (`game-flight-sim`).

use crate::cli::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH};
use game_flight_sim::FlightSimState;
use game_labyrinth3d::{GameStatus, LabyrinthState, RenderMode};
use paint_instructions::{
    PaintBase, PaintInstruction, PaintRect, PaintScene, PaintText, TextAlign,
};
use paint_vm_ascii::{render as render_ascii, AsciiOptions};
use pixel_container::PixelContainer;
use std::fmt;

/// Default ASCII viewport width in character columns.
pub const DEFAULT_ASCII_COLS: usize = 80;

/// Default ASCII viewport height in character rows.
pub const DEFAULT_ASCII_ROWS: usize = 20;

/// Maximum permitted ASCII viewport columns (`CWE-400`).
pub const MAX_ASCII_COLS: usize = 160;

/// Maximum permitted ASCII viewport rows (`CWE-400`).
pub const MAX_ASCII_ROWS: usize = 80;

const LUMINANCE_RAMP: &[u8; 10] = b" .:-=+*#%@";
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Typed errors raised by the presentation and ASCII lowering pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderPipelineError {
    /// Invalid framebuffer or Z-buffer dimensions (`CWE-20` / `CWE-400`).
    InvalidFramebufferDimensions {
        /// Requested or observed width.
        width: u32,
        /// Requested or observed height.
        height: u32,
    },
    /// Invalid ASCII grid dimensions (`CWE-20` / `CWE-400`).
    InvalidAsciiDimensions {
        /// Requested columns.
        cols: usize,
        /// Requested rows.
        rows: usize,
    },
    /// `paint-vm-ascii` rejected an instruction.
    AsciiRender(String),
}

impl fmt::Display for RenderPipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFramebufferDimensions { width, height } => {
                write!(f, "invalid framebuffer dimensions: {width}x{height}")
            }
            Self::InvalidAsciiDimensions { cols, rows } => {
                write!(f, "invalid ASCII dimensions: {cols}x{rows}")
            }
            Self::AsciiRender(msg) => write!(f, "ASCII render error: {msg}"),
        }
    }
}

impl std::error::Error for RenderPipelineError {}

/// Allocate a bounded software RGBA8 [`PixelContainer`] (`1..=1024` x `1..=1024`).
pub fn allocate_framebuffer(
    width: u32,
    height: u32,
) -> Result<PixelContainer, RenderPipelineError> {
    if width == 0 || height == 0 || width > MAX_FRAME_WIDTH || height > MAX_FRAME_HEIGHT {
        return Err(RenderPipelineError::InvalidFramebufferDimensions { width, height });
    }
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(RenderPipelineError::InvalidFramebufferDimensions { width, height })?;
    Ok(PixelContainer::from_data(
        width,
        height,
        vec![0_u8; byte_len],
    ))
}

/// Allocate a bounded `f64` Z-buffer (`width * height` elements initialized to `1.0`).
pub fn allocate_zbuffer(width: u32, height: u32) -> Result<Vec<f64>, RenderPipelineError> {
    if width == 0 || height == 0 || width > MAX_FRAME_WIDTH || height > MAX_FRAME_HEIGHT {
        return Err(RenderPipelineError::InvalidFramebufferDimensions { width, height });
    }
    let px_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or(RenderPipelineError::InvalidFramebufferDimensions { width, height })?;
    Ok(vec![1.0_f64; px_count])
}

/// Validate that `fb` has bounded dimensions and exact `width * height * 4` byte length.
pub fn validate_framebuffer(fb: &PixelContainer) -> Result<(usize, usize), RenderPipelineError> {
    if fb.width == 0 || fb.height == 0 || fb.width > MAX_FRAME_WIDTH || fb.height > MAX_FRAME_HEIGHT
    {
        return Err(RenderPipelineError::InvalidFramebufferDimensions {
            width: fb.width,
            height: fb.height,
        });
    }
    let w = fb.width as usize;
    let h = fb.height as usize;
    let expected = w.checked_mul(h).and_then(|px| px.checked_mul(4)).ok_or(
        RenderPipelineError::InvalidFramebufferDimensions {
            width: fb.width,
            height: fb.height,
        },
    )?;
    if fb.data.len() != expected {
        return Err(RenderPipelineError::InvalidFramebufferDimensions {
            width: fb.width,
            height: fb.height,
        });
    }
    Ok((w, h))
}

/// Deterministic 64-bit FNV-1a hash over an arbitrary byte slice.
pub fn fnv1a_bytes(data: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Downsample an RGBA8 [`PixelContainer`] into bounded luminance-mapped ASCII art.
pub fn downsample_framebuffer_ascii(
    fb: &PixelContainer,
    cols: usize,
    rows: usize,
) -> Result<String, RenderPipelineError> {
    let (w, h) = validate_framebuffer(fb)?;
    if cols == 0 || rows == 0 || cols > MAX_ASCII_COLS || rows > MAX_ASCII_ROWS {
        return Err(RenderPipelineError::InvalidAsciiDimensions { cols, rows });
    }

    let mut out = String::with_capacity(rows.saturating_mul(cols + 1));
    for r in 0..rows {
        let py = (r.saturating_mul(h) + h / 2) / rows;
        let py_clamped = py.min(h - 1);
        for c in 0..cols {
            let px = (c.saturating_mul(w) + w / 2) / cols;
            let px_clamped = px.min(w - 1);
            let idx = (py_clamped * w + px_clamped) * 4;
            let lum = if let Some(rgba) = fb.data.get(idx..idx + 4) {
                ((77_u32 * u32::from(rgba[0])
                    + 150_u32 * u32::from(rgba[1])
                    + 29_u32 * u32::from(rgba[2]))
                    >> 8) as usize
            } else {
                0
            };
            let ramp_idx = (lum * (LUMINANCE_RAMP.len() - 1)) / 255;
            out.push(char::from(LUMINANCE_RAMP[ramp_idx]));
        }
        if r + 1 < rows {
            out.push('\n');
        }
    }
    Ok(out)
}

/// Lower a `cockpit-hud-paint` [`PaintScene`] into a `paint-vm-ascii`-compatible
/// [`PaintScene`] containing only `Rect` and `Text` instructions.
///
/// `paint-vm-ascii` rejects `Line`, `Ellipse`, and `Path` instructions; this
/// adapter preserves all HUD readouts (`Text`) and annunciator alert boxes
/// while safely skipping opaque full-frame fills and non-rect vector paths.
pub fn lower_hud_scene_for_ascii(hud_scene: &PaintScene) -> PaintScene {
    let safe_w = if hud_scene.width.is_finite() && hud_scene.width >= 64.0 {
        hud_scene.width.min(8192.0)
    } else {
        320.0
    };
    let safe_h = if hud_scene.height.is_finite() && hud_scene.height >= 64.0 {
        hud_scene.height.min(8192.0)
    } else {
        200.0
    };

    let mut instructions = Vec::with_capacity(hud_scene.instructions.len());
    for instr in &hud_scene.instructions {
        match instr {
            PaintInstruction::Text(t) => {
                if t.x.is_finite() && t.y.is_finite() && !t.text.trim().is_empty() {
                    instructions.push(PaintInstruction::Text(t.clone()));
                }
            }
            PaintInstruction::Rect(r) => {
                let is_large_bg = r.width >= safe_w * 0.45 && r.height >= safe_h * 0.45;
                let id_is_annunciator = r
                    .base
                    .id
                    .as_deref()
                    .is_some_and(|id| id.contains("ann_") && id.contains("box"));
                if !is_large_bg
                    && id_is_annunciator
                    && r.x.is_finite()
                    && r.y.is_finite()
                    && r.width.is_finite()
                    && r.height.is_finite()
                    && r.width > 0.0
                    && r.height > 0.0
                {
                    instructions.push(PaintInstruction::Rect(r.clone()));
                }
            }
            _ => {}
        }
    }

    PaintScene {
        width: safe_w,
        height: safe_h,
        background: hud_scene.background.clone(),
        instructions,
        id: hud_scene.id.clone(),
        metadata: None,
    }
}

/// Render a [`PaintScene`] via `paint-vm-ascii` using bounded cell scales.
pub fn render_paint_scene_ascii(
    scene: &PaintScene,
    options: AsciiOptions,
) -> Result<String, RenderPipelineError> {
    if options.scale_x == 0 || options.scale_y == 0 {
        return Err(RenderPipelineError::InvalidAsciiDimensions {
            cols: options.scale_x as usize,
            rows: options.scale_y as usize,
        });
    }
    render_ascii(scene, options).map_err(|e| RenderPipelineError::AsciiRender(format!("{e:?}")))
}

/// Render the Labyrinth 3D ASCII presentation: luminance-downsampled 3D viewport
/// followed by a `paint-vm-ascii`-rendered status strip.
pub fn render_labyrinth_ascii(
    fb: &PixelContainer,
    state: &LabyrinthState,
    mode: RenderMode,
) -> Result<String, RenderPipelineError> {
    let viewport = downsample_framebuffer_ascii(fb, DEFAULT_ASCII_COLS, DEFAULT_ASCII_ROWS)?;
    let status_label = match state.status {
        GameStatus::Playing => "PLAY",
        GameStatus::Won => "WON",
        GameStatus::Lost => "LOST",
    };
    let mode_label = match mode {
        RenderMode::Raycast25D => "RAYCAST25D",
        RenderMode::Software3D => "SOFTWARE3D",
    };

    let hud_line = format!(
        "LABYRINTH3D [{}] {} HP:{}/{} SCORE:{} KEYS:{:#04x} POS:({:.1},{:.1})",
        mode_label,
        status_label,
        state.player.hp,
        state.player.max_hp,
        state.player.score,
        state.player.key_mask,
        state.player.x,
        state.player.y,
    );

    let scene = PaintScene {
        width: 80.0,
        height: 2.0,
        background: "#000000".to_string(),
        instructions: vec![
            PaintInstruction::Rect(PaintRect::filled(0.0, 0.0, 79.0, 0.0, "#38bdf8")),
            PaintInstruction::Text(PaintText {
                base: PaintBase::default(),
                x: 0.0,
                y: 1.0,
                text: hud_line,
                font_ref: None,
                font_size: 12.0,
                fill: Some("#f8fafc".to_string()),
                text_align: Some(TextAlign::Left),
            }),
        ],
        id: Some("labyrinth-ascii-hud".to_string()),
        metadata: None,
    };

    let hud_ascii = render_paint_scene_ascii(
        &scene,
        AsciiOptions {
            scale_x: 1,
            scale_y: 1,
        },
    )?;

    Ok(format!("{viewport}\n{hud_ascii}"))
}

/// Render the Flight Simulator ASCII presentation: luminance-downsampled 3D terrain
/// viewport combined with the `cockpit-hud-paint` `PaintScene` lowered through `paint-vm-ascii`.
pub fn render_flight_ascii(
    fb: &PixelContainer,
    hud_scene: &PaintScene,
    state: &FlightSimState,
) -> Result<String, RenderPipelineError> {
    let terrain_view = downsample_framebuffer_ascii(fb, DEFAULT_ASCII_COLS, 14)?;
    let ascii_scene = lower_hud_scene_for_ascii(hud_scene);
    let scale_x = ((ascii_scene.width / 80.0).ceil() as u32).max(1);
    let scale_y = ((ascii_scene.height / 14.0).ceil() as u32).max(1);
    let hud_ascii = render_paint_scene_ascii(&ascii_scene, AsciiOptions { scale_x, scale_y })?;

    let status_line = format!(
        "FLIGHTSIM phase={:?} tick={} agl={:.1}m fuel={:.2}kg tas={:.1}m/s",
        state.phase,
        state.tick,
        state.last_agl_m,
        state.fuel_kg,
        state.last_air_data.true_airspeed_mps,
    );

    if hud_ascii.trim().is_empty() {
        Ok(format!("{terrain_view}\n{status_line}"))
    } else {
        Ok(format!("{terrain_view}\n{hud_ascii}\n{status_line}"))
    }
}
