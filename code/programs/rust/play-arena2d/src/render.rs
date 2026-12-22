//! # 2D Host Rasterizer (`FinalizedFrame` -> `PixelContainer`), ASCII & Audio (`play-arena2d`)
//!
//! Strictly decoupled from [`ArenaWorld`]: [`rasterize_finalized_frame`] accepts
//! ONLY a [`game_render_list::FinalizedFrame`] (`GBL-057`) and renders it onto a
//! `320x180` [`PixelContainer`] using `tilemap2d::Tileset`, `sprite-oam::OamTable`,
//! and `palette-indexed::Palette`/`IndexedImage`.
//!
//! Also provides [`render_world_ascii`] (`paint-vm-ascii`) and [`AudioPipeline`]
//! (`arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`).

use crate::arenas::{tile_id, ARENA_COLS, ARENA_ROWS, TILE_PX};
use crate::sim::{active_wave_title, body_center_tile, sprite_tile, ArenaWorld, EntityKind};
use arcade_sfx::{mix_bank_into, SfxBank, SfxError};
use audio_mixer_realtime::{
    export_to_pcm_audio, mix_channels_into, MixerError, PcmRingBuffer, RealtimeMixerState,
    VoiceSlot, UNITY_GAIN_Q16,
};
use game_render_list::{
    decode as decode_render_list, encode as encode_render_list, DrawCommand, FinalizedFrame,
    IntRect, RenderError as RenderListError, RenderList, MAX_CLIP_DEPTH,
};
use paint_instructions::{PaintBase, PaintInstruction, PaintScene, PaintText, TextAlign};
use paint_vm_ascii::{render as render_ascii, AsciiOptions};
use palette_indexed::{
    blit_indexed_to_container, packed_row_len, set_index, BitDepth, BlitOptions, IndexedImage,
    Palette, PaletteError, Rgba8,
};
use pcm_audio::PcmAudio;
use pixel_container::PixelContainer;
use sprite_oam::{OamEntry, OamError, OamTable, SpriteShape, SpriteSize, OAM_SLOTS};
use std::fmt;
use tilemap2d::{TilemapError, Tileset, FLAG_FLIP_H, FLAG_FLIP_V};

/// Default PCM audio sample rate in Hz (`44_100`).
pub const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Capacity in samples of the staging SPSC ring buffer (`4_096`).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Maximum PCM samples rendered per display frame (`768` >= `44_100 / 60`).
pub const MAX_AUDIO_FRAME_SAMPLES: usize = 768;

/// FNV-1a 64-bit offset basis.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

const NUM_BG_TILES: usize = 6;
const NUM_SPRITE_TILES: usize = 19;
const TILE_PACKED_BYTES: usize = (TILE_PX as usize / 2) * (TILE_PX as usize); // 8 * 16 = 128 bytes in Bpp4

/// Errors raised by host rasterization, GRL1 verification, ASCII, or audio pipelines.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderError {
    /// `palette-indexed` error.
    Palette(PaletteError),
    /// `tilemap2d` error.
    Tilemap(TilemapError),
    /// `sprite-oam` error.
    Oam(OamError),
    /// `game-render-list` error.
    RenderList(RenderListError),
    /// `paint-vm-ascii` error.
    Ascii(String),
    /// Invalid framebuffer dimensions (`CWE-20` / `CWE-400`).
    InvalidFramebuffer {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Clip stack overflow or underflow during rasterization.
    ClipBalance,
    /// `GRL1` wire roundtrip parity mismatch (`CWE-345`).
    RenderListParityMismatch(&'static str),
    /// Audio mixer or `arcade-sfx` error.
    Audio(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Palette(e) => write!(f, "palette error: {e}"),
            Self::Tilemap(e) => write!(f, "tilemap error: {e}"),
            Self::Oam(e) => write!(f, "oam error: {e}"),
            Self::RenderList(e) => write!(f, "render-list error: {e}"),
            Self::Ascii(msg) => write!(f, "ascii render error: {msg}"),
            Self::InvalidFramebuffer { width, height } => {
                write!(f, "invalid framebuffer dimensions: {width}x{height}")
            }
            Self::ClipBalance => write!(f, "host rasterizer clip stack unbalanced"),
            Self::RenderListParityMismatch(what) => {
                write!(f, "GRL1 render-list roundtrip mismatch: {what}")
            }
            Self::Audio(msg) => write!(f, "audio pipeline error: {msg}"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<PaletteError> for RenderError {
    fn from(v: PaletteError) -> Self {
        Self::Palette(v)
    }
}
impl From<TilemapError> for RenderError {
    fn from(v: TilemapError) -> Self {
        Self::Tilemap(v)
    }
}
impl From<OamError> for RenderError {
    fn from(v: OamError) -> Self {
        Self::Oam(v)
    }
}
impl From<RenderListError> for RenderError {
    fn from(v: RenderListError) -> Self {
        Self::RenderList(v)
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

/// Procedural `Bpp4` tileset and palette banks for the 320x180 software rasterizer.
#[derive(Debug, Clone)]
pub struct ArenaAssets {
    /// Packed `Bpp4` background/terrain tiles (`NUM_BG_TILES * 128` bytes).
    pub bg_tile_bytes: Vec<u8>,
    /// Packed `Bpp4` sprite tiles (`NUM_SPRITE_TILES * 128` bytes).
    pub sprite_tile_bytes: Vec<u8>,
    /// 3 wave-themed `Bpp4` background palettes (`0`: Neon Courtyard, `1`: Pillar Crucible, `2`: Reactor Core).
    pub bg_palettes: [Palette; 3],
    /// 5 sprite `Bpp4` palettes (`0`: Player, `1`: Chaser, `2`: Dasher/Sniper, `3`: Boss, `4`: Pickups/Bolts/Sparks).
    pub sprite_palettes: [Palette; 5],
}

impl ArenaAssets {
    /// Construct deterministic procedural `Bpp4` pixel-art tiles and palettes.
    pub fn build() -> Result<Self, RenderError> {
        let neon_pal = Palette::from_colors(
            BitDepth::Bpp4,
            &[
                [0, 0, 0, 0],
                [12, 16, 30, 255],   // 1: grid line dark
                [24, 34, 58, 255],   // 2: grid highlight
                [46, 56, 86, 255],   // 3: pillar mid
                [88, 118, 164, 255], // 4: pillar rim
                [22, 28, 44, 255],   // 5: floor base
                [34, 48, 72, 255],   // 6: floor speck
                [18, 74, 108, 255],  // 7: coolant dark
                [48, 152, 198, 255], // 8: coolant ripple
                [210, 60, 72, 255],  // 9: hazard plasma
                [255, 190, 75, 255], // 10: hazard spark
                [16, 20, 34, 255],   // 11: bg base
            ],
        )?;

        let crucible_pal = Palette::from_colors(
            BitDepth::Bpp4,
            &[
                [0, 0, 0, 0],
                [10, 24, 32, 255],
                [20, 48, 60, 255],
                [42, 82, 92, 255],
                [84, 154, 168, 255],
                [18, 34, 40, 255],
                [30, 56, 64, 255],
                [16, 88, 128, 255],
                [64, 188, 224, 255],
                [225, 68, 78, 255],
                [255, 205, 85, 255],
                [12, 22, 28, 255],
            ],
        )?;

        let reactor_pal = Palette::from_colors(
            BitDepth::Bpp4,
            &[
                [0, 0, 0, 0],
                [22, 10, 28, 255],
                [48, 22, 62, 255],
                [76, 42, 98, 255],
                [142, 78, 182, 255],
                [28, 18, 36, 255],
                [46, 30, 58, 255],
                [36, 52, 118, 255],
                [78, 110, 205, 255],
                [245, 52, 78, 255],
                [255, 215, 95, 255],
                [18, 10, 24, 255],
            ],
        )?;

        let player_pal = make_sprite_palette(
            [30, 110, 195, 255],
            [68, 205, 255, 255],
            [210, 245, 255, 255],
            [255, 255, 255, 255],
        )?;
        let chaser_pal = make_sprite_palette(
            [155, 38, 60, 255],
            [235, 78, 95, 255],
            [255, 175, 140, 255],
            [255, 245, 230, 255],
        )?;
        let tech_pal = make_sprite_palette(
            [140, 62, 185, 255],
            [215, 108, 250, 255],
            [255, 220, 120, 255],
            [255, 255, 255, 255],
        )?;
        let boss_pal = make_sprite_palette(
            [140, 20, 40, 255],
            [240, 55, 72, 255],
            [255, 195, 65, 255],
            [255, 250, 220, 255],
        )?;
        let fx_pal = make_sprite_palette(
            [40, 155, 190, 255],
            [95, 235, 255, 255],
            [255, 215, 65, 255],
            [255, 255, 235, 255],
        )?;

        Ok(Self {
            bg_tile_bytes: build_bg_tiles_bpp4()?,
            sprite_tile_bytes: build_sprite_tiles_bpp4()?,
            bg_palettes: [neon_pal, crucible_pal, reactor_pal],
            sprite_palettes: [player_pal, chaser_pal, tech_pal, boss_pal, fx_pal],
        })
    }
}

fn make_sprite_palette(
    dark: Rgba8,
    mid: Rgba8,
    accent: Rgba8,
    bright: Rgba8,
) -> Result<Palette, RenderError> {
    Ok(Palette::from_colors(
        BitDepth::Bpp4,
        &[
            [0, 0, 0, 0],
            [14, 14, 22, 255],
            dark,
            mid,
            accent,
            bright,
            [255, 64, 72, 255],
            [255, 218, 75, 255],
            [72, 232, 255, 255],
        ],
    )?)
}

fn pack_16x16_tile(
    buf: &mut [u8],
    tile_index: usize,
    mut pixel_fn: impl FnMut(usize, usize) -> u8,
) -> Result<(), RenderError> {
    let row_bytes = packed_row_len(BitDepth::Bpp4, u32::from(TILE_PX))?;
    let tile_offset = tile_index * TILE_PACKED_BYTES;
    for y in 0..usize::from(TILE_PX) {
        let row_start = tile_offset + y * row_bytes;
        let row_end = row_start + row_bytes;
        let row_slice = buf
            .get_mut(row_start..row_end)
            .ok_or(RenderError::InvalidFramebuffer {
                width: u32::from(TILE_PX),
                height: u32::from(TILE_PX),
            })?;
        for x in 0..usize::from(TILE_PX) {
            let color_idx = pixel_fn(x, y) & 0x0F;
            set_index(BitDepth::Bpp4, row_slice, x, color_idx)?;
        }
    }
    Ok(())
}

fn build_bg_tiles_bpp4() -> Result<Vec<u8>, RenderError> {
    let mut bytes = vec![0_u8; NUM_BG_TILES * TILE_PACKED_BYTES];

    pack_16x16_tile(&mut bytes, tile_id::BLANK as usize, |_, _| 0)?;

    pack_16x16_tile(&mut bytes, tile_id::BG_GRID as usize, |x, y| {
        if x == 0 || y == 0 {
            2
        } else if (x + y) % 8 == 0 {
            1
        } else {
            11
        }
    })?;

    pack_16x16_tile(&mut bytes, tile_id::PILLAR as usize, |x, y| {
        if x == 0 || y == 0 || x == 15 || y == 15 {
            4
        } else if (x == 3 || x == 12) && (3..=12).contains(&y) {
            2
        } else {
            3
        }
    })?;

    pack_16x16_tile(&mut bytes, tile_id::FLOOR as usize, |x, y| {
        if (x == 0 || y == 0) && (x + y) % 2 == 0 {
            1
        } else if (x == 7 && y == 7) || (x == 8 && y == 8) {
            6
        } else {
            5
        }
    })?;

    pack_16x16_tile(&mut bytes, tile_id::COOLANT as usize, |x, y| {
        if (y == 4 || y == 11) && (x + y) % 4 < 2 {
            8
        } else {
            7
        }
    })?;

    pack_16x16_tile(&mut bytes, tile_id::HAZARD as usize, |x, y| {
        if (x + y) % 6 < 2 {
            10
        } else if (x + y) % 6 == 2 {
            9
        } else {
            5
        }
    })?;

    Ok(bytes)
}

fn build_sprite_tiles_bpp4() -> Result<Vec<u8>, RenderError> {
    let mut bytes = vec![0_u8; NUM_SPRITE_TILES * TILE_PACKED_BYTES];

    // Player mech idle/move
    for idx in [sprite_tile::PLAYER_IDLE_0, sprite_tile::PLAYER_IDLE_1] {
        let wing = usize::from(idx == sprite_tile::PLAYER_IDLE_1);
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (6..=9).contains(&x) && (2..=12).contains(&y) {
                if y <= 5 {
                    4
                } else {
                    3
                }
            } else if (3..=12).contains(&x) && (6..=10 + wing).contains(&y) {
                2
            } else if (x == 5 || x == 10) && y == 13 {
                8
            } else {
                0
            }
        })?;
    }

    pack_16x16_tile(&mut bytes, sprite_tile::PLAYER_DASH as usize, |x, y| {
        if (4..=11).contains(&x) && (3..=12).contains(&y) {
            8
        } else {
            0
        }
    })?;

    pack_16x16_tile(&mut bytes, sprite_tile::PLAYER_HURT as usize, |x, y| {
        if (4..=11).contains(&x) && (3..=12).contains(&y) {
            6
        } else {
            0
        }
    })?;

    pack_16x16_tile(&mut bytes, sprite_tile::PLAYER_VICTORY as usize, |x, y| {
        if (4..=11).contains(&x) && (2..=13).contains(&y) {
            7
        } else {
            0
        }
    })?;

    // Chaser drone
    for idx in [sprite_tile::CHASER_0, sprite_tile::CHASER_1] {
        let pulse = idx == sprite_tile::CHASER_1;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            let dx = x as i32 - 7;
            let dy = y as i32 - 7;
            let d2 = dx * dx + dy * dy;
            if d2 <= 9 {
                if pulse {
                    4
                } else {
                    3
                }
            } else if d2 <= 25 {
                2
            } else {
                0
            }
        })?;
    }

    // Dasher
    for idx in [sprite_tile::DASHER_0, sprite_tile::DASHER_CHARGE] {
        let charge = idx == sprite_tile::DASHER_CHARGE;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (x.abs_diff(7) + y.abs_diff(7)) <= 5 {
                if charge {
                    7
                } else if y < 6 {
                    4
                } else {
                    3
                }
            } else {
                0
            }
        })?;
    }

    // Sniper
    for idx in [sprite_tile::SNIPER_0, sprite_tile::SNIPER_FIRE] {
        let firing = idx == sprite_tile::SNIPER_FIRE;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (4..=11).contains(&x) && (4..=11).contains(&y) {
                if firing && (6..=9).contains(&x) && (6..=9).contains(&y) {
                    6
                } else {
                    3
                }
            } else if (x == 3 || x == 12) && (6..=9).contains(&y) {
                2
            } else {
                0
            }
        })?;
    }

    // Boss
    for idx in [sprite_tile::BOSS_0, sprite_tile::BOSS_FIRE] {
        let firing = idx == sprite_tile::BOSS_FIRE;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (2..=13).contains(&x) && (2..=13).contains(&y) {
                if (x == 5 || x == 10) && y == 6 {
                    7
                } else if firing && (x <= 3 || x >= 12) {
                    5
                } else if y <= 4 {
                    1
                } else {
                    3
                }
            } else {
                0
            }
        })?;
    }

    // Shield pickup
    pack_16x16_tile(&mut bytes, sprite_tile::SHIELD_PICKUP as usize, |x, y| {
        if (4..=11).contains(&x) && (4..=11).contains(&y) {
            if (6..=9).contains(&x) && (6..=9).contains(&y) {
                5
            } else {
                8
            }
        } else {
            0
        }
    })?;

    // Overdrive pickup
    pack_16x16_tile(
        &mut bytes,
        sprite_tile::OVERDRIVE_PICKUP as usize,
        |x, y| {
            if (x.abs_diff(7) + y.abs_diff(7)) <= 5 {
                if (6..=8).contains(&x) && (6..=8).contains(&y) {
                    5
                } else {
                    7
                }
            } else {
                0
            }
        },
    )?;

    // Player bolt
    pack_16x16_tile(&mut bytes, sprite_tile::PLAYER_BOLT as usize, |x, y| {
        if (5..=10).contains(&x) && (5..=10).contains(&y) {
            8
        } else {
            0
        }
    })?;

    // Enemy bolt
    pack_16x16_tile(&mut bytes, sprite_tile::ENEMY_BOLT as usize, |x, y| {
        if (5..=10).contains(&x) && (5..=10).contains(&y) {
            6
        } else {
            0
        }
    })?;

    // Sparks
    for idx in [sprite_tile::SPARK_0, sprite_tile::SPARK_1] {
        let wide = idx == sprite_tile::SPARK_1;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (x == y || x + y == 15) && (wide || (4..=11).contains(&x)) {
                7
            } else {
                0
            }
        })?;
    }

    Ok(bytes)
}

/// Allocate a software RGBA8 [`PixelContainer`] of `width x height` with strict bounds.
pub fn allocate_framebuffer(width: u32, height: u32) -> Result<PixelContainer, RenderError> {
    if width == 0 || height == 0 || width > 4_096 || height > 4_096 {
        return Err(RenderError::InvalidFramebuffer { width, height });
    }
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(RenderError::InvalidFramebuffer { width, height })?;
    Ok(PixelContainer::from_data(
        width,
        height,
        vec![0_u8; byte_len],
    ))
}

/// Execute a finalized [`game_render_list::FinalizedFrame`] onto the `320x180`
/// [`PixelContainer`] using `tilemap2d`, `sprite-oam`, and `palette-indexed`.
///
/// Receives **only** `FinalizedFrame` (never `&ArenaWorld`), proving the `GBL-057`
/// simulation-vs-host-renderer separation contract.
pub fn rasterize_finalized_frame(
    frame: &FinalizedFrame<'_>,
    assets: &ArenaAssets,
    oam: &mut OamTable,
    fb: &mut PixelContainer,
) -> Result<(u64, usize), RenderError> {
    let vw = frame.viewport_w();
    let vh = frame.viewport_h();
    if fb.width != u32::from(vw) || fb.height != u32::from(vh) {
        return Err(RenderError::InvalidFramebuffer {
            width: fb.width,
            height: fb.height,
        });
    }
    let expected_bytes = (fb.width as usize)
        .checked_mul(fb.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(RenderError::InvalidFramebuffer {
            width: fb.width,
            height: fb.height,
        })?;
    if fb.data.len() != expected_bytes {
        return Err(RenderError::InvalidFramebuffer {
            width: fb.width,
            height: fb.height,
        });
    }

    let bg_tileset = Tileset::attach_tiles(
        BitDepth::Bpp4,
        &assets.bg_tile_bytes,
        u32::from(TILE_PX),
        u32::from(TILE_PX),
        NUM_BG_TILES as u32,
    )?;

    let full_rect = IntRect::new(0, 0, vw, vh);
    let mut clip_stack = [IntRect::new(0, 0, 0, 0); MAX_CLIP_DEPTH + 1];
    clip_stack[0] = full_rect;
    let mut clip_top = 0_usize;

    oam.clear_all();
    let mut oam_count = 0_usize;
    let mut oam_tints = [0xFFFF_FFFF_u32; OAM_SLOTS];
    let mut total_sprites = 0_usize;
    let mut row_scratch = [0_u8; TILE_PX as usize];

    for item in frame.items() {
        let cur_clip = clip_stack[clip_top];
        if !matches!(item.command, DrawCommand::Sprite { .. }) && oam_count > 0 {
            flush_oam_batch(oam, oam_count, &oam_tints, assets, cur_clip, full_rect, fb)?;
            total_sprites = total_sprites.saturating_add(oam_count);
            oam.clear_all();
            oam_count = 0;
        }

        match item.command {
            DrawCommand::Clear { color_rgba } => {
                fill_clipped_rect(fb, cur_clip, cur_clip, color_rgba.to_be_bytes());
            }
            DrawCommand::PushClip { rect } => {
                if clip_top >= MAX_CLIP_DEPTH {
                    return Err(RenderError::ClipBalance);
                }
                let next = cur_clip.intersect(rect).unwrap_or(IntRect::new(0, 0, 0, 0));
                clip_top += 1;
                clip_stack[clip_top] = next;
            }
            DrawCommand::PopClip => {
                if clip_top == 0 {
                    return Err(RenderError::ClipBalance);
                }
                clip_top -= 1;
            }
            DrawCommand::FillRect { rect, color_rgba } => {
                fill_clipped_rect(fb, cur_clip, rect, color_rgba.to_be_bytes());
            }
            DrawCommand::TileSpan {
                tile_index,
                dst_x,
                dst_y,
                width,
                height,
                flip_flags,
                palette_bank,
                ..
            } => {
                let tid = usize::from(tile_index).min(NUM_BG_TILES - 1) as u16;
                let pal = assets
                    .bg_palettes
                    .get(usize::from(palette_bank))
                    .unwrap_or(&assets.bg_palettes[0]);
                let h_flip = (flip_flags & FLAG_FLIP_H) != 0;
                let v_flip = (flip_flags & FLAG_FLIP_V) != 0;
                let color0_transparent = tile_index != tile_id::BG_GRID;
                let draw_w = i32::from(width.min(TILE_PX));
                let draw_h = i32::from(height.min(TILE_PX));
                let clip_r = cur_clip.right_i64();
                let clip_b = cur_clip.bottom_i64();

                for py in 0..draw_h {
                    let sy = i64::from(dst_y) + i64::from(py);
                    if sy < i64::from(cur_clip.y) || sy >= clip_b {
                        continue;
                    }
                    bg_tileset.unpack_tile_row(tid, py as u32, h_flip, v_flip, &mut row_scratch)?;
                    let row_y = sy as usize;
                    for px in 0..draw_w {
                        let sx = i64::from(dst_x) + i64::from(px);
                        if sx < i64::from(cur_clip.x) || sx >= clip_r {
                            continue;
                        }
                        let idx = row_scratch[px as usize];
                        if color0_transparent && idx == 0 {
                            continue;
                        }
                        let rgba = pal.resolve(idx, color0_transparent)?;
                        if rgba[3] == 0 {
                            continue;
                        }
                        let off = (row_y * (fb.width as usize) + (sx as usize)) * 4;
                        if let Some(dst) = fb.data.get_mut(off..off + 4) {
                            dst.copy_from_slice(&rgba);
                        }
                    }
                }
            }
            DrawCommand::Sprite {
                frame_index,
                dst_x,
                dst_y,
                flip_flags,
                palette_bank,
                tint_rgba,
                ..
            } => {
                if oam_count >= OAM_SLOTS {
                    flush_oam_batch(oam, oam_count, &oam_tints, assets, cur_clip, full_rect, fb)?;
                    total_sprites = total_sprites.saturating_add(oam_count);
                    oam.clear_all();
                    oam_count = 0;
                }
                let entry = OamEntry {
                    x: dst_x.clamp(-1024, 1023) as i16,
                    y: dst_y.clamp(-1024, 1023) as i16,
                    shape: SpriteShape::Square,
                    size: SpriteSize::Size1,
                    h_flip: (flip_flags & FLAG_FLIP_H) != 0,
                    v_flip: (flip_flags & FLAG_FLIP_V) != 0,
                    palette_bank,
                    priority: 0,
                    affine_slot: 0,
                    tile: frame_index,
                    hidden: false,
                    affine: false,
                    double_size: false,
                };
                oam.set_entry(oam_count, entry)?;
                oam_tints[oam_count] = tint_rgba;
                oam_count += 1;
            }
            DrawCommand::Line {
                x0,
                y0,
                x1,
                y1,
                color_rgba,
            } => {
                draw_clipped_line(fb, cur_clip, x0, y0, x1, y1, color_rgba.to_be_bytes());
            }
        }
    }

    if oam_count > 0 {
        flush_oam_batch(
            oam,
            oam_count,
            &oam_tints,
            assets,
            clip_stack[clip_top],
            full_rect,
            fb,
        )?;
        total_sprites = total_sprites.saturating_add(oam_count);
        oam.clear_all();
    }

    if clip_top != 0 {
        return Err(RenderError::ClipBalance);
    }

    Ok((fnv1a_bytes(&fb.data), total_sprites))
}

fn flush_oam_batch(
    oam: &OamTable,
    count: usize,
    tints: &[u32; OAM_SLOTS],
    assets: &ArenaAssets,
    clip: IntRect,
    full_rect: IntRect,
    fb: &mut PixelContainer,
) -> Result<(), RenderError> {
    let mut order = [0_u8; OAM_SLOTS];
    let visible_count = oam.draw_order_into(&mut order)?;
    let row_len = packed_row_len(BitDepth::Bpp4, u32::from(TILE_PX))?;

    for &oam_slot in order.iter().take(visible_count.min(count)) {
        let slot_idx = usize::from(oam_slot);
        let entry = oam.entry(slot_idx)?;
        let tile_idx = usize::from(entry.tile).min(NUM_SPRITE_TILES - 1);
        let start = tile_idx * TILE_PACKED_BYTES;
        let end = start + TILE_PACKED_BYTES;
        let Some(tile_slice) = assets.sprite_tile_bytes.get(start..end) else {
            continue;
        };
        let img = IndexedImage::view(
            BitDepth::Bpp4,
            u32::from(TILE_PX),
            u32::from(TILE_PX),
            row_len,
            tile_slice,
        )?;
        let pal = assets
            .sprite_palettes
            .get(usize::from(entry.palette_bank))
            .unwrap_or(&assets.sprite_palettes[4]);
        let tint = tints[slot_idx];

        if clip == full_rect && tint == 0xFFFF_FFFF {
            let opts = BlitOptions {
                color0_transparent: true,
                h_flip: entry.h_flip,
                v_flip: entry.v_flip,
            };
            let _ = blit_indexed_to_container(
                &img,
                pal,
                opts,
                fb,
                i32::from(entry.x),
                i32::from(entry.y),
            )?;
        } else {
            blit_sprite_clipped(
                &img,
                pal,
                entry.h_flip,
                entry.v_flip,
                tint,
                clip,
                fb,
                i32::from(entry.x),
                i32::from(entry.y),
            )?;
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn blit_sprite_clipped(
    img: &IndexedImage<'_>,
    pal: &Palette,
    h_flip: bool,
    v_flip: bool,
    tint_rgba: u32,
    clip: IntRect,
    fb: &mut PixelContainer,
    dst_x: i32,
    dst_y: i32,
) -> Result<(), RenderError> {
    if clip.is_empty() {
        return Ok(());
    }
    let [tr, tg, tb, ta] = tint_rgba.to_be_bytes();
    let clip_r = clip.right_i64();
    let clip_b = clip.bottom_i64();
    let dim = i32::from(TILE_PX);

    for py in 0..dim {
        let dy = i64::from(dst_y) + i64::from(py);
        if dy < i64::from(clip.y) || dy >= clip_b {
            continue;
        }
        let sy = if v_flip {
            (dim - 1 - py) as u32
        } else {
            py as u32
        };
        for px in 0..dim {
            let dx = i64::from(dst_x) + i64::from(px);
            if dx < i64::from(clip.x) || dx >= clip_r {
                continue;
            }
            let sx = if h_flip {
                (dim - 1 - px) as u32
            } else {
                px as u32
            };
            let Some(idx) = img.index_at(sx, sy) else {
                continue;
            };
            if idx == 0 {
                continue;
            }
            let mut rgba = pal.resolve(idx, true)?;
            if rgba[3] == 0 {
                continue;
            }
            if tint_rgba != 0xFFFF_FFFF {
                rgba[0] = ((u16::from(rgba[0]) * u16::from(tr)) / 255) as u8;
                rgba[1] = ((u16::from(rgba[1]) * u16::from(tg)) / 255) as u8;
                rgba[2] = ((u16::from(rgba[2]) * u16::from(tb)) / 255) as u8;
                rgba[3] = ((u16::from(rgba[3]) * u16::from(ta)) / 255) as u8;
            }
            let off = ((dy as usize) * (fb.width as usize) + (dx as usize)) * 4;
            if let Some(dst) = fb.data.get_mut(off..off + 4) {
                dst.copy_from_slice(&rgba);
            }
        }
    }
    Ok(())
}

fn fill_clipped_rect(fb: &mut PixelContainer, clip: IntRect, rect: IntRect, rgba: [u8; 4]) {
    let Some(area) = clip.intersect(rect) else {
        return;
    };
    let y0 = area.y.max(0) as usize;
    let x0 = area.x.max(0) as usize;
    let y1 = (area.bottom_i64().min(i64::from(fb.height))).max(0) as usize;
    let x1 = (area.right_i64().min(i64::from(fb.width))).max(0) as usize;
    let w = fb.width as usize;

    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y * w + x) * 4;
            if let Some(dst) = fb.data.get_mut(off..off + 4) {
                dst.copy_from_slice(&rgba);
            }
        }
    }
}

fn draw_clipped_line(
    fb: &mut PixelContainer,
    clip: IntRect,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    rgba: [u8; 4],
) {
    if clip.is_empty() {
        return;
    }
    let clip_r = clip.right_i64();
    let clip_b = clip.bottom_i64();
    let w = fb.width as usize;

    let dx = x1.abs_diff(x0) as i64;
    let dy = -(y1.abs_diff(y0) as i64);
    let sx: i64 = if x0 < x1 { 1 } else { -1 };
    let sy: i64 = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut cx = i64::from(x0);
    let mut cy = i64::from(y0);
    let tx1 = i64::from(x1);
    let ty1 = i64::from(y1);

    // Bounded loop: at most viewport diagonal steps (`CWE-835`).
    let max_steps = (dx + (-dy) + 1).min(4_096);
    for _ in 0..max_steps {
        if cx >= i64::from(clip.x)
            && cx < clip_r
            && cy >= i64::from(clip.y)
            && cy < clip_b
            && cx >= 0
            && cy >= 0
        {
            let off = ((cy as usize) * w + (cx as usize)) * 4;
            if let Some(dst) = fb.data.get_mut(off..off + 4) {
                dst.copy_from_slice(&rgba);
            }
        }
        if cx == tx1 && cy == ty1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if cx == tx1 {
                break;
            }
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            if cy == ty1 {
                break;
            }
            err += dx;
            cy += sy;
        }
    }
}

/// Verify canonical `GRL1` wire roundtrip (`encode` -> `decode`) and host rasterizer
/// framebuffer parity against `expected_fb_hash` (`CWE-345`).
pub fn verify_render_list_roundtrip(
    frame: &FinalizedFrame<'_>,
    decoded_list: &mut RenderList,
    wire_buf: &mut [u8],
    assets: &ArenaAssets,
    oam: &mut OamTable,
    fb_scratch: &mut PixelContainer,
    expected_fb_hash: u64,
) -> Result<(), RenderError> {
    let written = encode_render_list(frame, wire_buf)?;
    let decoded = decode_render_list(&wire_buf[..written], decoded_list)?;

    if decoded.digest() != frame.digest() {
        return Err(RenderError::RenderListParityMismatch("digest"));
    }
    if decoded.items() != frame.items() {
        return Err(RenderError::RenderListParityMismatch("items"));
    }

    let (decoded_fb_hash, _) = rasterize_finalized_frame(&decoded, assets, oam, fb_scratch)?;
    if decoded_fb_hash != expected_fb_hash {
        return Err(RenderError::RenderListParityMismatch("fb_hash"));
    }

    Ok(())
}

/// Render [`ArenaWorld`] into a terminal-friendly ASCII arena viewport using `paint-vm-ascii`.
pub fn render_world_ascii(world: &ArenaWorld, rewinds: u32) -> Result<String, RenderError> {
    let mut grid_chars = [[' '; ARENA_COLS as usize]; ARENA_ROWS as usize];
    for (idx, kind) in world.cells.iter().enumerate() {
        let x = idx % usize::from(ARENA_COLS);
        let y = idx / usize::from(ARENA_COLS);
        grid_chars[y][x] = kind.ascii_glyph();
    }

    for pass in 0..2_u8 {
        for &(eid, kind) in world.kinds.iter() {
            if (pass == 0 && kind == EntityKind::Player)
                || (pass == 1 && kind != EntityKind::Player)
            {
                continue;
            }
            if let Some(body) = world.bodies.get(eid) {
                let t = body_center_tile(body);
                let x = usize::from(t.x);
                let y = usize::from(t.y);
                if y < grid_chars.len() && x < grid_chars[y].len() {
                    grid_chars[y][x] = kind.ascii_char();
                }
            }
        }
    }

    let (hp, max_hp) = world.player_hp();
    let hud_line = format!(
        "W{}:{} HP:{}/{} SH:{} OD:{} SCR:{} RW:{} [{}]",
        world.wave,
        active_wave_title(world.wave),
        hp,
        max_hp,
        world.shield,
        world.overdrive_ticks,
        world.score,
        rewinds,
        world.status.slug().to_ascii_uppercase(),
    );

    let mut instructions = Vec::with_capacity(usize::from(ARENA_ROWS) + 2);
    instructions.push(PaintInstruction::Text(PaintText {
        base: PaintBase::default(),
        x: 0.0,
        y: 0.0,
        text: hud_line,
        font_ref: None,
        font_size: 1.0,
        fill: Some("#ffffff".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    for (row_idx, row) in grid_chars.iter().enumerate() {
        let row_str: String = row.iter().collect();
        instructions.push(PaintInstruction::Text(PaintText {
            base: PaintBase::default(),
            x: 0.0,
            y: (row_idx + 1) as f64,
            text: row_str,
            font_ref: None,
            font_size: 1.0,
            fill: Some("#d0d8e0".to_string()),
            text_align: Some(TextAlign::Left),
        }));
    }

    instructions.push(PaintInstruction::Text(PaintText {
        base: PaintBase::default(),
        x: 0.0,
        y: f64::from(ARENA_ROWS) + 1.0,
        text: "@=Player c=Chaser d=Dasher n=Sniper B=Boss S=Shield *=Overdrive +=Bolt ^=Hazard"
            .to_string(),
        font_ref: None,
        font_size: 1.0,
        fill: Some("#90a0b0".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    let scene = PaintScene {
        width: 80.0,
        height: f64::from(ARENA_ROWS) + 2.0,
        background: "#0b0e1b".to_string(),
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

/// Deterministic 64-bit FNV-1a digest over a byte slice.
pub fn fnv1a_bytes(data: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Deterministic 64-bit FNV-1a mix for 16-bit PCM samples.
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
    /// Staging SPSC ring buffer filled by `mix_bank_into`.
    pub ring: PcmRingBuffer<AUDIO_RING_CAPACITY>,
    /// Real-time fixed-point mixer state.
    pub mixer: RealtimeMixerState,
    scratch: [i16; MAX_AUDIO_FRAME_SAMPLES],
    ring_pop: [i16; MAX_AUDIO_FRAME_SAMPLES],
    mixed_out: [i16; MAX_AUDIO_FRAME_SAMPLES],
    /// Cumulative number of PCM samples mixed across the session.
    pub total_samples_mixed: u64,
    /// Cumulative FNV-1a digest over all mixed PCM16 samples.
    pub audio_digest_fnv1a: u64,
}

impl AudioPipeline {
    /// Construct a new [`AudioPipeline`] at `sample_rate_hz`.
    pub fn new(sample_rate_hz: u32) -> Result<Self, RenderError> {
        let mixer = RealtimeMixerState::new(sample_rate_hz)?;
        Ok(Self {
            ring: PcmRingBuffer::empty(),
            mixer,
            scratch: [0_i16; MAX_AUDIO_FRAME_SAMPLES],
            ring_pop: [0_i16; MAX_AUDIO_FRAME_SAMPLES],
            mixed_out: [0_i16; MAX_AUDIO_FRAME_SAMPLES],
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

    /// Synthesize `sample_count` mono PCM16 samples from `sfx` and mix via `RealtimeMixerState`.
    pub fn render_and_mix_frame(
        &mut self,
        sfx: &mut SfxBank<4>,
        sample_count: usize,
    ) -> Result<usize, RenderError> {
        let capped = sample_count.min(MAX_AUDIO_FRAME_SAMPLES);
        let slice = &mut self.scratch[..capped];
        let _ = mix_bank_into(sfx, slice)?;
        let pushed = self.ring.push_slice(slice)?;
        let popped = self
            .ring
            .pop_slice(&mut self.ring_pop[..pushed.max(capped)]);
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
        self.mixer.slots[1].active = false;
        self.mixer.slots[2].active = false;
        self.mixer.slots[3].active = false;

        let src_slice = &self.ring_pop[..popped];
        let out_slice = &mut self.mixed_out[..popped];
        let written = mix_channels_into(&mut self.mixer, &[src_slice], out_slice)?;
        self.total_samples_mixed = self.total_samples_mixed.saturating_add(written as u64);
        self.audio_digest_fnv1a = fnv1a_mix_pcm16(self.audio_digest_fnv1a, &out_slice[..written]);
        Ok(written)
    }

    /// Export the most recently mixed frame slice as a [`PcmAudio`] container.
    pub fn last_mixed_pcm_audio(&self, sample_count: usize) -> Result<PcmAudio, RenderError> {
        let capped = sample_count.min(MAX_AUDIO_FRAME_SAMPLES);
        export_to_pcm_audio(&self.mixed_out[..capped], self.mixer.sample_rate_hz)
            .map_err(RenderError::from)
    }
}
