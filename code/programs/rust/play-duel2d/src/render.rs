//! # Decoupled 320x180 Software Rasterizer, ASCII Renderer & Audio Pipeline
//!
//! Strictly consumes **only** [`game_render_list::FinalizedFrame`] (plus
//! [`VerifiedAssets`]) to drive `tilemap2d`, `sprite-oam`, `palette-indexed`,
//! and `pixel-container`. Never reads simulation internals during frame
//! rasterization.

use crate::assets::{
    tile_id, VerifiedAssets, BG_TILE_COUNT, SPRITE_COUNT, STAGE_COLS, STAGE_ROWS, TILE_BYTES,
    TILE_PX,
};
use crate::sim::{
    DuelWorld, EntityKind, PowerUpKind, SFX_BOLT, SFX_HIT, SFX_JUMP, SFX_KO, SFX_MELEE, SFX_PARRY,
    SFX_POWERUP, VIEW_H, VIEW_W,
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
use sprite_oam::{OamEntry, OamError, OamTable, SpriteShape, SpriteSize, OAM_SLOTS};
use tilemap2d::{
    render_layers_to_container, Camera as TileCamera, TileCell, TileLayer, TilemapError, Tileset,
    WrapMode, PARALLAX_ONE,
};

/// Default PCM audio sample rate (`44_100` Hz).
pub const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Staging SPSC audio ring capacity (`4_096` samples).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Maximum PCM samples rendered per display frame (`768 >= 44_100 / 60`).
pub const MAX_AUDIO_FRAME_SAMPLES: usize = 768;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

const LAYER_COLS: u32 = 22;
const LAYER_ROWS: u32 = 13;

/// Errors raised by rasterizer, ASCII renderer, or audio pipeline.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderError {
    /// `palette-indexed` error.
    Palette(PaletteError),
    /// `tilemap2d` error.
    Tilemap(TilemapError),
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
            Self::Tilemap(e) => write!(f, "tilemap error: {e}"),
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

/// Decoupled `320x180` software rasterizer driven exclusively by `&FinalizedFrame`.
pub struct HostRasterizer {
    fb: PixelContainer,
    oam: OamTable,
    oam_order: [u8; OAM_SLOTS],
    tile_cells: Vec<TileCell>,
    clip_stack: Vec<IntRect>,
    dropped_sprites: u64,
}

impl HostRasterizer {
    /// Allocate framebuffer, OAM table, and tile layer scratch once.
    pub fn new() -> Self {
        Self {
            fb: PixelContainer::new(u32::from(VIEW_W), u32::from(VIEW_H)),
            oam: OamTable::blank_table(),
            oam_order: [0_u8; OAM_SLOTS],
            tile_cells: vec![TileCell::default(); (LAYER_COLS * LAYER_ROWS) as usize],
            clip_stack: Vec::with_capacity(MAX_CLIP_DEPTH + 1),
            dropped_sprites: 0,
        }
    }

    /// Borrow the most recently rasterized `320x180` RGBA8 framebuffer.
    pub const fn framebuffer(&self) -> &PixelContainer {
        &self.fb
    }

    /// Count of sprites skipped when `OAM_SLOTS` (`128`) was full.
    pub const fn dropped_sprites(&self) -> u64 {
        self.dropped_sprites
    }

    /// Rasterize a verified [`FinalizedFrame`] into the `320x180` RGBA8 framebuffer
    /// and return its deterministic FNV-1a 64-bit hash (`fb_hash`).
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
        self.oam.clear_all();
        self.tile_cells.fill(TileCell::default());

        let mut tile_origin: Option<(i32, i32)> = None;
        let mut tiles_dirty = false;
        let mut oam_count = 0_usize;

        for item in frame.items() {
            match item.command {
                DrawCommand::Clear { color_rgba } => {
                    let clip = self.active_clip();
                    fill_rect_clipped(&mut self.fb, clip, clip, color_rgba);
                }
                DrawCommand::TileSpan {
                    tileset_id,
                    tile_index,
                    dst_x,
                    dst_y,
                    flip_flags,
                    palette_bank,
                    ..
                } => {
                    if tileset_id == 0 {
                        let (ox, oy) = match tile_origin {
                            Some(o) => o,
                            None => {
                                let shift_x = (-dst_x).rem_euclid(TILE_PX as i32);
                                let shift_y = (-dst_y).rem_euclid(TILE_PX as i32);
                                let o = (-shift_x, -shift_y);
                                tile_origin = Some(o);
                                o
                            }
                        };
                        let col = (dst_x - ox).div_euclid(TILE_PX as i32);
                        let row = (dst_y - oy).div_euclid(TILE_PX as i32);
                        if (0..LAYER_COLS as i32).contains(&col)
                            && (0..LAYER_ROWS as i32).contains(&row)
                        {
                            let idx = (row as usize) * (LAYER_COLS as usize) + (col as usize);
                            if let Some(cell) = self.tile_cells.get_mut(idx) {
                                *cell = TileCell::tile(tile_index)
                                    .with_bank(palette_bank)
                                    .with_flip((flip_flags & 1) != 0, (flip_flags & 2) != 0);
                                tiles_dirty = true;
                            }
                        }
                    } else {
                        blit_bg_tile_span(
                            &mut self.fb,
                            assets,
                            tile_index,
                            dst_x,
                            dst_y,
                            flip_flags,
                            palette_bank,
                        )?;
                    }
                }
                DrawCommand::Line {
                    x0,
                    y0,
                    x1,
                    y1,
                    color_rgba,
                } => {
                    if tiles_dirty {
                        self.flush_tile_layer(assets, tile_origin)?;
                        tiles_dirty = false;
                        tile_origin = None;
                    }
                    let clip = self.active_clip();
                    draw_line_clipped(&mut self.fb, clip, x0, y0, x1, y1, color_rgba);
                }
                DrawCommand::Sprite {
                    sheet_id,
                    frame_index,
                    dst_x,
                    dst_y,
                    flip_flags,
                    palette_bank,
                    ..
                } => {
                    if tiles_dirty {
                        self.flush_tile_layer(assets, tile_origin)?;
                        tiles_dirty = false;
                        tile_origin = None;
                    }
                    if oam_count < OAM_SLOTS {
                        let entry = OamEntry {
                            x: dst_x.clamp(-1024, 1023) as i16,
                            y: dst_y.clamp(-1024, 1023) as i16,
                            shape: SpriteShape::Square,
                            size: SpriteSize::Size1,
                            h_flip: (flip_flags & 1) != 0,
                            v_flip: (flip_flags & 2) != 0,
                            palette_bank,
                            priority: if sheet_id == 0 { 0 } else { 1 },
                            affine_slot: 0,
                            tile: frame_index,
                            hidden: false,
                            affine: false,
                            double_size: false,
                        };
                        self.oam.set_entry(oam_count, entry)?;
                        oam_count += 1;
                    } else {
                        self.dropped_sprites = self.dropped_sprites.saturating_add(1);
                    }
                }
                DrawCommand::PushClip { rect } => {
                    if tiles_dirty {
                        self.flush_tile_layer(assets, tile_origin)?;
                        tiles_dirty = false;
                        tile_origin = None;
                    }
                    if oam_count > 0 {
                        self.flush_oam_sprites(assets)?;
                        oam_count = 0;
                    }
                    let next = self.active_clip().intersect(rect).unwrap_or_default();
                    self.clip_stack.push(next);
                }
                DrawCommand::PopClip => {
                    if self.clip_stack.len() > 1 {
                        let _ = self.clip_stack.pop();
                    }
                }
                DrawCommand::FillRect { rect, color_rgba } => {
                    if tiles_dirty {
                        self.flush_tile_layer(assets, tile_origin)?;
                        tiles_dirty = false;
                        tile_origin = None;
                    }
                    if oam_count > 0 {
                        self.flush_oam_sprites(assets)?;
                        oam_count = 0;
                    }
                    let clip = self.active_clip();
                    fill_rect_clipped(&mut self.fb, clip, rect, color_rgba);
                }
            }
        }

        if tiles_dirty {
            self.flush_tile_layer(assets, tile_origin)?;
        }
        if oam_count > 0 {
            self.flush_oam_sprites(assets)?;
        }

        Ok(fnv1a_bytes(&self.fb.data))
    }

    fn active_clip(&self) -> IntRect {
        self.clip_stack
            .last()
            .copied()
            .unwrap_or_else(|| IntRect::new(0, 0, VIEW_W, VIEW_H))
    }

    fn flush_tile_layer(
        &mut self,
        assets: &VerifiedAssets,
        tile_origin: Option<(i32, i32)>,
    ) -> Result<(), RenderError> {
        let Some((ox, oy)) = tile_origin else {
            return Ok(());
        };
        let mut layer =
            TileLayer::attach(&self.tile_cells, LAYER_COLS, LAYER_ROWS, TILE_PX, TILE_PX)?;
        layer.parallax_x_q8 = PARALLAX_ONE;
        layer.parallax_y_q8 = PARALLAX_ONE;
        layer.wrap_x = WrapMode::Void;
        layer.wrap_y = WrapMode::Void;
        layer.color0_transparent = true;

        let tileset = Tileset::attach_tiles(
            BitDepth::Bpp4,
            &assets.bg_tile_bytes,
            TILE_PX,
            TILE_PX,
            BG_TILE_COUNT as u32,
        )?;
        let _ = render_layers_to_container(
            &[layer],
            &tileset,
            &assets.stage_palettes,
            TileCamera { x: -ox, y: -oy },
            None,
            &mut self.fb,
        )?;
        Ok(())
    }

    fn flush_oam_sprites(&mut self, assets: &VerifiedAssets) -> Result<(), RenderError> {
        let visible_count = self.oam.draw_order_into(&mut self.oam_order)?;
        let row_len = packed_row_len(BitDepth::Bpp4, TILE_PX)?;
        let clip = self.active_clip();
        let fb_w = i32::from(VIEW_W);

        for &slot_u8 in self.oam_order.iter().take(visible_count) {
            let slot = usize::from(slot_u8);
            let entry = *self.oam.entry(slot)?;
            let sprite_idx = usize::from(entry.tile).min(SPRITE_COUNT - 1);
            let start = sprite_idx * TILE_BYTES;
            let end = start + TILE_BYTES;
            let Some(tile_slice) = assets.sprite_bytes.get(start..end) else {
                continue;
            };
            let Some(palette) = assets
                .sprite_palettes
                .get(usize::from(entry.palette_bank))
                .or_else(|| assets.sprite_palettes.first())
            else {
                continue;
            };
            let img = IndexedImage::view(BitDepth::Bpp4, TILE_PX, TILE_PX, row_len, tile_slice)?;
            let (w, h) = entry.display_size();
            for dy in 0..(h as i32) {
                let sy = i32::from(entry.y) + dy;
                if sy < clip.y || sy >= clip.y + i32::from(clip.height) {
                    continue;
                }
                for dx in 0..(w as i32) {
                    let sx = i32::from(entry.x) + dx;
                    if sx < clip.x || sx >= clip.x + i32::from(clip.width) {
                        continue;
                    }
                    let Some((tx, ty)) = self.oam.texel_at(slot, sx, sy)? else {
                        continue;
                    };
                    let idx = img.index_at(tx, ty).unwrap_or(0);
                    if idx == 0 {
                        continue;
                    }
                    let rgba = palette.resolve(idx, true)?;
                    if rgba[3] == 0 {
                        continue;
                    }
                    let off = ((sy * fb_w + sx) as usize) * 4;
                    if let Some(px) = self.fb.data.get_mut(off..off + 4) {
                        px.copy_from_slice(&rgba);
                    }
                }
            }
        }
        self.oam.clear_all();
        Ok(())
    }
}

impl Default for HostRasterizer {
    fn default() -> Self {
        Self::new()
    }
}

fn blit_bg_tile_span(
    fb: &mut PixelContainer,
    assets: &VerifiedAssets,
    tile_index: u16,
    dst_x: i32,
    dst_y: i32,
    flip_flags: u8,
    palette_bank: u8,
) -> Result<(), RenderError> {
    let tid = usize::from(tile_index).min(BG_TILE_COUNT - 1);
    let start = tid * TILE_BYTES;
    let end = start + TILE_BYTES;
    let Some(slice) = assets.bg_tile_bytes.get(start..end) else {
        return Ok(());
    };
    let row_len = packed_row_len(BitDepth::Bpp4, TILE_PX)?;
    let img = IndexedImage::view(BitDepth::Bpp4, TILE_PX, TILE_PX, row_len, slice)?;
    let pal = assets
        .stage_palettes
        .get(usize::from(palette_bank))
        .unwrap_or(&assets.stage_palettes[0]);
    let opts = BlitOptions {
        color0_transparent: true,
        h_flip: (flip_flags & 1) != 0,
        v_flip: (flip_flags & 2) != 0,
    };
    let _ = blit_indexed_to_container(&img, pal, opts, fb, dst_x, dst_y)?;
    Ok(())
}

#[inline]
fn unpack_rgba(c: u32) -> [u8; 4] {
    [
        ((c >> 24) & 0xFF) as u8,
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
    ]
}

fn blend_pixel(dst: &mut [u8], src: [u8; 4]) {
    let a = u16::from(src[3]);
    if a == 255 {
        dst.copy_from_slice(&src);
    } else if a > 0 {
        let inv = 255 - a;
        dst[0] = ((u16::from(src[0]) * a + u16::from(dst[0]) * inv) / 255) as u8;
        dst[1] = ((u16::from(src[1]) * a + u16::from(dst[1]) * inv) / 255) as u8;
        dst[2] = ((u16::from(src[2]) * a + u16::from(dst[2]) * inv) / 255) as u8;
        dst[3] = 255;
    }
}

fn fill_rect_clipped(fb: &mut PixelContainer, clip: IntRect, rect: IntRect, color_rgba: u32) {
    let Some(area) = clip.intersect(rect) else {
        return;
    };
    let rgba = unpack_rgba(color_rgba);
    let fb_w = fb.width as i32;
    let x0 = area.x.max(0);
    let y0 = area.y.max(0);
    let x1 = (area.x + i32::from(area.width)).min(fb_w);
    let y1 = (area.y + i32::from(area.height)).min(fb.height as i32);

    for y in y0..y1 {
        for x in x0..x1 {
            let off = ((y * fb_w + x) as usize) * 4;
            if let Some(px) = fb.data.get_mut(off..off + 4) {
                blend_pixel(px, rgba);
            }
        }
    }
}

fn draw_line_clipped(
    fb: &mut PixelContainer,
    clip: IntRect,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color_rgba: u32,
) {
    let rgba = unpack_rgba(color_rgba);
    let fb_w = fb.width as i32;
    let dx = x1.saturating_sub(x0).abs();
    let dy = -y1.saturating_sub(y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    let min_x = clip.x.max(0);
    let min_y = clip.y.max(0);
    let max_x = (clip.x + i32::from(clip.width)).min(fb_w);
    let max_y = (clip.y + i32::from(clip.height)).min(fb.height as i32);

    // Bounded Bresenham loop (`<= 1024` steps, `CWE-835`).
    for _ in 0..1_024 {
        if (min_x..max_x).contains(&x0) && (min_y..max_y).contains(&y0) {
            let off = ((y0 * fb_w + x0) as usize) * 4;
            if let Some(px) = fb.data.get_mut(off..off + 4) {
                blend_pixel(px, rgba);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err.saturating_mul(2);
        if e2 >= dy {
            if x0 == x1 {
                break;
            }
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            if y0 == y1 {
                break;
            }
            err += dx;
            y0 += sy;
        }
    }
}

/// Render [`DuelWorld`] into a terminal ASCII viewport via `paint-vm-ascii`.
pub fn render_world_ascii(world: &DuelWorld) -> Result<String, RenderError> {
    let stage = world.stage();
    let cols = usize::from(STAGE_COLS);
    let rows = usize::from(STAGE_ROWS);
    let mut grid = vec![vec![' '; cols]; rows];

    for (idx, &tid) in stage.tiles.iter().enumerate() {
        let r = idx / cols;
        let c = idx % cols;
        grid[r][c] = match tid {
            tile_id::EMPTY => ' ',
            tile_id::STEEL | tile_id::PILLAR | tile_id::BORDER => '#',
            tile_id::GIRDER => '=',
            tile_id::HAZARD => '^',
            _ => '.',
        };
    }

    for ent in world.sorted_entities() {
        let tx = ent.x.div_euclid(crate::assets::TILE_SUBPX);
        let ty = ent.y.div_euclid(crate::assets::TILE_SUBPX);
        if (0..STAGE_COLS as i32).contains(&tx) && (0..STAGE_ROWS as i32).contains(&ty) {
            let ch = match ent.kind {
                EntityKind::Bolt => '*',
                EntityKind::Spark => '+',
                EntityKind::PowerUp => match ent.powerup {
                    PowerUpKind::Heal => 'H',
                    PowerUpKind::Energy => 'E',
                },
            };
            grid[ty as usize][tx as usize] = ch;
        }
    }

    for (p_idx, f) in world.fighters().iter().enumerate() {
        let tx = (f.body.x + f.body.w / 2).div_euclid(crate::assets::TILE_SUBPX);
        let ty = (f.body.y + f.body.h / 2).div_euclid(crate::assets::TILE_SUBPX);
        if (0..STAGE_COLS as i32).contains(&tx) && (0..STAGE_ROWS as i32).contains(&ty) {
            let ch = if f.hp <= 0 {
                'x'
            } else if f.attack_ticks > 0 {
                if p_idx == 0 {
                    '>'
                } else {
                    '<'
                }
            } else if f.parry_ticks > 0 {
                'O'
            } else if p_idx == 0 {
                '1'
            } else {
                '2'
            };
            grid[ty as usize][tx as usize] = ch;
        }
    }

    let fighters = world.fighters();
    let winner_str = match world.winner() {
        Some(0) => "P1 WIN",
        Some(1) => "P2 WIN",
        None => "LIVE",
        _ => "DRAW",
    };
    let hud = format!(
        "S{}:{} R{} T{} | P1 HP:{:3} W:{} | P2 HP:{:3} W:{} [{}]",
        world.stage_index(),
        stage.name,
        world.round(),
        world.tick(),
        fighters[0].hp,
        fighters[0].wins,
        fighters[1].hp,
        fighters[1].wins,
        winner_str,
    );

    let mut instructions = Vec::with_capacity(rows + 2);
    instructions.push(PaintInstruction::Text(PaintText {
        base: PaintBase::default(),
        x: 0.0,
        y: 0.0,
        text: hud,
        font_ref: None,
        font_size: 1.0,
        fill: Some("#ffffff".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    for (r_idx, row) in grid.iter().enumerate() {
        let line: String = row.iter().collect();
        instructions.push(PaintInstruction::Text(PaintText {
            base: PaintBase::default(),
            x: 0.0,
            y: (r_idx + 1) as f64,
            text: line,
            font_ref: None,
            font_size: 1.0,
            fill: Some("#d0d8e0".to_string()),
            text_align: Some(TextAlign::Left),
        }));
    }

    instructions.push(PaintInstruction::Text(PaintText {
        base: PaintBase::default(),
        x: 0.0,
        y: (rows + 1) as f64,
        text: "1=P1 2=P2 #=Solid ==Girder ^=Hazard *=Bolt H/E=Powerup".to_string(),
        font_ref: None,
        font_size: 1.0,
        fill: Some("#90a0b0".to_string()),
        text_align: Some(TextAlign::Left),
    }));

    let scene = PaintScene {
        width: 72.0,
        height: (rows + 2) as f64,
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

/// Deterministic 64-bit FNV-1a hash over raw bytes.
pub fn fnv1a_bytes(data: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Deterministic 64-bit FNV-1a mix for mono PCM16 samples.
pub fn fnv1a_mix_pcm16(mut hash: u64, samples: &[i16]) -> u64 {
    for &s in samples {
        let le = s.to_le_bytes();
        hash ^= u64::from(le[0]);
        hash = hash.wrapping_mul(FNV_PRIME);
        hash ^= u64::from(le[1]);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

struct DuelSfxBank {
    jump: SfxPatch,
    melee: SfxPatch,
    bolt: SfxPatch,
    hit: SfxPatch,
    parry: SfxPatch,
    ko: SfxPatch,
    powerup: SfxPatch,
}

impl DuelSfxBank {
    fn build(sr: u32) -> Result<Self, SfxError> {
        let half = UNITY_GAIN_Q16 / 2;
        Ok(Self {
            jump: SfxPatch::create_patch(
                Waveform::Square {
                    duty_q16: DUTY_25_PERCENT,
                },
                320,
                640,
                1_600,
                AdsrEnvelope::from_ms(2, 55, 0, 10, sr)?,
                0,
                half,
            )?,
            melee: SfxPatch::create_patch(
                Waveform::Triangle,
                520,
                220,
                2_400,
                AdsrEnvelope::from_ms(1, 70, 0, 15, sr)?,
                0,
                half,
            )?,
            bolt: SfxPatch::create_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                880,
                440,
                1_800,
                AdsrEnvelope::from_ms(1, 60, 0, 10, sr)?,
                0,
                half,
            )?,
            hit: SfxPatch::create_patch(
                Waveform::LfsrNoise { short_mode: false },
                1_800,
                360,
                5_000,
                AdsrEnvelope::from_ms(1, 120, 0, 20, sr)?,
                0,
                UNITY_GAIN_Q16,
            )?,
            parry: SfxPatch::create_arpeggio_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                784,
                784,
                0,
                1_600,
                1_568,
                AdsrEnvelope::from_ms(1, 50, 20_000, 40, sr)?,
                2_000,
                half,
            )?,
            ko: SfxPatch::create_arpeggio_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                440,
                220,
                0,
                3_000,
                880,
                AdsrEnvelope::from_ms(4, 140, 30_000, 120, sr)?,
                4_000,
                UNITY_GAIN_Q16,
            )?,
            powerup: SfxPatch::create_arpeggio_patch(
                Waveform::Triangle,
                523,
                523,
                0,
                2_200,
                1_047,
                AdsrEnvelope::from_ms(2, 70, 30_000, 60, sr)?,
                2_400,
                half,
            )?,
        })
    }
}

/// Deterministic PCM16 audio mixing pipeline (`arcade-sfx` + `audio-mixer-realtime` + `pcm-audio`).
pub struct AudioPipeline {
    bank: SfxBank<4>,
    patches: DuelSfxBank,
    /// Staging SPSC ring buffer.
    pub ring: PcmRingBuffer<AUDIO_RING_CAPACITY>,
    /// Fixed-point mixer state.
    pub mixer: RealtimeMixerState,
    scratch: [i16; MAX_AUDIO_FRAME_SAMPLES],
    ring_pop: [i16; MAX_AUDIO_FRAME_SAMPLES],
    mixed_out: [i16; MAX_AUDIO_FRAME_SAMPLES],
    /// Total mono samples mixed across the session.
    pub total_samples_mixed: u64,
    /// Cumulative FNV-1a digest over all mixed PCM16 samples.
    pub audio_hash: u64,
}

impl AudioPipeline {
    /// Allocate and initialize the deterministic audio pipeline at `sample_rate_hz`.
    pub fn new(sample_rate_hz: u32) -> Result<Self, RenderError> {
        let bank = SfxBank::empty(sample_rate_hz)?;
        let patches = DuelSfxBank::build(sample_rate_hz)?;
        let mixer = RealtimeMixerState::new(sample_rate_hz)?;
        Ok(Self {
            bank,
            patches,
            ring: PcmRingBuffer::empty(),
            mixer,
            scratch: [0_i16; MAX_AUDIO_FRAME_SAMPLES],
            ring_pop: [0_i16; MAX_AUDIO_FRAME_SAMPLES],
            mixed_out: [0_i16; MAX_AUDIO_FRAME_SAMPLES],
            total_samples_mixed: 0,
            audio_hash: FNV_OFFSET_BASIS,
        })
    }

    /// Trigger sound effects matching `sfx_mask` (`SFX_*` bits from [`DuelWorld`]).
    pub fn trigger_flags(&mut self, sfx_mask: u32) -> Result<(), RenderError> {
        if (sfx_mask & SFX_JUMP) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.jump)?;
        }
        if (sfx_mask & SFX_MELEE) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.melee)?;
        }
        if (sfx_mask & SFX_BOLT) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.bolt)?;
        }
        if (sfx_mask & SFX_HIT) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.hit)?;
        }
        if (sfx_mask & SFX_PARRY) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.parry)?;
        }
        if (sfx_mask & SFX_KO) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.ko)?;
        }
        if (sfx_mask & SFX_POWERUP) != 0 {
            let _ = self.bank.trigger_bank_patch(self.patches.powerup)?;
        }
        Ok(())
    }

    /// Synthesize and mix `sample_count` mono PCM16 samples for one 60 Hz frame.
    pub fn step_audio_frame(&mut self, sample_count: usize) -> Result<usize, RenderError> {
        let capped = sample_count.clamp(1, MAX_AUDIO_FRAME_SAMPLES);
        let slice = &mut self.scratch[..capped];
        let _ = mix_bank_into(&mut self.bank, slice)?;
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
            gain_q16: MIXER_UNITY_Q16,
            pan_q16: 0,
            pitch_step_q16: MIXER_UNITY_Q16,
            phase_q16: 0,
            looping: false,
        };
        for slot in self.mixer.slots.iter_mut().skip(1) {
            slot.active = false;
        }

        let src = &self.ring_pop[..popped];
        let dst = &mut self.mixed_out[..popped];
        let written = mix_channels_into(&mut self.mixer, &[src], dst)?;
        self.total_samples_mixed = self.total_samples_mixed.saturating_add(written as u64);
        self.audio_hash = fnv1a_mix_pcm16(self.audio_hash, &dst[..written]);
        Ok(written)
    }

    /// Export the most recently mixed frame as a [`PcmAudio`] buffer.
    pub fn last_pcm_audio(&self, sample_count: usize) -> Result<PcmAudio, RenderError> {
        let capped = sample_count.clamp(1, MAX_AUDIO_FRAME_SAMPLES);
        Ok(export_to_pcm_audio(
            &self.mixed_out[..capped],
            self.mixer.sample_rate_hz,
        )?)
    }
}
