//! # Indexed Pixel Art (`palette-indexed` + `tilemap2d` + `sprite-oam` assets)
//!
//! Every pixel in the game is drawn from tiny **8x8 glyphs** written as
//! strings, one character per palette index. Glyphs are doubled to 16x16 when
//! packed into the `tilemap2d` [`Tileset`](tilemap2d::Tileset) or sampled by
//! `sprite-oam` 16x16 sprites, giving a chunky, crisp "2x pixel" look without
//! a single image file.
//!
//! ```text
//!   glyph char ──► palette index (0..=15, 4 bpp) ──► Palette bank ──► RGBA8
//!      'r'      ──►        10                   ──►   bank 0     ──► #e03838
//! ```
//!
//! ## Character legend
//!
//! | char | idx | colour (bank 0)   | char | idx | colour (bank 0)   |
//! |------|-----|-------------------|------|-----|-------------------|
//! | `.`  | 0   | transparent       | `y`  | 8   | gold              |
//! | `k`  | 1   | outline black     | `o`  | 9   | orange            |
//! | `w`  | 2   | white             | `r`  | 10  | red               |
//! | `c`  | 3   | sky blue          | `s`  | 11  | skin              |
//! | `g`  | 4   | grass green       | `b`  | 12  | blue              |
//! | `G`  | 5   | dark green        | `l`  | 13  | light grey        |
//! | `d`  | 6   | dirt brown        | `L`  | 14  | dark grey         |
//! | `D`  | 7   | dark brown        | `p`  | 15  | purple            |
//!
//! Index `0` is always transparent: `tilemap2d` layers set
//! `color0_transparent`, and the sprite compositor skips
//! [`palette_indexed::TRANSPARENT`] texels.

use palette_indexed::{pack_row_into, BitDepth, Palette, PaletteError, Rgba8};

/// Logical tile / sprite edge length in pixels (glyphs are doubled 8 -> 16).
pub const TILE_PX: u32 = 16;

/// Glyph edge length in pixels before doubling.
pub const GLYPH_PX: usize = 8;

/// Bit depth shared by the tileset and every palette bank (16 colours).
pub const ART_DEPTH: BitDepth = BitDepth::Bpp4;

/// Packed bytes per 16-pixel row at 4 bpp.
pub const TILE_ROW_BYTES: usize = 8;

/// Packed bytes per 16x16 tile at 4 bpp.
pub const TILE_BYTES: usize = TILE_ROW_BYTES * TILE_PX as usize;

/// Palette bank used by the playfield tiles and every sprite.
pub const BANK_MAIN: u8 = 0;
/// Palette bank used by the distant mountain parallax layer (hazy blues).
pub const BANK_FAR: u8 = 1;
/// Palette bank used by the near hills / clouds parallax layer.
pub const BANK_NEAR: u8 = 2;
/// Palette bank used to flash the player white while hurt.
pub const BANK_FLASH: u8 = 3;
/// Number of palette banks.
pub const BANK_COUNT: usize = 4;

/// Sky colour cleared behind every layer.
pub const SKY_RGBA: Rgba8 = [0x78, 0xc8, 0xf8, 0xff];

// ---------------------------------------------------------------------------
// Tile ids (index into the tilemap2d Tileset; 0 is tilemap2d::EMPTY_TILE)
// ---------------------------------------------------------------------------

/// Grass-topped ground.
pub const TILE_GRASS: u16 = 1;
/// Plain dirt ground (below another ground tile).
pub const TILE_DIRT: u16 = 2;
/// Stone brick block.
pub const TILE_STONE: u16 = 3;
/// One-way wooden plank (pass through from below).
pub const TILE_PLANK: u16 = 4;
/// Spikes (hazard).
pub const TILE_SPIKES: u16 = 5;
/// Mountain body fill (far parallax).
pub const TILE_MOUNTAIN: u16 = 6;
/// Snowy mountain peak (far parallax).
pub const TILE_PEAK: u16 = 7;
/// Mountain left slope; mirrored with `FLAG_FLIP_H` for the right slope.
pub const TILE_SLOPE: u16 = 8;
/// Puffy cloud (near parallax).
pub const TILE_CLOUD: u16 = 9;
/// Rounded hill top (near parallax).
pub const TILE_HILL_TOP: u16 = 10;
/// Hill body fill (near parallax).
pub const TILE_HILL: u16 = 11;
/// Number of tiles in the tileset (including the blank tile 0).
pub const TILE_COUNT: u32 = 12;

const BLANK: [&str; 8] = [
    "........", "........", "........", "........", "........", "........", "........", "........",
];

/// 8x8 glyphs for every tile id, `TILE_GLYPHS[id]`.
pub const TILE_GLYPHS: [[&str; 8]; TILE_COUNT as usize] = [
    BLANK,
    // 1 grass
    [
        "gggggggg", "gGgggGgg", "GdGdGdGd", "dddddddd", "ddDddddd", "dddddDdd", "dDdddddd",
        "ddddddDd",
    ],
    // 2 dirt
    [
        "dddddddd", "ddDddddd", "dddddDdd", "dDdddddd", "ddddddDd", "dddDdddd", "Dddddddd",
        "dddddDdd",
    ],
    // 3 stone
    [
        "lllllllL", "lwwwwwlL", "lwlllllL", "lwlllllL", "lwlllllL", "lwlllllL", "llllllLL",
        "LLLLLLLk",
    ],
    // 4 plank (one-way)
    [
        "DDDDDDDD", "oooooooo", "odoodood", "DDDDDDDD", ".D....D.", ".D....D.", "........",
        "........",
    ],
    // 5 spikes
    [
        "........", "........", ".w...w..", ".wl..wl.", "wllLwllL", "wllLwllL", "LLLLLLLL",
        "kkkkkkkk",
    ],
    // 6 mountain fill
    [
        "LLLLLLLL", "LLLlLLLL", "LLLLLLLL", "LLLLLLlL", "LLLLLLLL", "LlLLLLLL", "LLLLLLLL",
        "LLLLlLLL",
    ],
    // 7 peak
    [
        "...ww...", "..wwww..", "..wLLw..", ".LLLLLL.", ".LLLLLL.", "LLLLLLLL", "LLLLLLLL",
        "LLLLLLLL",
    ],
    // 8 slope (left side)
    [
        ".......L", "......LL", ".....LLL", "....LLLL", "...LLLLL", "..LLLLLL", ".LLLLLLL",
        "LLLLLLLL",
    ],
    // 9 cloud
    [
        "........", "..www...", ".wwwww..", "wwwwwwww", "wwwwwwww", ".llllll.", "........",
        "........",
    ],
    // 10 hill top
    [
        "..gggg..", ".gggggg.", "gggGgggg", "gggggggg", "ggggGggg", "gGgggggg", "gggggggg",
        "gggggGgg",
    ],
    // 11 hill fill
    [
        "gggggggg", "ggGggggg", "gggggGgg", "gggggggg", "gGgggggg", "ggggggGg", "gggggggg",
        "gggGgggg",
    ],
];

// ---------------------------------------------------------------------------
// Sprite glyph ids (OamEntry::tile / AnimFrame::sprite_tile)
// ---------------------------------------------------------------------------

/// Player idle frame 0.
pub const SPR_P_IDLE0: u16 = 0;
/// Player idle frame 1 (breathing).
pub const SPR_P_IDLE1: u16 = 1;
/// Player run frame 0 (legs apart).
pub const SPR_P_RUN0: u16 = 2;
/// Player run frame 1 (legs together).
pub const SPR_P_RUN1: u16 = 3;
/// Player rising.
pub const SPR_P_JUMP: u16 = 4;
/// Player falling.
pub const SPR_P_FALL: u16 = 5;
/// Player hurt.
pub const SPR_P_HURT: u16 = 6;
/// Player victory frame 0.
pub const SPR_P_WIN0: u16 = 7;
/// Player victory frame 1.
pub const SPR_P_WIN1: u16 = 8;
/// Coin face-on.
pub const SPR_COIN0: u16 = 9;
/// Coin three-quarter turn.
pub const SPR_COIN1: u16 = 10;
/// Coin edge-on.
pub const SPR_COIN2: u16 = 11;
/// Spring at rest.
pub const SPR_SPRING_IDLE: u16 = 12;
/// Spring compressed.
pub const SPR_SPRING_DOWN: u16 = 13;
/// Spring extended.
pub const SPR_SPRING_UP: u16 = 14;
/// Checkpoint flag (inactive, grey).
pub const SPR_CP_OFF: u16 = 15;
/// Checkpoint flag (active) frame 0.
pub const SPR_CP_ON0: u16 = 16;
/// Checkpoint flag (active) frame 1.
pub const SPR_CP_ON1: u16 = 17;
/// Patrol beetle frame 0.
pub const SPR_PATROL0: u16 = 18;
/// Patrol beetle frame 1.
pub const SPR_PATROL1: u16 = 19;
/// Collect-pop sparkle frame 0.
pub const SPR_POP0: u16 = 20;
/// Collect-pop sparkle frame 1.
pub const SPR_POP1: u16 = 21;
/// Collect-pop sparkle frame 2.
pub const SPR_POP2: u16 = 22;
/// Collect-pop sparkle frame 3.
pub const SPR_POP3: u16 = 23;
/// Goal pennant frame 0.
pub const SPR_GOAL0: u16 = 24;
/// Goal pennant frame 1.
pub const SPR_GOAL1: u16 = 25;
/// Goal pole segment.
pub const SPR_GOAL_POLE: u16 = 26;
/// Number of sprite glyphs.
pub const SPRITE_COUNT: usize = 27;

/// 8x8 glyphs for every sprite id, `SPRITE_GLYPHS[id]`.
pub const SPRITE_GLYPHS: [[&str; 8]; SPRITE_COUNT] = [
    // 0 player idle 0
    [
        "..rrrr..", ".rrrrrr.", "..sksk..", "..ssss..", ".rbbbbr.", "..bbbb..", "..b..b..",
        ".kk..kk.",
    ],
    // 1 player idle 1
    [
        "........", "..rrrr..", ".rrrrrr.", "..sksk..", "..ssss..", "srbbbbrs", "..bbbb..",
        ".kk..kk.",
    ],
    // 2 run 0
    [
        "..rrrr..", ".rrrrrr.", "..sksk..", "..ssss..", "srbbbb..", "..bbbbs.", ".b....b.",
        "kk....kk",
    ],
    // 3 run 1
    [
        "..rrrr..", ".rrrrrr.", "..sksk..", "..ssss..", ".rbbbbs.", "s.bbbb..", "...bb...",
        "...kk...",
    ],
    // 4 jump
    [
        "s.rrrr.s", "srrrrrrs", "..sksk..", "..ssss..", "..bbbb..", "..bbbb..", ".b....b.",
        "k......k",
    ],
    // 5 fall
    [
        "..rrrr..", ".rrrrrr.", "s.sksk.s", "s.ssss.s", ".rbbbbr.", "..bbbb..", "..b..b..",
        "..k..k..",
    ],
    // 6 hurt
    [
        "..rrrr..", ".rrrrrr.", "..kssk..", "..skks..", "rrbbbbrr", "..bbbb..", ".b....b.",
        "k......k",
    ],
    // 7 win 0
    [
        "s.rrrr.s", "srrrrrrs", "..sksk..", "..swws..", "..bbbb..", "..bbbb..", "..b..b..",
        ".kk..kk.",
    ],
    // 8 win 1
    [
        "w.rrrr.w", "srrrrrrs", "s.sksk.s", "..swws..", "..bbbb..", "..bbbb..", "..b..b..",
        ".kk..kk.",
    ],
    // 9 coin 0
    [
        "..kkkk..", ".kyyyyk.", "kyywyyyk", "kywyyyyk", "kyyyyyok", "kyyyyook", ".kyoook.",
        "..kkkk..",
    ],
    // 10 coin 1
    [
        "...kk...", "..kyyk..", ".kywyyk.", ".kwyyok.", ".kyyyok.", ".kyyook.", "..kook..",
        "...kk...",
    ],
    // 11 coin 2
    [
        "...kk...", "...yk...", "...yk...", "...wk...", "...yk...", "...ok...", "...ok...",
        "...kk...",
    ],
    // 12 spring idle
    [
        "........", "........", "rrrrrrrr", "kkkkkkkk", ".l.l.l..", "..l.l.l.", ".l.l.l..",
        "LLLLLLLL",
    ],
    // 13 spring compressed
    [
        "........", "........", "........", "........", "rrrrrrrr", "kkkkkkkk", ".l.l.l.l",
        "LLLLLLLL",
    ],
    // 14 spring extended
    [
        "rrrrrrrr", "kkkkkkkk", ".l...l..", "..l.l...", "...l....", "..l.l...", ".l...l..",
        "LLLLLLLL",
    ],
    // 15 checkpoint off
    [
        "lLLL....", "lLLLL...", "lLL.....", "l.......", "l.......", "l.......", "l.......",
        "kk......",
    ],
    // 16 checkpoint on 0
    [
        "lggg....", "lgggg...", "lgg.....", "l.......", "l.......", "l.......", "l.......",
        "kk......",
    ],
    // 17 checkpoint on 1
    [
        "l.gg....", "lgggg...", "lggg....", "l.......", "l.......", "l.......", "l.......",
        "kk......",
    ],
    // 18 patrol 0
    [
        "........", "..pppp..", ".pppppp.", "pwkppwkp", "pppppppp", ".pppppp.", ".k.kk.k.",
        "k..kk..k",
    ],
    // 19 patrol 1
    [
        "........", "..pppp..", ".pppppp.", "pkwppkwp", "pppppppp", ".pppppp.", "..k..k..",
        ".k....k.",
    ],
    // 20 pop 0
    [
        "........", "........", "...ww...", "..wyyw..", "..wyyw..", "...ww...", "........",
        "........",
    ],
    // 21 pop 1
    [
        "........", "..w..w..", "...yy...", ".wy..yw.", ".wy..yw.", "...yy...", "..w..w..",
        "........",
    ],
    // 22 pop 2
    [
        "w......w", "...ww...", "........", ".w....w.", ".w....w.", "........", "...ww...",
        "w......w",
    ],
    // 23 pop 3
    [
        "w......w", "........", "........", "........", "........", "........", "........",
        "w......w",
    ],
    // 24 goal pennant 0
    [
        "kwwwwww.", "kwrrrrrw", "kwrrrrw.", "kwrrrw..", "kww.....", "k.......", "k.......",
        "k.......",
    ],
    // 25 goal pennant 1
    [
        "k.wwwww.", "kwwrrrrw", "kwrrrrrw", "kwrrrww.", "kw......", "k.......", "k.......",
        "k.......",
    ],
    // 26 goal pole
    [
        "k.......", "k.......", "k.......", "k.......", "k.......", "k.......", "kL......",
        "LLL.....",
    ],
];

/// Map a glyph character to its 4 bpp palette index.
///
/// Unknown characters map to `0` (transparent) so hostile or mistyped art can
/// never index outside the 16-entry palette (`CWE-129`).
pub const fn glyph_char_index(ch: u8) -> u8 {
    match ch {
        b'k' => 1,
        b'w' => 2,
        b'c' => 3,
        b'g' => 4,
        b'G' => 5,
        b'd' => 6,
        b'D' => 7,
        b'y' => 8,
        b'o' => 9,
        b'r' => 10,
        b's' => 11,
        b'b' => 12,
        b'l' => 13,
        b'L' => 14,
        b'p' => 15,
        _ => 0,
    }
}

/// Palette index of glyph `glyph` at 16x16 texel `(tx, ty)` (doubling 8x8 art).
///
/// Out-of-range glyphs or texels return `0` (transparent) — never a panic.
pub fn glyph_texel(glyph: &[&str; 8], tx: u32, ty: u32) -> u8 {
    let gx = (tx / 2) as usize;
    let gy = (ty / 2) as usize;
    glyph
        .get(gy)
        .and_then(|row| row.as_bytes().get(gx))
        .map_or(0, |&ch| glyph_char_index(ch))
}

/// Palette index of sprite `tile` at 16x16 texel `(tx, ty)`.
pub fn sprite_texel(tile: u16, tx: u32, ty: u32) -> u8 {
    SPRITE_GLYPHS
        .get(usize::from(tile))
        .map_or(0, |glyph| glyph_texel(glyph, tx, ty))
}

/// Pack every tile glyph into a `tilemap2d`-compatible 4 bpp tileset buffer
/// (`TILE_COUNT * TILE_BYTES` bytes) via `palette_indexed::pack_row_into`.
pub fn build_tileset_data() -> Result<Vec<u8>, PaletteError> {
    let mut data = vec![0u8; TILE_BYTES * TILE_COUNT as usize];
    let mut row = [0u8; TILE_PX as usize];
    for (glyph, tile_bytes) in TILE_GLYPHS
        .iter()
        .zip(data.as_chunks_mut::<TILE_BYTES>().0.iter_mut())
    {
        for (ty, packed_row) in tile_bytes
            .as_chunks_mut::<TILE_ROW_BYTES>()
            .0
            .iter_mut()
            .enumerate()
        {
            for (tx, px) in row.iter_mut().enumerate() {
                *px = glyph_texel(glyph, tx as u32, ty as u32);
            }
            let _ = pack_row_into(ART_DEPTH, &row, packed_row)?;
        }
    }
    Ok(data)
}

const MAIN_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],
    [0x10, 0x10, 0x18, 0xff],
    [0xf8, 0xf8, 0xf8, 0xff],
    [0x78, 0xc8, 0xf8, 0xff],
    [0x48, 0xb8, 0x48, 0xff],
    [0x20, 0x78, 0x30, 0xff],
    [0xa8, 0x68, 0x30, 0xff],
    [0x68, 0x40, 0x20, 0xff],
    [0xf8, 0xd8, 0x30, 0xff],
    [0xf8, 0x90, 0x30, 0xff],
    [0xe0, 0x38, 0x38, 0xff],
    [0xf8, 0xc8, 0xa0, 0xff],
    [0x38, 0x58, 0xd8, 0xff],
    [0xa0, 0xa0, 0xb0, 0xff],
    [0x58, 0x58, 0x68, 0xff],
    [0xc0, 0x60, 0xc0, 0xff],
];

/// Build the four 16-colour palette banks (`main`, `far`, `near`, `flash`).
///
/// * `far` re-tints greys toward a hazy blue (atmospheric perspective).
/// * `near` brightens greens for foreground hills.
/// * `flash` turns every opaque index white/pink for the hurt blink.
pub fn build_palette_banks() -> Result<[Palette; BANK_COUNT], PaletteError> {
    let main = Palette::from_colors(ART_DEPTH, &MAIN_COLORS)?;

    let mut far = main;
    far.set_entry(2, [0xe0, 0xe8, 0xf8, 0xff])?;
    far.set_entry(13, [0x98, 0xa8, 0xd0, 0xff])?;
    far.set_entry(14, [0x70, 0x80, 0xb8, 0xff])?;

    let mut near = main;
    near.set_entry(4, [0x60, 0xc8, 0x68, 0xff])?;
    near.set_entry(5, [0x40, 0xa8, 0x50, 0xff])?;
    near.set_entry(13, [0xd8, 0xe8, 0xf8, 0xff])?;

    let mut flash = Palette::blank(ART_DEPTH);
    for index in 1u8..16 {
        flash.set_entry(index, [0xf8, 0xe0, 0xe8, 0xff])?;
    }
    Ok([main, far, near, flash])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_rows_valid(glyphs: &[[&str; 8]]) -> bool {
        glyphs.iter().all(|g| {
            g.iter().all(|row| {
                row.len() == GLYPH_PX && row.bytes().all(|c| c == b'.' || glyph_char_index(c) != 0)
            })
        })
    }

    #[test]
    fn every_glyph_is_8x8_with_known_characters() {
        assert!(all_rows_valid(&TILE_GLYPHS));
        assert!(all_rows_valid(&SPRITE_GLYPHS));
    }

    #[test]
    fn unknown_characters_and_out_of_range_texels_are_transparent() {
        assert_eq!(glyph_char_index(b'K'), 0);
        assert_eq!(sprite_texel(9_999, 0, 0), 0);
        assert_eq!(sprite_texel(SPR_COIN0, 999, 999), 0);
    }

    #[test]
    fn tileset_packs_expected_length_and_blank_tile_is_zero() {
        let data = build_tileset_data().expect("tileset");
        assert_eq!(data.len(), TILE_BYTES * TILE_COUNT as usize);
        assert!(data[..TILE_BYTES].iter().all(|&b| b == 0));
        assert!(data[TILE_BYTES..].iter().any(|&b| b != 0));
    }

    #[test]
    fn palette_banks_have_transparent_zero() {
        let banks = build_palette_banks().expect("banks");
        for bank in &banks {
            assert_eq!(bank.resolve(0, true).expect("idx0"), [0, 0, 0, 0]);
        }
    }
}
