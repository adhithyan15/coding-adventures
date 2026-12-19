//! # Composited 2D Renderer (`tilemap2d` + `sprite-oam` + `palette-indexed` -> `pixel-container`)
//!
//! ```text
//!   Camera2D (camera2d-viewport)
//!     │  parallax_scroll_px(far 1/4, near 1/2, main 1/1)   ← pixel-snapped + shake
//!     ▼
//!   tilemap2d::render_layers_to_container   (sky clear → far mountains → near hills → playfield)
//!     │  4 bpp Tileset + 4 Palette banks (palette-indexed)
//!     ▼
//!   sprite-oam::OamTable  (player, coins, springs, flags, beetles, pops)
//!     │  draw_order_into (back-to-front) + texel_at (h-flip aware)
//!     ▼
//!   PixelContainer RGBA8 320x180 ──► FNV-1a 64 framebuffer hash
//! ```
//!
//! The same game state always produces the same bytes, so the framebuffer
//! hash doubles as a golden-image regression check. [`render_ascii`] draws a
//! tile-resolution text view of the same camera window for terminals.

use crate::art::{
    build_palette_banks, build_tileset_data, sprite_texel, ART_DEPTH, BANK_COUNT, BANK_FAR,
    BANK_FLASH, BANK_MAIN, BANK_NEAR, SKY_RGBA, SPR_GOAL_POLE, TILE_CLOUD, TILE_COUNT, TILE_HILL,
    TILE_HILL_TOP, TILE_MOUNTAIN, TILE_PEAK, TILE_PLANK, TILE_PX, TILE_SLOPE, TILE_SPIKES,
    TILE_STONE,
};
use crate::game::{EntityKind, Game, GameError, PlayerState, TILE_SUBPX, VIEW_H, VIEW_W};
use camera2d_viewport::{CameraError, ParallaxLayer};
use palette_indexed::{Palette, PaletteError};
use physics2d_kinematic::SUBPX_PER_PX;
use pixel_container::PixelContainer;
use sprite_oam::{OamEntry, OamError, OamTable, SpriteShape, SpriteSize, OAM_SLOTS};
use tilemap2d::{Camera, TileCell, TileLayer, TilemapError, Tileset, WrapMode};

/// Far backdrop width in tiles (wraps horizontally).
pub const FAR_COLS: u32 = 40;
/// Near backdrop width in tiles (wraps horizontally).
pub const NEAR_COLS: u32 = 32;
/// Backdrop height in tiles.
pub const BACKDROP_ROWS: u32 = 12;
/// ASCII viewport width in tiles.
pub const ASCII_COLS: i32 = 21;
/// ASCII viewport height in tiles.
pub const ASCII_ROWS: i32 = 12;

/// Errors raised by the presentation pipeline.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderError {
    /// Palette / packing failure.
    Palette(PaletteError),
    /// Tilemap rendering failure.
    Tilemap(TilemapError),
    /// Sprite OAM failure.
    Oam(OamError),
    /// Camera parallax failure.
    Camera(CameraError),
    /// Game accessor failure.
    Game(GameError),
}

impl core::fmt::Display for RenderError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Palette(e) => write!(f, "palette error: {e:?}"),
            Self::Tilemap(e) => write!(f, "tilemap error: {e:?}"),
            Self::Oam(e) => write!(f, "sprite OAM error: {e:?}"),
            Self::Camera(e) => write!(f, "camera error: {e:?}"),
            Self::Game(e) => write!(f, "{e}"),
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
impl From<CameraError> for RenderError {
    fn from(v: CameraError) -> Self {
        Self::Camera(v)
    }
}
impl From<GameError> for RenderError {
    fn from(v: GameError) -> Self {
        Self::Game(v)
    }
}

fn build_far_backdrop() -> Vec<TileCell> {
    let mut cells = vec![TileCell::default(); (FAR_COLS * BACKDROP_ROWS) as usize];
    let rows = BACKDROP_ROWS as i32;
    let cols = FAR_COLS as i32;
    // (peak column, height in tiles)
    for (pc, height) in [(5i32, 6i32), (15, 4), (26, 7), (35, 5)] {
        for i in 0..height {
            let row = rows - height + i;
            for dx in -i..=i {
                let col = (pc + dx).rem_euclid(cols);
                let tile = if i == 0 {
                    TileCell::tile(TILE_PEAK)
                } else if dx == -i {
                    TileCell::tile(TILE_SLOPE)
                } else if dx == i {
                    TileCell::tile(TILE_SLOPE).with_flip(true, false)
                } else {
                    TileCell::tile(TILE_MOUNTAIN)
                };
                if let Some(c) = cells.get_mut((row * cols + col) as usize) {
                    // Never overwrite a mountain body with another slope.
                    if c.tile_id != TILE_MOUNTAIN {
                        *c = tile.with_bank(BANK_FAR);
                    }
                }
            }
        }
    }
    cells
}

fn build_near_backdrop() -> Vec<TileCell> {
    let mut cells = vec![TileCell::default(); (NEAR_COLS * BACKDROP_ROWS) as usize];
    let cols = NEAR_COLS as i32;
    let mut put = |col: i32, row: i32, tile: TileCell| {
        if let Some(c) = cells.get_mut((row * cols + col.rem_euclid(cols)) as usize) {
            *c = tile.with_bank(BANK_NEAR);
        }
    };
    for (col, row, len) in [(2i32, 1i32, 3i32), (13, 2, 2), (22, 0, 4), (29, 3, 2)] {
        for dx in 0..len {
            put(col + dx, row, TileCell::tile(TILE_CLOUD));
        }
    }
    for (start, len, top) in [(1i32, 6i32, 9i32), (10, 4, 10), (17, 8, 8), (27, 4, 10)] {
        for dx in 0..len {
            put(start + dx, top, TileCell::tile(TILE_HILL_TOP));
            for row in top + 1..BACKDROP_ROWS as i32 {
                put(start + dx, row, TileCell::tile(TILE_HILL));
            }
        }
    }
    cells
}

const fn hidden_order() -> [u8; OAM_SLOTS] {
    [0u8; OAM_SLOTS]
}

/// Software renderer owning every presentation buffer (allocated once).
pub struct Renderer {
    tileset_data: Vec<u8>,
    banks: [Palette; BANK_COUNT],
    far_cells: Vec<TileCell>,
    near_cells: Vec<TileCell>,
    oam: OamTable,
    order: [u8; OAM_SLOTS],
    fb: PixelContainer,
    far_parallax: ParallaxLayer,
    near_parallax: ParallaxLayer,
    main_parallax: ParallaxLayer,
    dropped_sprites: u64,
}

impl Renderer {
    /// Allocate the 320x180 RGBA8 framebuffer, tileset, palettes, and backdrops.
    pub fn new() -> Result<Self, RenderError> {
        Ok(Self {
            tileset_data: build_tileset_data()?,
            banks: build_palette_banks()?,
            far_cells: build_far_backdrop(),
            near_cells: build_near_backdrop(),
            oam: OamTable::blank_table(),
            order: hidden_order(),
            fb: PixelContainer::new(u32::from(VIEW_W), u32::from(VIEW_H)),
            far_parallax: ParallaxLayer::new(1, 4, 1, 8, 0, 0)?,
            near_parallax: ParallaxLayer::new(1, 2, 1, 4, 0, 0)?,
            main_parallax: ParallaxLayer::new(1, 1, 1, 1, 0, 0)?,
            dropped_sprites: 0,
        })
    }

    /// The most recently rendered framebuffer.
    pub const fn framebuffer(&self) -> &PixelContainer {
        &self.fb
    }

    /// Sprites skipped because all 128 OAM slots were in use.
    pub const fn dropped_sprites(&self) -> u64 {
        self.dropped_sprites
    }

    /// Render `game` into the framebuffer and return its FNV-1a 64 hash.
    pub fn render(&mut self, game: &Game) -> Result<u64, RenderError> {
        let camera = game.camera();
        let to_i32 = |v: i64| i32::try_from(v).unwrap_or(0);
        let (far_x, far_y) = camera.parallax_scroll_px(&self.far_parallax)?;
        let (near_x, near_y) = camera.parallax_scroll_px(&self.near_parallax)?;
        let (main_x, main_y) = camera.parallax_scroll_px(&self.main_parallax)?;

        let tileset =
            Tileset::attach_tiles(ART_DEPTH, &self.tileset_data, TILE_PX, TILE_PX, TILE_COUNT)?;
        let mut far =
            TileLayer::attach(&self.far_cells, FAR_COLS, BACKDROP_ROWS, TILE_PX, TILE_PX)?;
        far.parallax_x_q8 = 0;
        far.parallax_y_q8 = 0;
        far.scroll_x = to_i32(far_x);
        far.scroll_y = to_i32(far_y) + 12;
        far.wrap_y = WrapMode::Void;

        let mut near =
            TileLayer::attach(&self.near_cells, NEAR_COLS, BACKDROP_ROWS, TILE_PX, TILE_PX)?;
        near.parallax_x_q8 = 0;
        near.parallax_y_q8 = 0;
        near.scroll_x = to_i32(near_x);
        near.scroll_y = to_i32(near_y) + 8;
        near.wrap_y = WrapMode::Void;

        let stage = game.stage();
        let mut main = TileLayer::attach(
            &stage.cells,
            u32::from(stage.width),
            u32::from(stage.height),
            TILE_PX,
            TILE_PX,
        )?;
        main.parallax_x_q8 = 0;
        main.parallax_y_q8 = 0;
        main.scroll_x = to_i32(main_x);
        main.scroll_y = to_i32(main_y);
        main.wrap_x = WrapMode::Void;
        main.wrap_y = WrapMode::Void;

        let _ = tilemap2d::render_layers_to_container(
            &[far, near, main],
            &tileset,
            &self.banks,
            Camera { x: 0, y: 0 },
            Some(SKY_RGBA),
            &mut self.fb,
        )?;

        self.build_oam(game)?;
        self.composite_sprites()?;
        Ok(crate::game::fnv1a_fold(
            crate::game::FNV_OFFSET,
            &self.fb.data,
        ))
    }

    fn build_oam(&mut self, game: &Game) -> Result<(), RenderError> {
        self.oam.clear_all();
        let camera = game.camera();
        let mut slot = 0usize;
        let mut push = |oam: &mut OamTable,
                        dropped: &mut u64,
                        world: (i32, i32),
                        tile: u16,
                        h_flip: bool,
                        bank: u8,
                        priority: u8|
         -> Result<(), RenderError> {
            let (sx, sy) = camera.world_to_screen_px(world.0, world.1);
            let on_screen = sx > -(TILE_PX as i32)
                && sx < i32::from(VIEW_W)
                && sy > -(TILE_PX as i32)
                && sy < i32::from(VIEW_H);
            if !on_screen {
                return Ok(());
            }
            if slot >= OAM_SLOTS {
                *dropped = dropped.saturating_add(1);
                return Ok(());
            }
            let (Ok(x), Ok(y)) = (i16::try_from(sx), i16::try_from(sy)) else {
                return Ok(());
            };
            oam.set_entry(
                slot,
                OamEntry {
                    x,
                    y,
                    shape: SpriteShape::Square,
                    size: SpriteSize::Size1,
                    h_flip,
                    v_flip: false,
                    palette_bank: bank,
                    priority,
                    affine_slot: 0,
                    tile,
                    hidden: false,
                    affine: false,
                    double_size: false,
                },
            )?;
            slot += 1;
            Ok(())
        };

        // Player first so it always wins a slot.
        let body = game.body();
        let pf = game.player_frame()?;
        let flash = matches!(game.player_state(), PlayerState::Hurt { .. })
            && (game.tick() / 4).is_multiple_of(2);
        push(
            &mut self.oam,
            &mut self.dropped_sprites,
            (body.x - 3 * SUBPX_PER_PX, body.y - 2 * SUBPX_PER_PX),
            pf.sprite_tile,
            (game.facing() < 0) ^ pf.flip_x,
            if flash { BANK_FLASH } else { BANK_MAIN },
            0,
        )?;

        for (_, e) in game.entities() {
            let f = game.entity_frame(e)?;
            let (ox, oy) = e.sprite_origin();
            match e.kind {
                EntityKind::Goal => {
                    // Three-tile flagpole: pennant on top, two pole segments.
                    push(
                        &mut self.oam,
                        &mut self.dropped_sprites,
                        (ox, oy - 2 * TILE_SUBPX),
                        f.sprite_tile,
                        f.flip_x,
                        BANK_MAIN,
                        1,
                    )?;
                    for dy in [TILE_SUBPX, 0] {
                        push(
                            &mut self.oam,
                            &mut self.dropped_sprites,
                            (ox, oy - dy),
                            SPR_GOAL_POLE,
                            false,
                            BANK_MAIN,
                            1,
                        )?;
                    }
                }
                kind => {
                    let flip = f.flip_x ^ (kind == EntityKind::Patrol && e.dir > 0);
                    let prio = if kind == EntityKind::Pop { 0 } else { 1 };
                    push(
                        &mut self.oam,
                        &mut self.dropped_sprites,
                        (ox, oy),
                        f.sprite_tile,
                        flip,
                        BANK_MAIN,
                        prio,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn composite_sprites(&mut self) -> Result<(), RenderError> {
        let n = self.oam.draw_order_into(&mut self.order)?;
        let width = i32::from(VIEW_W);
        let height = i32::from(VIEW_H);
        for &slot in self.order.iter().take(n) {
            let slot = usize::from(slot);
            let entry = *self.oam.entry(slot)?;
            let Some(palette) = self.banks.get(usize::from(entry.palette_bank)) else {
                continue;
            };
            let (w, h) = entry.display_size();
            for dy in 0..h as i32 {
                let sy = i32::from(entry.y) + dy;
                if !(0..height).contains(&sy) {
                    continue;
                }
                for dx in 0..w as i32 {
                    let sx = i32::from(entry.x) + dx;
                    if !(0..width).contains(&sx) {
                        continue;
                    }
                    let Some((tx, ty)) = self.oam.texel_at(slot, sx, sy)? else {
                        continue;
                    };
                    let index = sprite_texel(entry.tile, tx, ty);
                    if index == 0 {
                        continue;
                    }
                    let rgba = palette.resolve(index, true)?;
                    if rgba[3] == 0 {
                        continue;
                    }
                    // sx, sy are within the viewport, so the offset is in bounds.
                    let offset = ((sy * width + sx) as usize) * 4;
                    if let Some(px) = self.fb.data.get_mut(offset..offset + 4) {
                        px.copy_from_slice(&rgba);
                    }
                }
            }
        }
        Ok(())
    }
}

/// ASCII glyph for a playfield tile.
fn tile_char(tile_id: u16) -> u8 {
    match tile_id {
        0 => b' ',
        TILE_STONE => b'B',
        TILE_PLANK => b'=',
        TILE_SPIKES => b'^',
        _ => b'#',
    }
}

/// Render a tile-resolution ASCII view of the camera window plus a HUD line.
pub fn render_ascii(game: &Game) -> String {
    let stage = game.stage();
    let (ox, oy) = game.camera().unshaken_pixel_origin();
    let tx0 = ox.div_euclid(TILE_PX as i32);
    let ty0 = oy.div_euclid(TILE_PX as i32);
    let cols = ASCII_COLS as usize;
    let rows = ASCII_ROWS as usize;
    let mut grid = vec![b' '; cols * rows];

    for (r, row) in grid.chunks_exact_mut(cols).enumerate() {
        for (c, ch) in row.iter_mut().enumerate() {
            let tx = tx0 + c as i32;
            let ty = ty0 + r as i32;
            if tx < 0 || ty < 0 || tx >= i32::from(stage.width) || ty >= i32::from(stage.height) {
                continue;
            }
            let idx = (ty as usize) * usize::from(stage.width) + tx as usize;
            *ch = stage
                .cells
                .get(idx)
                .map_or(b' ', |cell| tile_char(cell.tile_id));
        }
    }

    let mut plot = |x_sub: i32, y_sub: i32, ch: u8| {
        let tx = x_sub.div_euclid(TILE_SUBPX) - tx0;
        let ty = y_sub.div_euclid(TILE_SUBPX) - ty0;
        if (0..ASCII_COLS).contains(&tx) && (0..ASCII_ROWS).contains(&ty) {
            if let Some(cell) = grid.get_mut(ty as usize * cols + tx as usize) {
                *cell = ch;
            }
        }
    };
    for (_, e) in game.entities() {
        let ch = match e.kind {
            EntityKind::Coin => b'o',
            EntityKind::Spring => b's',
            EntityKind::Checkpoint => {
                if e.active {
                    b'C'
                } else {
                    b'c'
                }
            }
            EntityKind::Patrol => b'e',
            EntityKind::Goal => b'F',
            EntityKind::Pop => b'*',
        };
        plot(e.x + e.w / 2, e.y + e.h - 1, ch);
    }
    let body = game.body();
    let pch = match game.player_state() {
        PlayerState::Playing => b'@',
        PlayerState::Hurt { .. } => b'x',
        PlayerState::Cleared => b'!',
    };
    plot(body.x + body.w / 2, body.y + body.h / 2, pch);

    let mut out = String::with_capacity((cols + 3) * (rows + 3) + 96);
    let border = format!("+{}+\n", "-".repeat(cols));
    out.push_str(&border);
    for row in grid.chunks_exact(cols) {
        out.push('|');
        out.extend(row.iter().map(|&b| char::from(b)));
        out.push_str("|\n");
    }
    out.push_str(&border);
    out.push_str(&format!(
        "Stage {}: {} | tick {} | coins {}/{} | deaths {}{}\n",
        game.stage_index(),
        stage.name,
        game.tick(),
        game.coins(),
        game.coins_total(),
        game.deaths(),
        if game.cleared() {
            " | STAGE CLEAR!"
        } else {
            ""
        }
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tilemap2d::FLAG_FLIP_H;

    #[test]
    fn backdrops_are_sized_and_use_their_banks() {
        let far = build_far_backdrop();
        assert_eq!(far.len(), (FAR_COLS * BACKDROP_ROWS) as usize);
        assert!(far
            .iter()
            .any(|c| c.tile_id == TILE_PEAK && c.palette_bank == BANK_FAR));
        assert!(far.iter().any(|c| c.flags & FLAG_FLIP_H != 0));
        let near = build_near_backdrop();
        assert!(near
            .iter()
            .any(|c| c.tile_id == TILE_CLOUD && c.palette_bank == BANK_NEAR));
    }

    #[test]
    fn render_is_deterministic_and_not_blank() {
        let game = Game::new(1, 3).expect("game");
        let mut a = Renderer::new().expect("renderer");
        let mut b = Renderer::new().expect("renderer");
        let ha = a.render(&game).expect("render a");
        let hb = b.render(&game).expect("render b");
        assert_eq!(ha, hb);
        let fb = a.framebuffer();
        assert_eq!(fb.data.len(), usize::from(VIEW_W) * usize::from(VIEW_H) * 4);
        let sky = fb
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p == SKY_RGBA)
            .count();
        assert!(sky > 0 && sky < usize::from(VIEW_W) * usize::from(VIEW_H));
    }

    #[test]
    fn ascii_view_shows_player_and_hud() {
        let game = Game::new(1, 3).expect("game");
        let text = render_ascii(&game);
        assert!(text.contains('@'));
        assert!(text.contains("Stage 1: Sunlit Meadow"));
        assert_eq!(text.lines().count(), ASCII_ROWS as usize + 3);
    }
}
