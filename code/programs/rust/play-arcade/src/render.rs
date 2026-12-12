//! # Presentation & Audio Mixing Pipeline (`play-arcade`)
//!
//! Bridges each game's retained-mode `SpriteQuad` / `PaintScene` output and
//! `SfxBank<4>` audio output into:
//!
//! 1. **ASCII Viewport (`paint-vm-ascii`)** for terminal / scripted output.
//! 2. **Software RGBA Framebuffer (`pixel-container`)** for native `window-core`
//!    presentation and deterministic frame-hash verification.
//! 3. **Deterministic PCM Audio Mixing (`audio-mixer-realtime` + `pcm-audio`)**
//!    draining per-frame `PcmRingBuffer` samples through `RealtimeMixerState`
//!    and validating `PcmAudio` interchange.

use crate::cli::ArcadeTitle;
use audio_mixer_realtime::{
    export_to_pcm_audio, mix_channels_into, MixerError, PcmRingBuffer, RealtimeMixerState,
    VoiceSlot, UNITY_GAIN_Q16,
};
use paint_batch_tiles::PaintScene;
use paint_instructions::{PaintInstruction, PaintRect};
use paint_vm_ascii::{render as render_ascii, AsciiOptions};
use pcm_audio::PcmAudio;
use pixel_container::PixelContainer;
use std::fmt;

/// Default PCM audio sample rate in Hz (`44_100`).
pub const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Capacity in samples of the SPSC staging ring buffer (`4_096`).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Maximum PCM samples rendered per frame (`768` >= `44_100 / 60 = 735`).
pub const MAX_AUDIO_FRAME_SAMPLES: usize = 768;

/// FNV-1a 64-bit offset basis for deterministic presentation/audio digests.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Errors raised by the presentation or audio mixing pipeline.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderPipelineError {
    /// `paint-vm-ascii` rejected an unsupported instruction.
    AsciiRender(String),
    /// Invalid framebuffer dimensions (`CWE-20` / `CWE-400`).
    InvalidFramebufferDimensions {
        /// Requested framebuffer width.
        width: u32,
        /// Requested framebuffer height.
        height: u32,
    },
    /// Real-time audio mixer or PCM container error.
    Mixer(MixerError),
}

impl fmt::Display for RenderPipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AsciiRender(msg) => write!(f, "ASCII render error: {msg}"),
            Self::InvalidFramebufferDimensions { width, height } => {
                write!(f, "invalid framebuffer dimensions: {width}x{height}")
            }
            Self::Mixer(e) => write!(f, "audio mixer error: {e}"),
        }
    }
}

impl std::error::Error for RenderPipelineError {}

impl From<MixerError> for RenderPipelineError {
    fn from(value: MixerError) -> Self {
        Self::Mixer(value)
    }
}

/// Logical framebuffer dimensions and ASCII cell scale for an [`ArcadeTitle`].
pub const fn title_viewport_spec(title: ArcadeTitle) -> (u32, u32, AsciiOptions) {
    match title {
        ArcadeTitle::Pong | ArcadeTitle::Breakout => (
            800,
            600,
            AsciiOptions {
                scale_x: 16,
                scale_y: 25,
            },
        ),
        ArcadeTitle::MonsterRpg => (
            240,
            160,
            AsciiOptions {
                scale_x: 6,
                scale_y: 8,
            },
        ),
    }
}

/// Lower a [`PaintScene`] into a terminal-friendly ASCII string via `paint-vm-ascii`.
pub fn render_scene_ascii(
    scene: &PaintScene,
    options: AsciiOptions,
) -> Result<String, RenderPipelineError> {
    render_ascii(scene, options).map_err(|e| RenderPipelineError::AsciiRender(format!("{e:?}")))
}

/// Allocate a software RGBA8 [`PixelContainer`] matching the title's logical dimensions.
///
/// Enforces strict dimension bounds (`1..=4096`) to prevent `usize` overflow or
/// allocation bombs (`CWE-190` / `CWE-400`).
pub fn allocate_framebuffer(
    width: u32,
    height: u32,
) -> Result<PixelContainer, RenderPipelineError> {
    if width == 0 || height == 0 || width > 4_096 || height > 4_096 {
        return Err(RenderPipelineError::InvalidFramebufferDimensions { width, height });
    }
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(RenderPipelineError::InvalidFramebufferDimensions { width, height })?;
    Ok(PixelContainer::from_data(
        width,
        height,
        vec![0u8; byte_len],
    ))
}

/// Rasterize a [`PaintScene`] (`background` + `Rect` instructions) into a caller-owned
/// [`PixelContainer`] software RGBA8 framebuffer without reallocating.
///
/// Computes and returns the deterministic 64-bit FNV-1a digest of the RGBA buffer.
pub fn rasterize_scene_into_framebuffer(
    scene: &PaintScene,
    fb: &mut PixelContainer,
) -> Result<u64, RenderPipelineError> {
    let expected_bytes = (fb.width as usize)
        .checked_mul(fb.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(RenderPipelineError::InvalidFramebufferDimensions {
            width: fb.width,
            height: fb.height,
        })?;
    if fb.width == 0 || fb.height == 0 || fb.data.len() != expected_bytes {
        return Err(RenderPipelineError::InvalidFramebufferDimensions {
            width: fb.width,
            height: fb.height,
        });
    }

    let bg = parse_css_hex_rgba(&scene.background, [0, 0, 0, 255]);
    for px in fb.data.as_chunks_mut::<4>().0 {
        *px = bg;
    }

    let scale_x = if scene.width.is_finite() && scene.width > 0.0 {
        f64::from(fb.width) / scene.width
    } else {
        1.0
    };
    let scale_y = if scene.height.is_finite() && scene.height > 0.0 {
        f64::from(fb.height) / scene.height
    } else {
        1.0
    };

    for instr in &scene.instructions {
        if let PaintInstruction::Rect(rect) = instr {
            rasterize_rect(rect, scale_x, scale_y, fb);
        }
    }

    Ok(fnv1a_bytes(&fb.data))
}

fn rasterize_rect(rect: &PaintRect, scale_x: f64, scale_y: f64, fb: &mut PixelContainer) {
    if !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
        || rect.width <= 0.0
        || rect.height <= 0.0
    {
        return;
    }

    let Some(fill_str) = rect.fill.as_deref() else {
        return;
    };
    let trimmed = fill_str.trim();
    if trimmed.is_empty() || trimmed == "none" || trimmed == "transparent" {
        return;
    }
    let color = parse_css_hex_rgba(trimmed, [255, 255, 255, 255]);

    let x0_f = (rect.x * scale_x).floor();
    let y0_f = (rect.y * scale_y).floor();
    let x1_f = ((rect.x + rect.width) * scale_x).ceil();
    let y1_f = ((rect.y + rect.height) * scale_y).ceil();

    let max_w = f64::from(fb.width);
    let max_h = f64::from(fb.height);

    let x0 = clamp_f64_to_u32(x0_f, 0.0, max_w);
    let y0 = clamp_f64_to_u32(y0_f, 0.0, max_h);
    let x1 = clamp_f64_to_u32(x1_f, 0.0, max_w);
    let y1 = clamp_f64_to_u32(y1_f, 0.0, max_h);

    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let stride = fb.width as usize * 4;
    for y in y0..y1 {
        let row_start = y as usize * stride;
        for x in x0..x1 {
            let idx = row_start + x as usize * 4;
            if let Some(dst) = fb.data.get_mut(idx..idx + 4) {
                dst.copy_from_slice(&color);
            }
        }
    }
}

fn clamp_f64_to_u32(val: f64, min_v: f64, max_v: f64) -> u32 {
    if !val.is_finite() || val <= min_v {
        return 0;
    }
    if val >= max_v {
        return max_v as u32;
    }
    val as u32
}

/// Parse `#RGB` or `#RRGGBB` CSS hex colors safely without panicking.
pub fn parse_css_hex_rgba(spec: &str, fallback: [u8; 4]) -> [u8; 4] {
    let trimmed = spec.trim();
    let Some(hex) = trimmed.strip_prefix('#') else {
        return fallback;
    };
    let bytes = hex.as_bytes();
    if bytes.len() == 6 {
        let r = parse_hex_pair(bytes[0], bytes[1]);
        let g = parse_hex_pair(bytes[2], bytes[3]);
        let b = parse_hex_pair(bytes[4], bytes[5]);
        if let (Some(r), Some(g), Some(b)) = (r, g, b) {
            return [r, g, b, 255];
        }
    } else if bytes.len() == 3 {
        let r = parse_hex_nibble(bytes[0]);
        let g = parse_hex_nibble(bytes[1]);
        let b = parse_hex_nibble(bytes[2]);
        if let (Some(r), Some(g), Some(b)) = (r, g, b) {
            return [r * 17, g * 17, b * 17, 255];
        }
    }
    fallback
}

fn parse_hex_pair(hi: u8, lo: u8) -> Option<u8> {
    let h = parse_hex_nibble(hi)?;
    let l = parse_hex_nibble(lo)?;
    Some((h << 4) | l)
}

const fn parse_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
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

/// Deterministic 64-bit FNV-1a mix for a slice of 16-bit PCM samples.
pub fn fnv1a_mix_pcm16(mut hash: u64, samples: &[i16]) -> u64 {
    for &sample in samples {
        let le = sample.to_le_bytes();
        hash ^= u64::from(le[0]);
        hash = hash.wrapping_mul(FNV_PRIME);
        hash ^= u64::from(le[1]);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Stateful deterministic PCM audio staging and mixing pipeline.
pub struct AudioPipeline {
    /// Staging SPSC ring buffer filled by each game's `render_*_audio_into`.
    pub ring: PcmRingBuffer<AUDIO_RING_CAPACITY>,
    /// Real-time fixed-point mixer state.
    pub mixer: RealtimeMixerState,
    /// Reusable scratch buffer for `SfxBank` synthesis.
    scratch: [i16; MAX_AUDIO_FRAME_SAMPLES],
    /// Reusable pop buffer drained from `ring`.
    ring_pop: [i16; MAX_AUDIO_FRAME_SAMPLES],
    /// Reusable output buffer produced by `mix_channels_into`.
    mixed_out: [i16; MAX_AUDIO_FRAME_SAMPLES],
    /// Cumulative number of PCM samples mixed across the session.
    pub total_samples_mixed: u64,
    /// Cumulative FNV-1a digest over all mixed PCM16 samples.
    pub audio_digest_fnv1a: u64,
}

impl AudioPipeline {
    /// Construct a new [`AudioPipeline`] at [`DEFAULT_AUDIO_SAMPLE_RATE_HZ`].
    pub fn new(sample_rate_hz: u32) -> Result<Self, RenderPipelineError> {
        let mixer = RealtimeMixerState::new(sample_rate_hz)?;
        Ok(Self {
            ring: PcmRingBuffer::empty(),
            mixer,
            scratch: [0i16; MAX_AUDIO_FRAME_SAMPLES],
            ring_pop: [0i16; MAX_AUDIO_FRAME_SAMPLES],
            mixed_out: [0i16; MAX_AUDIO_FRAME_SAMPLES],
            total_samples_mixed: 0,
            audio_digest_fnv1a: FNV_OFFSET_BASIS,
        })
    }

    /// Compute the bounded mono sample count for one display frame at `refresh_hz`.
    pub fn samples_for_refresh_hz(&self, refresh_hz: u16) -> usize {
        let hz = u32::from(refresh_hz.max(1));
        let count = (self.mixer.sample_rate_hz / hz) as usize;
        count.clamp(1, MAX_AUDIO_FRAME_SAMPLES)
    }

    /// Borrow a mutable scratch buffer of `sample_count` (clamped to [`MAX_AUDIO_FRAME_SAMPLES`]).
    pub fn split_ring_and_scratch(
        &mut self,
        sample_count: usize,
    ) -> (&mut PcmRingBuffer<AUDIO_RING_CAPACITY>, &mut [i16]) {
        let capped = sample_count.min(MAX_AUDIO_FRAME_SAMPLES);
        (&mut self.ring, &mut self.scratch[..capped])
    }

    /// Drain staged ring samples through [`mix_channels_into`], updating session totals.
    pub fn drain_and_mix_frame(&mut self) -> Result<usize, RenderPipelineError> {
        let popped = self.ring.pop_slice(&mut self.ring_pop);
        if popped == 0 {
            return Ok(0);
        }

        self.mixer.slots[0] = VoiceSlot {
            active: true,
            voice_id: 1,
            priority: 255,
            cursor: 0,
            gain_q16: UNITY_GAIN_Q16,
            pan_q16: 0,
            pitch_step_q16: UNITY_GAIN_Q16,
            phase_q16: 0,
            looping: false,
        };

        let src_slice = &self.ring_pop[..popped];
        let out_slice = &mut self.mixed_out[..popped];
        let mixed = mix_channels_into(&mut self.mixer, &[src_slice], out_slice)?;

        self.total_samples_mixed = self.total_samples_mixed.saturating_add(mixed as u64);
        self.audio_digest_fnv1a = fnv1a_mix_pcm16(self.audio_digest_fnv1a, &out_slice[..mixed]);
        Ok(mixed)
    }

    /// Export the most recently mixed frame slice as a [`PcmAudio`] container.
    pub fn last_mixed_pcm_audio(
        &self,
        sample_count: usize,
    ) -> Result<PcmAudio, RenderPipelineError> {
        let capped = sample_count.min(MAX_AUDIO_FRAME_SAMPLES);
        export_to_pcm_audio(&self.mixed_out[..capped], self.mixer.sample_rate_hz)
            .map_err(RenderPipelineError::Mixer)
    }
}
