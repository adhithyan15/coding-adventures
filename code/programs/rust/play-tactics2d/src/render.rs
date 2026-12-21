//! # 2D Software Rasterizer, ASCII Viewport & Audio Mixing Pipeline (`play-tactics2d`)
//!
//! Composes `pixel-container` (`320x180`), `palette-indexed` (`BitDepth::Bpp4`),
//! `tilemap2d`, `sprite-oam`, `camera2d-viewport`, `paint-vm-ascii`, `arcade-sfx`,
//! `audio-mixer-realtime`, and `pcm-audio`.

use crate::levels::{build_parallax_cells, tile_id, FLOOR_CELLS, FLOOR_COLS, FLOOR_ROWS, TILE_PX};
use crate::sim::{
    active_floor_title, sprite_tile, DungeonAnimBank, EntityKind, TacticsWorld, VIEWPORT_HEIGHT_PX,
    VIEWPORT_WIDTH_PX,
};
use arcade_sfx::{mix_bank_into, SfxBank, SfxError};
use audio_mixer_realtime::{
    export_to_pcm_audio, mix_channels_into, MixerError, PcmRingBuffer, RealtimeMixerState,
    VoiceSlot, UNITY_GAIN_Q16,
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
use tilemap2d::{
    render_layers_to_container, Camera as TileCamera, TileCell, TileLayer, TilemapError, Tileset,
    WrapMode, PARALLAX_ONE,
};

/// Default PCM audio sample rate in Hz (`44_100`).
pub const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Capacity in samples of the staging SPSC ring buffer (`4_096`).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Maximum PCM samples rendered per display frame (`768` >= `44_100 / 60`).
pub const MAX_AUDIO_FRAME_SAMPLES: usize = 768;

/// FNV-1a 64-bit offset basis.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

const NUM_BG_TILES: usize = 9;
const NUM_SPRITE_TILES: usize = 21;
const TILE_PACKED_BYTES: usize = (TILE_PX as usize / 2) * (TILE_PX as usize); // 8 * 16 = 128 bytes in Bpp4

/// Errors raised by rendering or audio mixing pipelines.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderError {
    /// `palette-indexed` error.
    Palette(PaletteError),
    /// `tilemap2d` error.
    Tilemap(TilemapError),
    /// `sprite-oam` error.
    Oam(OamError),
    /// `paint-vm-ascii` error.
    Ascii(String),
    /// Invalid framebuffer dimensions (`CWE-20` / `CWE-400`).
    InvalidFramebuffer {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Audio mixer or `arcade-sfx` error.
    Audio(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Palette(e) => write!(f, "palette error: {e}"),
            Self::Tilemap(e) => write!(f, "tilemap error: {e}"),
            Self::Oam(e) => write!(f, "oam error: {e}"),
            Self::Ascii(msg) => write!(f, "ascii render error: {msg}"),
            Self::InvalidFramebuffer { width, height } => {
                write!(f, "invalid framebuffer dimensions: {width}x{height}")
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
pub struct DungeonAssets {
    /// Packed `Bpp4` background/terrain tiles (`NUM_BG_TILES * 128` bytes).
    pub bg_tile_bytes: Vec<u8>,
    /// Packed `Bpp4` sprite tiles (`NUM_SPRITE_TILES * 128` bytes).
    pub sprite_tile_bytes: Vec<u8>,
    /// 3 floor-themed `Bpp4` background palettes (`0`: Crypt, `1`: Sanctum, `2`: Vault).
    pub bg_palettes: [Palette; 3],
    /// 5 sprite `Bpp4` palettes (`0`: Hero, `1`: Slime, `2`: Sentinel, `3`: Boss, `4`: Props/Items).
    pub sprite_palettes: [Palette; 5],
}

impl DungeonAssets {
    /// Construct deterministic procedural `Bpp4` pixel-art tiles and palettes.
    pub fn build() -> Result<Self, RenderError> {
        let crypt_pal = Palette::from_colors(
            BitDepth::Bpp4,
            &[
                [0, 0, 0, 0],
                [18, 18, 28, 255],    // 1: deep shadow
                [38, 40, 56, 255],    // 2: crypt slate
                [64, 68, 88, 255],    // 3: stone mid
                [98, 102, 124, 255],  // 4: stone highlight
                [46, 54, 72, 255],    // 5: floor base
                [58, 66, 86, 255],    // 6: floor speck
                [34, 82, 118, 255],   // 7: water/mud dark
                [54, 116, 152, 255],  // 8: water/mud ripple
                [140, 48, 48, 255],   // 9: trap iron/blood
                [210, 175, 80, 255],  // 10: brass lock
                [120, 130, 145, 255], // 11: iron bar
                [60, 180, 240, 255],  // 12: portal cyan
                [160, 235, 255, 255], // 13: portal core
                [30, 26, 40, 255],    // 14: mortar
                [240, 240, 250, 255], // 15: bright accent
            ],
        )?;

        let sanctum_pal = Palette::from_colors(
            BitDepth::Bpp4,
            &[
                [0, 0, 0, 0],
                [12, 24, 30, 255],
                [28, 52, 60, 255],
                [48, 80, 88, 255],
                [82, 118, 124, 255],
                [42, 64, 68, 255],
                [58, 82, 86, 255],
                [28, 92, 112, 255],
                [64, 156, 178, 255],
                [160, 56, 56, 255],
                [220, 185, 85, 255],
                [130, 145, 155, 255],
                [70, 210, 235, 255],
                [185, 250, 255, 255],
                [20, 38, 44, 255],
                [240, 250, 255, 255],
            ],
        )?;

        let vault_pal = Palette::from_colors(
            BitDepth::Bpp4,
            &[
                [0, 0, 0, 0],
                [16, 12, 24, 255],
                [36, 24, 52, 255],
                [64, 42, 86, 255],
                [102, 70, 132, 255],
                [40, 32, 54, 255],
                [56, 46, 74, 255],
                [48, 36, 92, 255],
                [84, 62, 140, 255],
                [190, 48, 72, 255],
                [235, 195, 70, 255],
                [140, 125, 165, 255],
                [180, 90, 255, 255],
                [235, 190, 255, 255],
                [22, 14, 34, 255],
                [255, 240, 255, 255],
            ],
        )?;

        let hero_pal = make_sprite_palette(
            [40, 90, 180, 255],
            [90, 165, 255, 255],
            [235, 210, 170, 255],
            [245, 245, 255, 255],
        )?;
        let slime_pal = make_sprite_palette(
            [45, 155, 65, 255],
            [115, 235, 110, 255],
            [220, 255, 210, 255],
            [255, 90, 90, 255],
        )?;
        let sentinel_pal = make_sprite_palette(
            [140, 45, 135, 255],
            [215, 95, 185, 255],
            [255, 215, 130, 255],
            [255, 255, 255, 255],
        )?;
        let boss_pal = make_sprite_palette(
            [135, 25, 45, 255],
            [225, 60, 75, 255],
            [255, 185, 65, 255],
            [255, 245, 220, 255],
        )?;
        let props_pal = make_sprite_palette(
            [185, 125, 40, 255],
            [255, 205, 65, 255],
            [225, 55, 75, 255],
            [255, 250, 190, 255],
        )?;

        let bg_tile_bytes = build_bg_tiles_bpp4()?;
        let sprite_tile_bytes = build_sprite_tiles_bpp4()?;

        Ok(Self {
            bg_tile_bytes,
            sprite_tile_bytes,
            bg_palettes: [crypt_pal, sanctum_pal, vault_pal],
            sprite_palettes: [hero_pal, slime_pal, sentinel_pal, boss_pal, props_pal],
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
            [0, 0, 0, 0],      // 0: transparent
            [16, 16, 22, 255], // 1: dark outline
            dark,
            mid,
            accent,
            bright,
            [255, 70, 70, 255],  // 6: hurt red
            [255, 225, 90, 255], // 7: gold/flame
            [90, 220, 255, 255], // 8: magic cyan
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

    // Tile 0: blank
    pack_16x16_tile(&mut bytes, tile_id::BLANK as usize, |_, _| 0)?;

    // Tile 1: parallax deep-crypt stone
    pack_16x16_tile(&mut bytes, tile_id::BG_CRYPT_STONE as usize, |x, y| {
        if x == 0 || y == 0 || y == 8 || (x == 8 && y >= 8) {
            1
        } else if (x + y) % 5 == 0 {
            2
        } else {
            14
        }
    })?;

    // Tile 2: wall brick
    pack_16x16_tile(&mut bytes, tile_id::WALL as usize, |x, y| {
        if y == 0 || y == 7 || y == 15 || (y < 7 && x == 0) || (y >= 8 && x == 8) {
            14
        } else if y == 1 || y == 8 {
            4
        } else {
            3
        }
    })?;

    // Tile 3: stone floor
    pack_16x16_tile(&mut bytes, tile_id::FLOOR as usize, |x, y| {
        if (x == 3 && y == 4) || (x == 11 && y == 12) || (x == 13 && y == 2) {
            6
        } else if x == 0 || y == 0 {
            2
        } else {
            5
        }
    })?;

    // Tile 4: mud / flooded water
    pack_16x16_tile(&mut bytes, tile_id::MUD_WATER as usize, |x, y| {
        if (y == 4 || y == 11) && (x + y) % 4 < 2 {
            8
        } else {
            7
        }
    })?;

    // Tile 5: spike trap
    pack_16x16_tile(&mut bytes, tile_id::TRAP as usize, |x, y| {
        let sx = x % 5;
        let sy = y % 5;
        if (sx == 2 && (1..=3).contains(&sy)) || (sy == 2 && (1..=3).contains(&sx)) {
            9
        } else if sx == 2 && sy == 0 {
            15
        } else {
            5
        }
    })?;

    // Tile 6: locked gate
    pack_16x16_tile(&mut bytes, tile_id::GATE_LOCKED as usize, |x, y| {
        if (6..=9).contains(&x) && (6..=10).contains(&y) {
            10
        } else if x % 4 == 1 || y == 2 || y == 13 {
            11
        } else {
            1
        }
    })?;

    // Tile 7: open gate archway
    pack_16x16_tile(&mut bytes, tile_id::GATE_OPEN as usize, |x, y| {
        if x <= 1 || x >= 14 {
            11
        } else if y == 0 {
            2
        } else {
            5
        }
    })?;

    // Tile 8: exit portal
    pack_16x16_tile(&mut bytes, tile_id::PORTAL as usize, |x, y| {
        let dx = x as i32 - 7;
        let dy = y as i32 - 7;
        let d2 = dx * dx + dy * dy;
        if d2 <= 9 {
            13
        } else if d2 <= 30 {
            12
        } else if d2 <= 49 {
            15
        } else {
            5
        }
    })?;

    Ok(bytes)
}

fn build_sprite_tiles_bpp4() -> Result<Vec<u8>, RenderError> {
    let mut bytes = vec![0_u8; NUM_SPRITE_TILES * TILE_PACKED_BYTES];

    // Hero idle/walk frames
    for idx in [sprite_tile::HERO_IDLE_0, sprite_tile::HERO_IDLE_1] {
        let leg_shift = usize::from(idx == sprite_tile::HERO_IDLE_1);
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (5..=10).contains(&x) && (2..=5).contains(&y) {
                if y == 4 && (x == 6 || x == 9) {
                    1
                } else {
                    4
                }
            } else if (4..=11).contains(&x) && (6..=11).contains(&y) {
                3
            } else if (5..=10).contains(&x) && y >= 12 && y < 14 + leg_shift {
                2
            } else if (x == 4 || x == 11) && (5..=11).contains(&y) {
                1
            } else {
                0
            }
        })?;
    }

    // Hero attack (sword extended!)
    pack_16x16_tile(&mut bytes, sprite_tile::HERO_ATTACK as usize, |x, y| {
        if (11..=15).contains(&x) && (7..=9).contains(&y) {
            5
        } else if (4..=10).contains(&x) && (3..=12).contains(&y) {
            3
        } else {
            0
        }
    })?;

    // Hero hurt
    pack_16x16_tile(&mut bytes, sprite_tile::HERO_HURT as usize, |x, y| {
        if (4..=11).contains(&x) && (3..=13).contains(&y) {
            6
        } else {
            0
        }
    })?;

    // Hero victory
    pack_16x16_tile(&mut bytes, sprite_tile::HERO_VICTORY as usize, |x, y| {
        if (5..=10).contains(&x) && (2..=13).contains(&y) {
            7
        } else if (x == 3 || x == 12) && (3..=7).contains(&y) {
            5
        } else {
            0
        }
    })?;

    // Slime 0 & 1
    for idx in [sprite_tile::SLIME_0, sprite_tile::SLIME_1] {
        let top_y = if idx == sprite_tile::SLIME_0 { 5 } else { 4 };
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (3..=12).contains(&x) && (top_y..=13).contains(&y) {
                if y == top_y + 3 && (x == 5 || x == 10) {
                    1
                } else if y <= top_y + 1 {
                    4
                } else {
                    3
                }
            } else {
                0
            }
        })?;
    }

    // Sentinel 0 & fire
    for idx in [sprite_tile::SENTINEL_0, sprite_tile::SENTINEL_FIRE] {
        let bow = idx == sprite_tile::SENTINEL_FIRE;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (5..=10).contains(&x) && (2..=13).contains(&y) {
                if y <= 5 {
                    4
                } else {
                    3
                }
            } else if bow && x == 12 && (5..=10).contains(&y) {
                5
            } else {
                0
            }
        })?;
    }

    // Boss 0 & attack
    for idx in [sprite_tile::BOSS_0, sprite_tile::BOSS_ATTACK] {
        let atk = idx == sprite_tile::BOSS_ATTACK;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (2..=13).contains(&x) && (1..=14).contains(&y) {
                if (x == 5 || x == 10) && y == 5 {
                    7
                } else if atk && (x <= 2 || x >= 13) {
                    5
                } else if y <= 3 {
                    1
                } else {
                    3
                }
            } else {
                0
            }
        })?;
    }

    // Torch 0 & 1
    for idx in [sprite_tile::TORCH_0, sprite_tile::TORCH_1] {
        let wide = idx == sprite_tile::TORCH_1;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (6..=9).contains(&x) && (8..=13).contains(&y) {
                2
            } else if (6..=9).contains(&x) && (3..=7).contains(&y) {
                if wide && y == 4 {
                    5
                } else {
                    7
                }
            } else {
                0
            }
        })?;
    }

    // Chest closed & open
    for idx in [sprite_tile::CHEST_CLOSED, sprite_tile::CHEST_OPEN] {
        let open = idx == sprite_tile::CHEST_OPEN;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (3..=12).contains(&x) && (5..=13).contains(&y) {
                if open && y <= 8 {
                    7
                } else if x == 7 && y == 9 {
                    5
                } else {
                    2
                }
            } else {
                0
            }
        })?;
    }

    // Key
    pack_16x16_tile(&mut bytes, sprite_tile::KEY as usize, |x, y| {
        if ((5..=9).contains(&x) && (4..=7).contains(&y))
            || (x == 7 && (7..=12).contains(&y))
            || (x == 8 && (10..=12).contains(&y))
        {
            7
        } else {
            0
        }
    })?;

    // Potion
    pack_16x16_tile(&mut bytes, sprite_tile::POTION as usize, |x, y| {
        if (6..=9).contains(&x) && (4..=6).contains(&y) {
            5
        } else if (5..=10).contains(&x) && (7..=12).contains(&y) {
            6
        } else {
            0
        }
    })?;

    // Bolt
    pack_16x16_tile(&mut bytes, sprite_tile::BOLT as usize, |x, y| {
        if (5..=10).contains(&x) && (6..=9).contains(&y) {
            8
        } else {
            0
        }
    })?;

    // Slash FX / Popup
    pack_16x16_tile(&mut bytes, sprite_tile::SLASH_FX as usize, |x, y| {
        if (x + y == 14 || x + y == 15) && (3..=12).contains(&x) {
            5
        } else {
            0
        }
    })?;

    // Portal 0 & 1
    for idx in [sprite_tile::PORTAL_0, sprite_tile::PORTAL_1] {
        let phase = idx == sprite_tile::PORTAL_1;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            let dx = x as i32 - 7;
            let dy = y as i32 - 7;
            let d2 = dx * dx + dy * dy;
            if d2 <= 12 {
                if phase {
                    5
                } else {
                    8
                }
            } else if d2 <= 36 {
                8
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

/// Render [`TacticsWorld`] into the `320x180` [`PixelContainer`] using `tilemap2d`,
/// `sprite-oam`, `palette-indexed`, and `camera2d-viewport`, returning `(fb_hash, sprite_count)`.
pub fn render_world_to_framebuffer(
    world: &TacticsWorld,
    assets: &DungeonAssets,
    anim_bank: &DungeonAnimBank,
    oam: &mut OamTable,
    fb: &mut PixelContainer,
) -> Result<(u64, usize), RenderError> {
    if fb.width != u32::from(VIEWPORT_WIDTH_PX) || fb.height != u32::from(VIEWPORT_HEIGHT_PX) {
        return Err(RenderError::InvalidFramebuffer {
            width: fb.width,
            height: fb.height,
        });
    }

    let bg_cells = build_parallax_cells(world.floor);
    let mut fg_cells = [TileCell::tile(tile_id::FLOOR); FLOOR_CELLS];
    for (dst, src) in fg_cells.iter_mut().zip(world.cells.iter()) {
        *dst = src.to_tile_cell(world.floor);
    }

    let (cam_x_px, cam_y_px) = world.camera.pixel_origin();
    let (par_x, par_y) = world
        .camera
        .parallax_scroll_px(&world.parallax)
        .unwrap_or((0, 0));

    let mut bg_layer = TileLayer::attach(
        &bg_cells,
        u32::from(FLOOR_COLS),
        u32::from(FLOOR_ROWS),
        u32::from(TILE_PX),
        u32::from(TILE_PX),
    )?;
    bg_layer.parallax_x_q8 = 0;
    bg_layer.parallax_y_q8 = 0;
    bg_layer.scroll_x = par_x as i32;
    bg_layer.scroll_y = par_y as i32;
    bg_layer.wrap_x = WrapMode::Wrap;
    bg_layer.wrap_y = WrapMode::Wrap;
    bg_layer.color0_transparent = false;

    let mut fg_layer = TileLayer::attach(
        &fg_cells,
        u32::from(FLOOR_COLS),
        u32::from(FLOOR_ROWS),
        u32::from(TILE_PX),
        u32::from(TILE_PX),
    )?;
    fg_layer.parallax_x_q8 = PARALLAX_ONE;
    fg_layer.parallax_y_q8 = PARALLAX_ONE;
    fg_layer.wrap_x = WrapMode::Void;
    fg_layer.wrap_y = WrapMode::Void;
    fg_layer.color0_transparent = true;

    let tileset = Tileset::attach_tiles(
        BitDepth::Bpp4,
        &assets.bg_tile_bytes,
        u32::from(TILE_PX),
        u32::from(TILE_PX),
        NUM_BG_TILES as u32,
    )?;

    let _ = render_layers_to_container(
        &[bg_layer, fg_layer],
        &tileset,
        &assets.bg_palettes,
        TileCamera {
            x: cam_x_px,
            y: cam_y_px,
        },
        Some([12, 12, 20, 255]),
        fb,
    )?;

    // Populate `sprite-oam::OamTable` from live entities.
    oam.clear_all();
    let mut slot = 0_usize;
    for &(eid, kind) in world.kinds.iter() {
        if slot >= OAM_SLOTS {
            break;
        }
        let Some(body) = world.bodies.get(eid) else {
            continue;
        };
        let (mut sx, mut sy) = world.camera.world_to_screen_px(body.x, body.y);
        let (tile, h_flip, v_flip, ox, oy) = if let Some(anim) = world.anims.get(eid) {
            if let Ok(frame) = anim.player.current_frame(&anim_bank.bank) {
                (
                    frame.sprite_tile,
                    frame.flip_x,
                    frame.flip_y,
                    i32::from(frame.offset_x_px),
                    i32::from(frame.offset_y_px),
                )
            } else {
                (sprite_tile::HERO_IDLE_0, false, false, 0, 0)
            }
        } else {
            (sprite_tile::HERO_IDLE_0, false, false, 0, 0)
        };
        sx += ox;
        sy += oy;
        if sx < -32
            || sy < -32
            || sx > i32::from(VIEWPORT_WIDTH_PX) + 32
            || sy > i32::from(VIEWPORT_HEIGHT_PX) + 32
        {
            continue;
        }
        let (bank_idx, prio) = match kind {
            EntityKind::Hero => (0, 0),
            EntityKind::Slime => (1, 1),
            EntityKind::Sentinel => (2, 1),
            EntityKind::Boss => (3, 1),
            EntityKind::Bolt | EntityKind::Popup => (4, 0),
            EntityKind::Key
            | EntityKind::Potion
            | EntityKind::Chest
            | EntityKind::Torch
            | EntityKind::Portal => (4, 2),
        };
        let entry = OamEntry {
            x: sx.clamp(-1024, 1023) as i16,
            y: sy.clamp(-1024, 1023) as i16,
            shape: SpriteShape::Square,
            size: SpriteSize::Size1,
            h_flip,
            v_flip,
            palette_bank: bank_idx,
            priority: prio,
            affine_slot: 0,
            tile,
            hidden: false,
            affine: false,
            double_size: false,
        };
        oam.set_entry(slot, entry)?;
        slot += 1;
    }

    let mut order = [0_u8; OAM_SLOTS];
    let visible_count = oam.draw_order_into(&mut order)?;
    let row_len = packed_row_len(BitDepth::Bpp4, u32::from(TILE_PX))?;

    for &oam_slot in order.iter().take(visible_count) {
        let entry = oam.entry(usize::from(oam_slot))?;
        let tile_idx = usize::from(entry.tile).min(NUM_SPRITE_TILES - 1);
        let start = tile_idx * TILE_PACKED_BYTES;
        let end = start + TILE_PACKED_BYTES;
        if let Some(tile_slice) = assets.sprite_tile_bytes.get(start..end) {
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
        }
    }

    // Pure integer top HUD strip (HP bar + keys + floor indicator).
    draw_hud_overlay(world, fb);

    Ok((fnv1a_bytes(&fb.data), visible_count))
}

fn draw_hud_overlay(world: &TacticsWorld, fb: &mut PixelContainer) {
    let w = fb.width as usize;
    // Top 8px translucent-style dark HUD bar.
    for y in 0..8_usize.min(fb.height as usize) {
        let row_start = y * w * 4;
        for x in 0..w {
            let idx = row_start + x * 4;
            if let Some(px) = fb.data.get_mut(idx..idx + 4) {
                px.copy_from_slice(&[14, 16, 26, 255]);
            }
        }
    }
    let (hp, max_hp) = world.hero_hp();
    let max_blocks = usize::from(max_hp.min(20));
    for i in 0..max_blocks {
        let color = if i < usize::from(hp) {
            [220, 50, 65, 255]
        } else {
            [60, 30, 36, 255]
        };
        let x0 = 4 + i * 6;
        for y in 2..6_usize {
            for x in x0..(x0 + 4).min(w) {
                let idx = (y * w + x) * 4;
                if let Some(px) = fb.data.get_mut(idx..idx + 4) {
                    px.copy_from_slice(&color);
                }
            }
        }
    }
    // Key pips on the right side of the HUD bar.
    for k in 0..usize::from(world.keys.min(8)) {
        let x0 = w.saturating_sub(12 + k * 7);
        for y in 2..6_usize {
            for x in x0..(x0 + 4).min(w) {
                let idx = (y * w + x) * 4;
                if let Some(px) = fb.data.get_mut(idx..idx + 4) {
                    px.copy_from_slice(&[245, 200, 55, 255]);
                }
            }
        }
    }
}

/// Render [`TacticsWorld`] into a terminal-friendly tactical ASCII viewport using `paint-vm-ascii`.
pub fn render_world_ascii(world: &TacticsWorld, rewinds: u32) -> Result<String, RenderError> {
    let mut grid_chars = [[' '; FLOOR_COLS as usize]; FLOOR_ROWS as usize];
    for (idx, kind) in world.cells.iter().enumerate() {
        let x = idx % usize::from(FLOOR_COLS);
        let y = idx / usize::from(FLOOR_COLS);
        grid_chars[y][x] = kind.ascii_glyph();
    }

    // Show active A* guidance breadcrumb trail on empty floor tiles.
    for &c in world.auto_path.iter().skip(world.auto_path_cursor) {
        let x = usize::from(c.x);
        let y = usize::from(c.y);
        if y < grid_chars.len() && x < grid_chars[y].len() && grid_chars[y][x] == '.' {
            grid_chars[y][x] = ':';
        }
    }

    // Overlay entities in deterministic priority order (hero last so hero is always visible).
    for pass in 0..2_u8 {
        for &(eid, kind) in world.kinds.iter() {
            if (pass == 0 && kind == EntityKind::Hero) || (pass == 1 && kind != EntityKind::Hero) {
                continue;
            }
            if let Some(body) = world.bodies.get(eid) {
                let t = crate::sim::body_center_tile(body);
                let x = usize::from(t.x);
                let y = usize::from(t.y);
                if y < grid_chars.len() && x < grid_chars[y].len() {
                    let ch = if kind == EntityKind::Chest
                        && world.pickups.get(eid).map(|p| p.opened).unwrap_or(false)
                    {
                        '_'
                    } else {
                        kind.ascii_char()
                    };
                    grid_chars[y][x] = ch;
                }
            }
        }
    }

    let (hp, max_hp) = world.hero_hp();
    let hud_line = format!(
        "F{}:{} HP:{}/{} KEY:{} SCR:{} RW:{} [{}]",
        world.floor,
        active_floor_title(world.floor),
        hp,
        max_hp,
        world.keys,
        world.score,
        rewinds,
        world.status.slug().to_ascii_uppercase(),
    );

    let mut instructions = Vec::with_capacity(usize::from(FLOOR_ROWS) + 2);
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
        y: f64::from(FLOOR_ROWS) + 1.0,
        text: "@=Hero s=Slime a=Sentinel B=Boss k=Key !=Potion *=Chest ~=Mud ^=Trap >=Portal"
            .to_string(),
        font_ref: None,
        font_size: 1.0,
        fill: Some("#90a0b0".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    let scene = PaintScene {
        width: 78.0,
        height: f64::from(FLOOR_ROWS) + 2.0,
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
