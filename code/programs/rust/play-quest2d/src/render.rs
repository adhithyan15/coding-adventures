//! # Decoupled 320x180 Software Rasterizer, ASCII Renderer & Audio Pipeline (`play-quest2d`)
//!
//! Strictly consumes **only** [`game_render_list::FinalizedFrame`] (plus
//! [`VerifiedAssets`]) to drive `sprite-oam`, `palette-indexed`, and
//! `pixel-container`. Never reads simulation internals during frame rasterization.

use crate::assets::{
    quest_counters, VerifiedAssets, BG_TILE_COUNT, ENTITY_SHEET_ID, FONT_GLYPH_BYTES,
    FONT_GLYPH_COUNT, FONT_SHEET_ID, SPRITE_COUNT, TILE_BYTES, TILE_PX,
};
use crate::sim::{
    ActorKind, QuestWorld, SFX_DIALOGUE, SFX_HIT, SFX_SHARD, SFX_SLASH, SFX_VICTORY, VIEW_H, VIEW_W,
};
use arcade_sfx::{
    mix_bank_into, AdsrEnvelope, SfxBank, SfxError, SfxPatch, Waveform, DUTY_25_PERCENT,
    DUTY_50_PERCENT, UNITY_GAIN_Q16,
};
use audio_mixer_realtime::{
    export_to_pcm_audio, mix_channels_into, MixerError, PcmRingBuffer, RealtimeMixerState,
    VoiceSlot, UNITY_GAIN_Q16 as MIXER_UNITY_Q16,
};
use core::fmt;
use game_render_list::{DrawCommand, FinalizedFrame, IntRect, MAX_CLIP_DEPTH};
use paint_instructions::{PaintBase, PaintInstruction, PaintScene, PaintText, TextAlign};
use paint_vm_ascii::{render as render_ascii, AsciiOptions};
use palette_indexed::{
    blit_indexed_to_container, packed_row_len, BitDepth, BlitOptions, IndexedImage, PaletteError,
};
use pcm_audio::PcmAudio;
use pixel_container::PixelContainer;
use sprite_oam::{OamError, OamTable, OAM_SLOTS};

/// Default PCM audio sample rate (`44_100` Hz).
pub const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Staging SPSC audio ring capacity (`4_096` samples).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Maximum PCM samples rendered per display frame (`768 >= 44_100 / 60`).
pub const MAX_AUDIO_FRAME_SAMPLES: usize = 768;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Errors raised by rasterizer, ASCII renderer, or audio pipeline.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderError {
    /// `palette-indexed` error.
    Palette(PaletteError),
    /// `sprite-oam` error.
    Oam(OamError),
    /// `paint-vm-ascii` error.
    Ascii(String),
    /// `arcade-sfx` or `audio-mixer-realtime` error.
    Audio(String),
    /// Viewport dimensions did not match `320x180`.
    InvalidViewport(u16, u16),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Palette(e) => write!(f, "palette error: {e}"),
            Self::Oam(e) => write!(f, "oam error: {e}"),
            Self::Ascii(msg) => write!(f, "ascii render error: {msg}"),
            Self::Audio(msg) => write!(f, "audio error: {msg}"),
            Self::InvalidViewport(w, h) => write!(f, "unexpected viewport {w}x{h}"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<PaletteError> for RenderError {
    fn from(v: PaletteError) -> Self {
        Self::Palette(v)
    }
}
impl From<OamError> for RenderError {
    fn from(v: OamError) -> Self {
        Self::Oam(v)
    }
}
impl From<MixerError> for RenderError {
    fn from(v: MixerError) -> Self {
        Self::Audio(v.to_string())
    }
}
impl From<SfxError> for RenderError {
    fn from(v: SfxError) -> Self {
        Self::Audio(v.to_string())
    }
}

/// Decoupled `320x180` software rasterizer driven exclusively by `&FinalizedFrame`.
pub struct HostRasterizer {
    fb: PixelContainer,
    oam: OamTable,
    clip_stack: Vec<IntRect>,
}

impl Default for HostRasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl HostRasterizer {
    /// Creates a new `320x180` software rasterizer.
    pub fn new() -> Self {
        Self {
            fb: PixelContainer::new(u32::from(VIEW_W), u32::from(VIEW_H)),
            oam: OamTable::blank_table(),
            clip_stack: Vec::with_capacity(MAX_CLIP_DEPTH + 1),
        }
    }

    /// Borrow the most recently rasterized `320x180` RGBA8 framebuffer.
    pub const fn framebuffer(&self) -> &PixelContainer {
        &self.fb
    }

    /// Returns the number of OAM slots available.
    pub const fn oam_capacity(&self) -> usize {
        let _ = &self.oam;
        OAM_SLOTS
    }

    /// Rasterizes `frame` into the `320x180` framebuffer and returns its FNV-1a hash.
    pub fn rasterize(
        &mut self,
        frame: &FinalizedFrame<'_>,
        assets: &VerifiedAssets,
    ) -> Result<u64, RenderError> {
        if frame.viewport_w() != VIEW_W || frame.viewport_h() != VIEW_H {
            return Err(RenderError::InvalidViewport(
                frame.viewport_w(),
                frame.viewport_h(),
            ));
        }

        self.clip_stack.clear();
        self.clip_stack.push(IntRect::new(0, 0, VIEW_W, VIEW_H));

        for item in frame.items() {
            match item.command {
                DrawCommand::Clear { color_rgba } => {
                    let [r, g, b, a] = color_rgba.to_be_bytes();
                    for chunk in self.fb.data.chunks_mut(4) {
                        chunk.copy_from_slice(&[r, g, b, a]);
                    }
                }
                DrawCommand::PushClip { rect } => {
                    let top = *self
                        .clip_stack
                        .last()
                        .unwrap_or(&IntRect::new(0, 0, VIEW_W, VIEW_H));
                    let inter = intersect_rect(top, rect);
                    if self.clip_stack.len() <= MAX_CLIP_DEPTH {
                        self.clip_stack.push(inter);
                    }
                }
                DrawCommand::PopClip => {
                    if self.clip_stack.len() > 1 {
                        self.clip_stack.pop();
                    }
                }
                DrawCommand::FillRect { rect, color_rgba } => {
                    let clip = *self
                        .clip_stack
                        .last()
                        .unwrap_or(&IntRect::new(0, 0, VIEW_W, VIEW_H));
                    let clipped = intersect_rect(clip, rect);
                    fill_rect_blended(&mut self.fb, clipped, color_rgba);
                }
                DrawCommand::Line { .. } => {}
                DrawCommand::TileSpan {
                    palette_bank,
                    dst_x,
                    dst_y,
                    tile_index,
                    flip_flags,
                    ..
                } => {
                    let tid = (tile_index as usize).min(BG_TILE_COUNT - 1);
                    let row_len = packed_row_len(BitDepth::Bpp4, TILE_PX)?;
                    let slice = &assets.world_tiles_4bpp[tid * TILE_BYTES..(tid + 1) * TILE_BYTES];
                    let img = IndexedImage::view(BitDepth::Bpp4, TILE_PX, TILE_PX, row_len, slice)?;
                    let pal = assets
                        .region_palettes
                        .get(usize::from(palette_bank))
                        .unwrap_or(&assets.region_palettes[0]);
                    let opts = BlitOptions {
                        color0_transparent: false,
                        h_flip: (flip_flags & 1) != 0,
                        v_flip: (flip_flags & 2) != 0,
                    };
                    let _ = blit_indexed_to_container(&img, pal, opts, &mut self.fb, dst_x, dst_y)?;
                }
                DrawCommand::Sprite {
                    sheet_id,
                    frame_index,
                    dst_x,
                    dst_y,
                    flip_flags,
                    palette_bank,
                    tint_rgba,
                    ..
                } => {
                    if sheet_id == FONT_SHEET_ID {
                        let gidx = (frame_index as usize).min(FONT_GLYPH_COUNT - 1);
                        let slice = &assets.font_8x8_4bpp
                            [gidx * FONT_GLYPH_BYTES..(gidx + 1) * FONT_GLYPH_BYTES];
                        blit_font_glyph_8x8(&mut self.fb, slice, dst_x, dst_y, tint_rgba);
                    } else if sheet_id == ENTITY_SHEET_ID {
                        let sid = (frame_index as usize).min(SPRITE_COUNT - 1);
                        let row_len = packed_row_len(BitDepth::Bpp4, TILE_PX)?;
                        let slice =
                            &assets.entity_sprites_4bpp[sid * TILE_BYTES..(sid + 1) * TILE_BYTES];
                        let img =
                            IndexedImage::view(BitDepth::Bpp4, TILE_PX, TILE_PX, row_len, slice)?;
                        let pal = assets
                            .sprite_palettes
                            .get(usize::from(palette_bank))
                            .unwrap_or(&assets.sprite_palettes[0]);
                        let opts = BlitOptions {
                            color0_transparent: true,
                            h_flip: (flip_flags & 1) != 0,
                            v_flip: (flip_flags & 2) != 0,
                        };
                        let _ =
                            blit_indexed_to_container(&img, pal, opts, &mut self.fb, dst_x, dst_y)?;
                    }
                }
            }
        }

        Ok(fnv1a_bytes(&self.fb.data))
    }
}

fn intersect_rect(a: IntRect, b: IntRect) -> IntRect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let ax1 = a.x.saturating_add(i32::from(a.width));
    let ay1 = a.y.saturating_add(i32::from(a.height));
    let bx1 = b.x.saturating_add(i32::from(b.width));
    let by1 = b.y.saturating_add(i32::from(b.height));
    let x1 = ax1.min(bx1);
    let y1 = ay1.min(by1);
    let w = x1.saturating_sub(x0).clamp(0, i32::from(u16::MAX)) as u16;
    let h = y1.saturating_sub(y0).clamp(0, i32::from(u16::MAX)) as u16;
    IntRect::new(x0, y0, w, h)
}

fn fill_rect_blended(fb: &mut PixelContainer, rect: IntRect, color_rgba: u32) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let [sr, sg, sb, sa] = color_rgba.to_be_bytes();
    if sa == 0 {
        return;
    }
    let w_lim = fb.width as i32;
    let h_lim = fb.height as i32;
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.x.saturating_add(i32::from(rect.width)).min(w_lim);
    let y1 = rect.y.saturating_add(i32::from(rect.height)).min(h_lim);

    for y in y0..y1 {
        for x in x0..x1 {
            let off = ((y * w_lim + x) as usize) * 4;
            if let Some(px) = fb.data.get_mut(off..off + 4) {
                if sa == 255 {
                    px.copy_from_slice(&[sr, sg, sb, 255]);
                } else {
                    let inv = 255u16 - u16::from(sa);
                    let a = u16::from(sa);
                    px[0] = ((u16::from(sr) * a + u16::from(px[0]) * inv) / 255) as u8;
                    px[1] = ((u16::from(sg) * a + u16::from(px[1]) * inv) / 255) as u8;
                    px[2] = ((u16::from(sb) * a + u16::from(px[2]) * inv) / 255) as u8;
                    px[3] = 255;
                }
            }
        }
    }
}

fn blit_font_glyph_8x8(
    fb: &mut PixelContainer,
    glyph_4bpp: &[u8],
    dst_x: i32,
    dst_y: i32,
    tint_rgba: u32,
) {
    let [tr, tg, tb, ta] = tint_rgba.to_be_bytes();
    if ta == 0 {
        return;
    }
    let w_lim = fb.width as i32;
    let h_lim = fb.height as i32;
    for row in 0..8usize {
        let py = dst_y + (row as i32);
        if py < 0 || py >= h_lim {
            continue;
        }
        let row_bytes = &glyph_4bpp[row * 4..(row + 1) * 4];
        for col in 0..8usize {
            let px = dst_x + (col as i32);
            if px < 0 || px >= w_lim {
                continue;
            }
            let byte = row_bytes[col / 2];
            let nibble = if col.is_multiple_of(2) {
                byte >> 4
            } else {
                byte & 0x0F
            };
            if nibble != 0 {
                let off = ((py * w_lim + px) as usize) * 4;
                if let Some(dst) = fb.data.get_mut(off..off + 4) {
                    dst.copy_from_slice(&[tr, tg, tb, ta]);
                }
            }
        }
    }
}

/// Renders an ASCII overview of `world` via `paint-vm-ascii`.
pub fn render_world_ascii(world: &QuestWorld) -> Result<String, RenderError> {
    let mut instructions = Vec::new();
    let shards = world
        .quest
        .counter(quest_counters::COUNTER_SHARDS)
        .unwrap_or(0);
    let status = if world.is_victory() {
        "VICTORY"
    } else if world.dialogue.active_node().is_some() {
        "DIALOGUE"
    } else {
        "QUEST"
    };

    let header = format!(
        "QUEST2D R{} T:{} SHARDS:{}/2 STATUS:{}",
        world.region_id, world.sim_tick, shards, status
    );
    instructions.push(PaintInstruction::Text(PaintText {
        base: PaintBase::default(),
        x: 0.0,
        y: 0.0,
        text: header,
        font_ref: None,
        font_size: 1.0,
        fill: Some("#ffe870".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    let (hx, hy) = world.hero_tile();
    let (cam_x, cam_y) = world.camera_origin_px();
    let hero_line = format!("HERO=({},{}) CAM=({},{})", hx, hy, cam_x, cam_y);
    instructions.push(PaintInstruction::Text(PaintText {
        base: PaintBase::default(),
        x: 0.0,
        y: 1.0,
        text: hero_line,
        font_ref: None,
        font_size: 1.0,
        fill: Some("#d0d8e0".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    for (id, actor) in world.actors.iter() {
        if !actor.alive {
            continue;
        }
        let ch = match actor.kind {
            ActorKind::Hero => '@',
            ActorKind::Elder => 'E',
            ActorKind::Blacksmith => 'B',
            ActorKind::Gatekeeper => 'G',
            ActorKind::ShrineSpirit => 'S',
            ActorKind::RuinWisp => 'w',
            ActorKind::RuinGuardian => 'K',
            ActorKind::RelicShard => '*',
        };
        let Some(body) = world.bodies.get(*id) else {
            continue;
        };
        let tx = ((body.x / 4096) * 2).clamp(1, 68) as f64;
        let ty = ((body.y / 4096) + 3).clamp(3, 20) as f64;
        instructions.push(PaintInstruction::Text(PaintText {
            base: PaintBase::default(),
            x: tx,
            y: ty,
            text: ch.to_string(),
            font_ref: None,
            font_size: 1.0,
            fill: Some("#ffffff".to_string()),
            text_align: Some(TextAlign::Left),
        }));
    }

    let scene = PaintScene {
        width: 72.0,
        height: 22.0,
        background: "#101018".to_string(),
        instructions,
        id: None,
        metadata: None,
    };

    render_ascii(
        &scene,
        AsciiOptions {
            scale_x: 1,
            scale_y: 1,
        },
    )
    .map_err(|e| RenderError::Ascii(format!("{e:?}")))
}

/// Deterministic 44.1 kHz audio pipeline using `arcade-sfx`, `audio-mixer-realtime`, and `pcm-audio`.
pub struct AudioPipeline {
    bank: SfxBank<5>,
    patches: [SfxPatch; 5],
    mixer: RealtimeMixerState,
    ring: PcmRingBuffer<AUDIO_RING_CAPACITY>,
    scratch_sfx: [i16; MAX_AUDIO_FRAME_SAMPLES],
    scratch_mix: [i16; MAX_AUDIO_FRAME_SAMPLES],
    scratch_drain: [i16; MAX_AUDIO_FRAME_SAMPLES],
    frame_samples: usize,
    audio_hash: u64,
    total_samples: u64,
}

impl AudioPipeline {
    /// Creates a new deterministic 44.1 kHz audio pipeline.
    pub fn new(sample_rate_hz: u32) -> Result<Self, RenderError> {
        let bank = SfxBank::empty(sample_rate_hz)?;
        let sr = sample_rate_hz;
        let half = UNITY_GAIN_Q16 / 2;
        let patches = [
            SfxPatch::create_patch(
                Waveform::LfsrNoise { short_mode: false },
                620,
                180,
                1_200,
                AdsrEnvelope::from_ms(2, 18, 8_192, 24, sr)?,
                0,
                half,
            )?,
            SfxPatch::create_patch(
                Waveform::Square {
                    duty_q16: DUTY_25_PERCENT,
                },
                660,
                880,
                1_000,
                AdsrEnvelope::from_ms(2, 16, 12_000, 20, sr)?,
                0,
                half,
            )?,
            SfxPatch::create_patch(
                Waveform::Triangle,
                523,
                1_046,
                1_400,
                AdsrEnvelope::from_ms(4, 24, 16_384, 30, sr)?,
                0,
                half,
            )?,
            SfxPatch::create_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                160,
                70,
                1_600,
                AdsrEnvelope::from_ms(2, 28, 12_000, 32, sr)?,
                0,
                half,
            )?,
            SfxPatch::create_patch(
                Waveform::Triangle,
                440,
                880,
                2_000,
                AdsrEnvelope::from_ms(6, 40, 24_000, 60, sr)?,
                0,
                half,
            )?,
        ];

        let frame_samples = ((sample_rate_hz / 60) as usize).min(MAX_AUDIO_FRAME_SAMPLES);
        let mixer = RealtimeMixerState::new(sample_rate_hz)?;
        let ring = PcmRingBuffer::empty();

        Ok(Self {
            bank,
            patches,
            mixer,
            ring,
            scratch_sfx: [0i16; MAX_AUDIO_FRAME_SAMPLES],
            scratch_mix: [0i16; MAX_AUDIO_FRAME_SAMPLES],
            scratch_drain: [0i16; MAX_AUDIO_FRAME_SAMPLES],
            frame_samples,
            audio_hash: FNV_OFFSET_BASIS,
            total_samples: 0,
        })
    }

    /// Triggers any SFX cues emitted on the current tick and mixes one 60 Hz audio frame.
    pub fn step_frame(&mut self, sfx_cues: u8) -> Result<(), RenderError> {
        let cues = [
            (SFX_SLASH, 0usize),
            (SFX_DIALOGUE, 1usize),
            (SFX_SHARD, 2usize),
            (SFX_HIT, 3usize),
            (SFX_VICTORY, 4usize),
        ];
        for (mask, patch_idx) in cues {
            if (sfx_cues & mask) != 0 {
                let _ = self.bank.trigger_bank_patch(self.patches[patch_idx])?;
            }
        }

        let n = self.frame_samples;
        self.scratch_sfx[..n].fill(0);
        let _ = mix_bank_into(&mut self.bank, &mut self.scratch_sfx[..n])?;
        let pushed = self.ring.push_slice(&self.scratch_sfx[..n])?;
        let popped = self
            .ring
            .pop_slice(&mut self.scratch_drain[..pushed.max(n)]);
        if popped == 0 {
            return Ok(());
        }

        self.mixer.slots[0] = VoiceSlot {
            active: true,
            voice_id: 1,
            priority: 255,
            cursor: 0,
            gain_q16: MIXER_UNITY_Q16,
            pan_q16: 0,
            pitch_step_q16: MIXER_UNITY_Q16,
            phase_q16: 0,
            looping: false,
        };
        for slot in self.mixer.slots.iter_mut().skip(1) {
            slot.active = false;
        }

        let src = &self.scratch_drain[..popped];
        let dst = &mut self.scratch_mix[..popped];
        let written = mix_channels_into(&mut self.mixer, &[src], dst)?;
        self.audio_hash = fnv1a_mix_pcm16(self.audio_hash, &dst[..written]);
        self.total_samples = self.total_samples.saturating_add(written as u64);

        let _pcm_check: PcmAudio =
            export_to_pcm_audio(&dst[..written], DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;
        Ok(())
    }

    /// Returns the cumulative FNV-1a audio hash.
    pub const fn audio_hash(&self) -> u64 {
        self.audio_hash
    }

    /// Returns total mixed PCM samples.
    pub const fn total_samples(&self) -> u64 {
        self.total_samples
    }
}

/// Computes FNV-1a 64-bit hash over raw bytes.
pub fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h = FNV_OFFSET_BASIS;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

/// Mixes `i16` PCM samples into an existing FNV-1a 64-bit hash.
pub fn fnv1a_mix_pcm16(mut h: u64, samples: &[i16]) -> u64 {
    for &s in samples {
        for b in s.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    }
    h
}
