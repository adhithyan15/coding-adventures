//! # Content-Addressed `GAP1` Asset Pack & Stage Loader (`game-asset-pack`, `GBL-055`)
//!
//! Packs every built-in asset (3 handcrafted duel stages, 4bpp arena tileset,
//! 4bpp fighter & FX sprite sheet, stage/fighter palettes, and pure-integer
//! fighter balance configuration) into a canonical `GAP1` [`AssetPack`],
//! encodes it to wire bytes, decodes it through `game_asset_pack::decode`, and
//! loads runtime assets exclusively via `get_by_path()` / `get_payload_by_path()`.
//!
//! ```text
//!   embedded glyphs & stage specs
//!         │
//!         ▼  AssetPack::insert (canonical relative paths)
//!   raw AssetPack ──► game_asset_pack::encode ──► GAP1 wire bytes + SHA-256
//!                                                       │
//!                                                       ▼  game_asset_pack::decode
//!                                                verified AssetPack
//!                                                       │
//!                                                       ▼  get_payload_by_path(...)
//!                                                VerifiedAssets (stages, tiles, sprites, palettes, cfg)
//! ```

use core::fmt;
use game_asset_pack::{
    decode, encode, validate_asset_path, AssetError, AssetId, AssetKind, AssetPack, DIGEST_BYTES,
};
use palette_indexed::{pack_row_into, BitDepth, Palette, PaletteError, Rgba8};
use physics2d_kinematic::{TileColliderGrid, TileSolidity, SUBPX_PER_PX};

/// Number of playable duel arenas (`1..=3`).
pub const STAGE_COUNT: u8 = 3;

/// Arena width in 16x16 tiles (`24 * 16 = 384 px`).
pub const STAGE_COLS: u16 = 24;

/// Arena height in 16x16 tiles (`13 * 16 = 208 px`).
pub const STAGE_ROWS: u16 = 13;

/// Total cells in each arena (`312`).
pub const STAGE_CELLS: usize = (STAGE_COLS as usize) * (STAGE_ROWS as usize);

/// Logical tile edge length in pixels (`16`).
pub const TILE_PX: u32 = 16;

/// Logical tile edge length in `Q24.8` subpixels (`4096`).
pub const TILE_SUBPX: i32 = (TILE_PX as i32) * SUBPX_PER_PX;

/// Packed byte length of one 16x16 4bpp tile/sprite (`128` bytes).
pub const TILE_BYTES: usize = 8 * (TILE_PX as usize);

/// Number of background/arena tiles in `tilesets/arena.4bpp`.
pub const BG_TILE_COUNT: usize = 8;

/// Number of sprite frames in `sprites/fighters.4bpp`.
pub const SPRITE_COUNT: usize = 18;

/// Maximum asset entries allocated in the `play-duel2d` `AssetPack`.
pub const PACK_MAX_ASSETS: usize = 32;

/// Maximum payload bytes allocated in the `play-duel2d` `AssetPack`.
pub const PACK_MAX_PAYLOAD_BYTES: usize = 32_768;

/// Number of stage palettes (`3`).
pub const STAGE_PALETTE_COUNT: usize = 3;

/// Number of sprite palettes (`4`: P1 Azure, P2 Crimson, FX Gold/Cyan, Flash White).
pub const SPRITE_PALETTE_COUNT: usize = 4;

/// Tile IDs stored inside stage layouts and emitted in `DrawCommand::TileSpan`.
pub mod tile_id {
    /// Open empty air (`0`).
    pub const EMPTY: u16 = 0;
    /// Solid steel arena deck (`1`).
    pub const STEEL: u16 = 1;
    /// One-way pass-through girder platform (`2`).
    pub const GIRDER: u16 = 2;
    /// Hazard plasma/lightning pit (`3`).
    pub const HAZARD: u16 = 3;
    /// Solid stone/alloy pillar (`4`).
    pub const PILLAR: u16 = 4;
    /// Backdrop truss tile (`5`, decorative).
    pub const DECO_GRID: u16 = 5;
    /// Backdrop storm/cloud tile (`6`, decorative).
    pub const DECO_CLOUD: u16 = 6;
    /// Solid outer arena wall/ceiling border (`7`).
    pub const BORDER: u16 = 7;
}

/// Sprite frame indices inside `sprites/fighters.4bpp`.
pub mod sprite_id {
    /// Fighter idle pose 0.
    pub const IDLE0: u16 = 0;
    /// Fighter idle pose 1.
    pub const IDLE1: u16 = 1;
    /// Fighter run stride 0.
    pub const RUN0: u16 = 2;
    /// Fighter run stride 1.
    pub const RUN1: u16 = 3;
    /// Fighter airborne jump pose.
    pub const JUMP: u16 = 4;
    /// Fighter dash-strike lunge 0.
    pub const ATTACK0: u16 = 5;
    /// Fighter dash-strike follow-through 1.
    pub const ATTACK1: u16 = 6;
    /// Fighter hitstun hurt pose.
    pub const HURT: u16 = 7;
    /// Fighter knocked-out pose.
    pub const KO: u16 = 8;
    /// Fighter victory pose.
    pub const VICTORY: u16 = 9;
    /// Melee crescent slash arc effect.
    pub const SLASH_ARC: u16 = 10;
    /// Hexagonal shield/parry aura.
    pub const PARRY_SHIELD: u16 = 11;
    /// Energy bolt frame 0.
    pub const BOLT0: u16 = 12;
    /// Energy bolt frame 1.
    pub const BOLT1: u16 = 13;
    /// Hit spark frame 0.
    pub const SPARK0: u16 = 14;
    /// Hit spark frame 1.
    pub const SPARK1: u16 = 15;
    /// Heal orb power-up.
    pub const POWER_HEAL: u16 = 16;
    /// Energy surge orb power-up.
    pub const POWER_ENERGY: u16 = 17;
}

/// Canonical asset paths inside the `GAP1` `AssetPack`.
pub mod asset_paths {
    /// Fighter + FX 4bpp palettes.
    pub const FIGHTER_PALETTES: &str = "palettes/fighters.pal";
    /// Stage 1 palette.
    pub const STAGE1_PALETTE: &str = "palettes/stage1.pal";
    /// Stage 2 palette.
    pub const STAGE2_PALETTE: &str = "palettes/stage2.pal";
    /// Stage 3 palette.
    pub const STAGE3_PALETTE: &str = "palettes/stage3.pal";
    /// Shared 4bpp arena tileset.
    pub const ARENA_TILESET: &str = "tilesets/arena.4bpp";
    /// Shared 4bpp fighter and VFX sprite sheet.
    pub const FIGHTER_SPRITES: &str = "sprites/fighters.4bpp";
    /// Stage 1: Foundry Deck layout.
    pub const STAGE1_LVL: &str = "stages/01_foundry_deck.lvl";
    /// Stage 2: Sky Pillars layout.
    pub const STAGE2_LVL: &str = "stages/02_sky_pillars.lvl";
    /// Stage 3: Storm Spire layout.
    pub const STAGE3_LVL: &str = "stages/03_storm_spire.lvl";
    /// Pure-integer fighter combat & physics balance blob.
    pub const FIGHTER_CFG: &str = "configs/fighters.cfg";
}

/// Errors returned by `GAP1` asset packing, decoding, and validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuelAssetError {
    /// Underlying `game-asset-pack` codec or path-safety failure.
    Pack(AssetError),
    /// Indexed palette construction error.
    Palette(PaletteError),
    /// Missing expected canonical asset path in verified pack.
    MissingAsset(&'static str),
    /// Asset payload length or magic failed validation.
    CorruptPayload(&'static str),
    /// Requested stage index is outside `1..=3`.
    InvalidStage(u8),
    /// Tamper or traversal security self-check failed.
    SecurityCheckFailed(&'static str),
}

impl fmt::Display for DuelAssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pack(e) => write!(f, "asset pack error: {e}"),
            Self::Palette(e) => write!(f, "palette error: {e:?}"),
            Self::MissingAsset(path) => write!(f, "missing verified asset '{path}'"),
            Self::CorruptPayload(what) => write!(f, "corrupt asset payload: {what}"),
            Self::InvalidStage(s) => {
                write!(f, "stage {s} out of range (expected 1..={STAGE_COUNT})")
            }
            Self::SecurityCheckFailed(msg) => write!(f, "asset security check failed: {msg}"),
        }
    }
}

impl std::error::Error for DuelAssetError {}

impl From<AssetError> for DuelAssetError {
    fn from(v: AssetError) -> Self {
        Self::Pack(v)
    }
}

impl From<PaletteError> for DuelAssetError {
    fn from(v: PaletteError) -> Self {
        Self::Palette(v)
    }
}

/// Pure-integer fighter tuning parameters decoded from `configs/fighters.cfg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FighterConfig {
    /// Maximum fighter health (`100`).
    pub max_hp: i16,
    /// Maximum fighter energy (`100`).
    pub max_energy: i16,
    /// Dash-strike melee burst speed in subpixels/tick (`1280` = 5 px/tick).
    pub dash_speed_subpx: i32,
    /// Dash-strike active duration in ticks (`10`).
    pub dash_ticks: u8,
    /// Melee dash-strike cooldown in ticks (`18`).
    pub melee_cooldown_ticks: u8,
    /// Energy bolt speed in subpixels/tick (`1152` = 4.5 px/tick).
    pub bolt_speed_subpx: i32,
    /// Energy bolt cooldown in ticks (`22`).
    pub bolt_cooldown_ticks: u8,
    /// Shield/parry active duration in ticks (`14`).
    pub parry_ticks: u8,
    /// Shield/parry cooldown in ticks (`24`).
    pub parry_cooldown_ticks: u8,
    /// Melee dash-strike base damage (`25`).
    pub melee_damage: i16,
    /// Energy bolt base damage (`15`).
    pub bolt_damage: i16,
    /// Round wins required for match victory (`2` for Best-of-3).
    pub rounds_to_win: u8,
}

impl FighterConfig {
    const MAGIC: [u8; 4] = *b"DFC1";
    const WIRE_LEN: usize = 32;

    /// Canonical default pure-integer combat tuning.
    pub const fn canonical() -> Self {
        Self {
            max_hp: 100,
            max_energy: 100,
            dash_speed_subpx: 1_280,
            dash_ticks: 10,
            melee_cooldown_ticks: 14,
            bolt_speed_subpx: 1_280,
            bolt_cooldown_ticks: 16,
            parry_ticks: 12,
            parry_cooldown_ticks: 24,
            melee_damage: 35,
            bolt_damage: 20,
            rounds_to_win: 2,
        }
    }

    fn encode_bytes(&self) -> [u8; Self::WIRE_LEN] {
        let mut out = [0_u8; Self::WIRE_LEN];
        out[0..4].copy_from_slice(&Self::MAGIC);
        out[4..6].copy_from_slice(&self.max_hp.to_le_bytes());
        out[6..8].copy_from_slice(&self.max_energy.to_le_bytes());
        out[8..12].copy_from_slice(&self.dash_speed_subpx.to_le_bytes());
        out[12] = self.dash_ticks;
        out[13] = self.melee_cooldown_ticks;
        out[14..18].copy_from_slice(&self.bolt_speed_subpx.to_le_bytes());
        out[18] = self.bolt_cooldown_ticks;
        out[19] = self.parry_ticks;
        out[20] = self.parry_cooldown_ticks;
        out[21..23].copy_from_slice(&self.melee_damage.to_le_bytes());
        out[23..25].copy_from_slice(&self.bolt_damage.to_le_bytes());
        out[25] = self.rounds_to_win;
        out
    }

    fn decode_bytes(raw: &[u8]) -> Result<Self, DuelAssetError> {
        if raw.len() != Self::WIRE_LEN || raw[0..4] != Self::MAGIC {
            return Err(DuelAssetError::CorruptPayload("fighter config header"));
        }
        let max_hp = i16::from_le_bytes([raw[4], raw[5]]);
        let max_energy = i16::from_le_bytes([raw[6], raw[7]]);
        let dash_speed_subpx = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let dash_ticks = raw[12];
        let melee_cooldown_ticks = raw[13];
        let bolt_speed_subpx = i32::from_le_bytes([raw[14], raw[15], raw[16], raw[17]]);
        let bolt_cooldown_ticks = raw[18];
        let parry_ticks = raw[19];
        let parry_cooldown_ticks = raw[20];
        let melee_damage = i16::from_le_bytes([raw[21], raw[22]]);
        let bolt_damage = i16::from_le_bytes([raw[23], raw[24]]);
        let rounds_to_win = raw[25];

        if max_hp <= 0
            || max_energy <= 0
            || dash_speed_subpx <= 0
            || dash_ticks == 0
            || bolt_speed_subpx <= 0
            || parry_ticks == 0
            || melee_damage <= 0
            || bolt_damage <= 0
            || rounds_to_win == 0
        {
            return Err(DuelAssetError::CorruptPayload("fighter config bounds"));
        }
        Ok(Self {
            max_hp,
            max_energy,
            dash_speed_subpx,
            dash_ticks,
            melee_cooldown_ticks,
            bolt_speed_subpx,
            bolt_cooldown_ticks,
            parry_ticks,
            parry_cooldown_ticks,
            melee_damage,
            bolt_damage,
            rounds_to_win,
        })
    }
}

/// Verified stage layout decoded from `stages/*.lvl` inside the `GAP1` pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageLayout {
    /// Stage number (`1..=3`).
    pub index: u8,
    /// Human-readable stage title.
    pub name: &'static str,
    /// Clear RGBA8888 backdrop color (`0xRRGGBBAA`).
    pub sky_rgba: u32,
    /// Palette bank index (`0..=2`).
    pub palette_bank: u8,
    /// Row-major `STAGE_COLS * STAGE_ROWS` visual tile IDs.
    pub tiles: [u16; STAGE_CELLS],
    /// P1 spawn tile `(tx, ty)`.
    pub p1_spawn: (u16, u16),
    /// P2 spawn tile `(tx, ty)`.
    pub p2_spawn: (u16, u16),
    /// Arena power-up pedestal tile `(tx, ty)`.
    pub powerup_spawn: (u16, u16),
}

impl StageLayout {
    /// Build a [`TileColliderGrid`] matching this stage's solid, one-way, and hazard tiles.
    pub fn build_collider(&self) -> Result<TileColliderGrid, DuelAssetError> {
        let mut grid = TileColliderGrid::new(STAGE_COLS, STAGE_ROWS, TILE_SUBPX)
            .map_err(|_| DuelAssetError::CorruptPayload("stage collider dimensions"))?;
        for ty in 0..STAGE_ROWS {
            for tx in 0..STAGE_COLS {
                let idx = (ty as usize) * (STAGE_COLS as usize) + (tx as usize);
                let solidity = match self.tiles[idx] {
                    tile_id::STEEL | tile_id::PILLAR | tile_id::BORDER => TileSolidity::Solid,
                    tile_id::GIRDER => TileSolidity::OneWayPlatform,
                    tile_id::HAZARD => TileSolidity::Hazard,
                    _ => TileSolidity::Empty,
                };
                grid.set_tile(tx, ty, solidity)
                    .map_err(|_| DuelAssetError::CorruptPayload("stage collider cell"))?;
            }
        }
        Ok(grid)
    }

    fn encode_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + STAGE_CELLS);
        out.extend_from_slice(b"DLV1");
        out.push(self.index);
        out.push(self.palette_bank);
        out.extend_from_slice(&self.sky_rgba.to_le_bytes());
        out.push(self.p1_spawn.0 as u8);
        out.push(self.p1_spawn.1 as u8);
        out.push(self.p2_spawn.0 as u8);
        out.push(self.p2_spawn.1 as u8);
        out.push(self.powerup_spawn.0 as u8);
        out.push(self.powerup_spawn.1 as u8);
        for &tile in &self.tiles {
            out.push(tile as u8);
        }
        out
    }

    fn decode_bytes(index: u8, name: &'static str, raw: &[u8]) -> Result<Self, DuelAssetError> {
        if raw.len() != 16 + STAGE_CELLS || raw[0..4] != *b"DLV1" {
            return Err(DuelAssetError::CorruptPayload("stage header"));
        }
        if raw[4] != index {
            return Err(DuelAssetError::CorruptPayload("stage index mismatch"));
        }
        let palette_bank = raw[5];
        if usize::from(palette_bank) >= STAGE_PALETTE_COUNT {
            return Err(DuelAssetError::CorruptPayload("stage palette bank"));
        }
        let sky_rgba = u32::from_le_bytes([raw[6], raw[7], raw[8], raw[9]]);
        let p1_spawn = (u16::from(raw[10]), u16::from(raw[11]));
        let p2_spawn = (u16::from(raw[12]), u16::from(raw[13]));
        let powerup_spawn = (u16::from(raw[14]), u16::from(raw[15]));
        for (tx, ty) in [p1_spawn, p2_spawn, powerup_spawn] {
            if tx >= STAGE_COLS || ty >= STAGE_ROWS {
                return Err(DuelAssetError::CorruptPayload("stage spawn out of bounds"));
            }
        }
        let mut tiles = [tile_id::EMPTY; STAGE_CELLS];
        for (dst, &src) in tiles.iter_mut().zip(raw[16..].iter()) {
            let tid = u16::from(src);
            if usize::from(tid) >= BG_TILE_COUNT {
                return Err(DuelAssetError::CorruptPayload("stage tile id out of range"));
            }
            *dst = tid;
        }
        Ok(Self {
            index,
            name,
            sky_rgba,
            palette_bank,
            tiles,
            p1_spawn,
            p2_spawn,
            powerup_spawn,
        })
    }
}

/// All verified game assets loaded exclusively through a `GAP1` [`AssetPack`].
#[derive(Clone, Debug)]
pub struct VerifiedAssets {
    /// Verified `GAP1` asset pack after `encode -> decode` roundtrip.
    pub pack: AssetPack,
    /// Canonical `GAP1` pack SHA-256 digest.
    pub pack_sha256: [u8; DIGEST_BYTES],
    /// First 8 bytes of `pack_sha256` as little-endian `u64` summary hash.
    pub pack_hash_u64: u64,
    /// Raw encoded `GAP1` wire bytes (for verification/tamper tests).
    pub wire_bytes: Vec<u8>,
    /// Verified 4bpp arena tileset bytes (`BG_TILE_COUNT * TILE_BYTES`).
    pub bg_tile_bytes: Vec<u8>,
    /// Verified 4bpp fighter & VFX sprite bytes (`SPRITE_COUNT * TILE_BYTES`).
    pub sprite_bytes: Vec<u8>,
    /// Three verified stage `Bpp4` palettes.
    pub stage_palettes: [Palette; STAGE_PALETTE_COUNT],
    /// Four verified sprite `Bpp4` palettes.
    pub sprite_palettes: [Palette; SPRITE_PALETTE_COUNT],
    /// Three verified handcrafted duel stages.
    pub stages: [StageLayout; STAGE_COUNT as usize],
    /// Verified fighter tuning constants.
    pub fighter_cfg: FighterConfig,
}

impl VerifiedAssets {
    /// Build the canonical `GAP1` asset pack, encode to wire bytes, decode into a
    /// verified [`AssetPack`], and load every runtime asset via `get_by_path()`.
    pub fn build_and_verify() -> Result<Self, DuelAssetError> {
        let mut staging = AssetPack::new(PACK_MAX_ASSETS, PACK_MAX_PAYLOAD_BYTES)?;

        // Insert in non-alphabetical order to exercise canonical GAP1 sorting.
        let cfg_bytes = FighterConfig::canonical().encode_bytes();
        let _ = staging.insert(AssetKind::BinaryBlob, asset_paths::FIGHTER_CFG, &cfg_bytes)?;

        let s1_bytes = build_stage_blueprint(1)?.encode_bytes();
        let s2_bytes = build_stage_blueprint(2)?.encode_bytes();
        let s3_bytes = build_stage_blueprint(3)?.encode_bytes();
        let _ = staging.insert(AssetKind::LevelData, asset_paths::STAGE2_LVL, &s2_bytes)?;
        let _ = staging.insert(AssetKind::LevelData, asset_paths::STAGE1_LVL, &s1_bytes)?;
        let _ = staging.insert(AssetKind::LevelData, asset_paths::STAGE3_LVL, &s3_bytes)?;

        let bg_tiles = build_bg_tiles_bpp4()?;
        let spr_tiles = build_sprite_tiles_bpp4()?;
        let _ = staging.insert(AssetKind::Tilemap, asset_paths::ARENA_TILESET, &bg_tiles)?;
        let _ = staging.insert(
            AssetKind::SpriteSheet,
            asset_paths::FIGHTER_SPRITES,
            &spr_tiles,
        )?;

        let fighter_pals = encode_fighter_palettes();
        let stage1_pal = encode_palette_rgba(&STAGE1_COLORS);
        let stage2_pal = encode_palette_rgba(&STAGE2_COLORS);
        let stage3_pal = encode_palette_rgba(&STAGE3_COLORS);
        let _ = staging.insert(
            AssetKind::Palette,
            asset_paths::FIGHTER_PALETTES,
            &fighter_pals,
        )?;
        let _ = staging.insert(AssetKind::Palette, asset_paths::STAGE1_PALETTE, &stage1_pal)?;
        let _ = staging.insert(AssetKind::Palette, asset_paths::STAGE2_PALETTE, &stage2_pal)?;
        let _ = staging.insert(AssetKind::Palette, asset_paths::STAGE3_PALETTE, &stage3_pal)?;

        let encoded_len = staging.encoded_size()?;
        let mut wire_bytes = vec![0_u8; encoded_len];
        let written = encode(&staging, &mut wire_bytes)?;
        wire_bytes.truncate(written);

        let mut verified = AssetPack::new(PACK_MAX_ASSETS, PACK_MAX_PAYLOAD_BYTES)?;
        decode(&wire_bytes, &mut verified)?;

        Self::load_from_verified_pack(verified, wire_bytes)
    }

    /// Populate all runtime assets exclusively via `AssetPack::get_by_path()` +
    /// `AssetPack::payload_of()` from a decoded `GAP1` [`AssetPack`].
    pub fn load_from_verified_pack(
        pack: AssetPack,
        wire_bytes: Vec<u8>,
    ) -> Result<Self, DuelAssetError> {
        let pack_sha256 = pack.canonical_pack_digest()?;
        let pack_hash_u64 = u64::from_le_bytes([
            pack_sha256[0],
            pack_sha256[1],
            pack_sha256[2],
            pack_sha256[3],
            pack_sha256[4],
            pack_sha256[5],
            pack_sha256[6],
            pack_sha256[7],
        ]);

        let cfg_entry = pack
            .get_by_path(asset_paths::FIGHTER_CFG)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::FIGHTER_CFG))?;
        let fighter_cfg = FighterConfig::decode_bytes(pack.payload_of(cfg_entry))?;

        let bg_entry = pack
            .get_by_path(asset_paths::ARENA_TILESET)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::ARENA_TILESET))?;
        let bg_tile_bytes = pack.payload_of(bg_entry).to_vec();
        if bg_tile_bytes.len() != BG_TILE_COUNT * TILE_BYTES {
            return Err(DuelAssetError::CorruptPayload("arena tileset size"));
        }

        let spr_entry = pack
            .get_by_path(asset_paths::FIGHTER_SPRITES)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::FIGHTER_SPRITES))?;
        let sprite_bytes = pack.payload_of(spr_entry).to_vec();
        if sprite_bytes.len() != SPRITE_COUNT * TILE_BYTES {
            return Err(DuelAssetError::CorruptPayload("fighter sprites size"));
        }

        let pal_s1 = decode_palette_from_pack(&pack, asset_paths::STAGE1_PALETTE)?;
        let pal_s2 = decode_palette_from_pack(&pack, asset_paths::STAGE2_PALETTE)?;
        let pal_s3 = decode_palette_from_pack(&pack, asset_paths::STAGE3_PALETTE)?;

        let fp_entry = pack
            .get_by_path(asset_paths::FIGHTER_PALETTES)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::FIGHTER_PALETTES))?;
        let fp_bytes = pack.payload_of(fp_entry);
        if fp_bytes.len() != SPRITE_PALETTE_COUNT * 64 {
            return Err(DuelAssetError::CorruptPayload("fighter palettes size"));
        }
        let sprite_palettes = [
            decode_palette_slice(&fp_bytes[0..64])?,
            decode_palette_slice(&fp_bytes[64..128])?,
            decode_palette_slice(&fp_bytes[128..192])?,
            decode_palette_slice(&fp_bytes[192..256])?,
        ];

        let st1_entry = pack
            .get_by_path(asset_paths::STAGE1_LVL)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::STAGE1_LVL))?;
        let st2_entry = pack
            .get_by_path(asset_paths::STAGE2_LVL)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::STAGE2_LVL))?;
        let st3_entry = pack
            .get_by_path(asset_paths::STAGE3_LVL)
            .ok_or(DuelAssetError::MissingAsset(asset_paths::STAGE3_LVL))?;

        let st1 = StageLayout::decode_bytes(1, "Foundry Deck", pack.payload_of(st1_entry))?;
        let st2 = StageLayout::decode_bytes(2, "Sky Pillars", pack.payload_of(st2_entry))?;
        let st3 = StageLayout::decode_bytes(3, "Storm Spire", pack.payload_of(st3_entry))?;

        Ok(Self {
            pack,
            pack_sha256,
            pack_hash_u64,
            wire_bytes,
            bg_tile_bytes,
            sprite_bytes,
            stage_palettes: [pal_s1, pal_s2, pal_s3],
            sprite_palettes,
            stages: [st1, st2, st3],
            fighter_cfg,
        })
    }

    /// Borrow a verified stage layout by `1..=3`.
    pub fn stage(&self, index: u8) -> Result<&StageLayout, DuelAssetError> {
        if !(1..=STAGE_COUNT).contains(&index) {
            return Err(DuelAssetError::InvalidStage(index));
        }
        self.stages
            .get(usize::from(index - 1))
            .ok_or(DuelAssetError::InvalidStage(index))
    }

    /// Look up the content-addressed [`AssetId`] for an asset path.
    pub fn asset_id(&self, path: &str) -> Option<AssetId> {
        self.pack.get_by_path(path).map(|entry| entry.id())
    }
}

/// Executes fail-closed tamper and `CWE-22` path-traversal checks against the
/// verified `GAP1` [`AssetPack`], returning the verified [`VerifiedAssets`].
pub fn verify_asset_pack_security() -> Result<VerifiedAssets, DuelAssetError> {
    let assets = VerifiedAssets::build_and_verify()?;

    // 1. Corrupt GAP1 wire payload byte -> decode MUST fail closed with ChecksumMismatch.
    let mut tampered_wire = assets.wire_bytes.clone();
    let mid = tampered_wire.len() / 2;
    tampered_wire[mid] ^= 0x5A;
    let mut probe = AssetPack::new(PACK_MAX_ASSETS, PACK_MAX_PAYLOAD_BYTES)?;
    match decode(&tampered_wire, &mut probe) {
        Err(AssetError::ChecksumMismatch) => {}
        _ => {
            return Err(DuelAssetError::SecurityCheckFailed(
                "tampered GAP1 wire did not fail with ChecksumMismatch",
            ))
        }
    }

    // 2. CWE-22 traversal & absolute paths MUST fail closed.
    for bad_path in [
        "../stages/01_foundry_deck.lvl",
        "stages/../etc/passwd",
        "/palettes/fighters.pal",
        "stages\\01_foundry_deck.lvl",
        "C:stages/01_foundry_deck.lvl",
    ] {
        if validate_asset_path(bad_path).is_ok() {
            return Err(DuelAssetError::SecurityCheckFailed(
                "CWE-22 path traversal accepted by validate_asset_path",
            ));
        }
        if assets.pack.get_by_path(bad_path).is_some() {
            return Err(DuelAssetError::SecurityCheckFailed(
                "CWE-22 path traversal matched entry in pack",
            ));
        }
    }

    Ok(assets)
}

fn decode_palette_from_pack(
    pack: &AssetPack,
    path: &'static str,
) -> Result<Palette, DuelAssetError> {
    let entry = pack
        .get_by_path(path)
        .ok_or(DuelAssetError::MissingAsset(path))?;
    let bytes = pack.payload_of(entry);
    if bytes.len() != 64 {
        return Err(DuelAssetError::CorruptPayload("palette byte length"));
    }
    decode_palette_slice(bytes)
}

fn decode_palette_slice(bytes: &[u8]) -> Result<Palette, DuelAssetError> {
    if bytes.len() != 64 {
        return Err(DuelAssetError::CorruptPayload("palette slice length"));
    }
    let mut colors = [[0_u8; 4]; 16];
    for (idx, dst) in colors.iter_mut().enumerate() {
        let off = idx * 4;
        *dst = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
    }
    Ok(Palette::from_colors(BitDepth::Bpp4, &colors)?)
}

fn encode_palette_rgba(colors: &[Rgba8; 16]) -> [u8; 64] {
    let mut out = [0_u8; 64];
    for (idx, rgba) in colors.iter().enumerate() {
        let off = idx * 4;
        out[off..off + 4].copy_from_slice(rgba);
    }
    out
}

fn encode_fighter_palettes() -> [u8; SPRITE_PALETTE_COUNT * 64] {
    let mut out = [0_u8; SPRITE_PALETTE_COUNT * 64];
    let banks = [P1_COLORS, P2_COLORS, FX_COLORS, FLASH_COLORS];
    for (bank_idx, bank) in banks.iter().enumerate() {
        let bytes = encode_palette_rgba(bank);
        let off = bank_idx * 64;
        out[off..off + 64].copy_from_slice(&bytes);
    }
    out
}

const STAGE1_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],         // 0: transparent
    [16, 18, 28, 255],    // 1: dark outline
    [48, 56, 74, 255],    // 2: steel shadow
    [82, 94, 118, 255],   // 3: steel mid
    [130, 146, 174, 255], // 4: steel highlight
    [186, 112, 46, 255],  // 5: girder rust
    [232, 168, 72, 255],  // 6: girder amber
    [250, 214, 120, 255], // 7: girder bright
    [210, 48, 42, 255],   // 8: molten plasma dark
    [255, 130, 48, 255],  // 9: molten plasma bright
    [255, 232, 110, 255], // 10: spark core
    [34, 40, 56, 255],    // 11: backdrop truss
    [54, 62, 84, 255],    // 12: backdrop rivet
    [70, 195, 240, 255],  // 13: cyan accent
    [24, 26, 38, 255],    // 14: border deep
    [235, 242, 255, 255], // 15: bright specular
];

const STAGE2_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],
    [18, 28, 48, 255],
    [46, 76, 112, 255],
    [84, 124, 168, 255],
    [146, 188, 224, 255],
    [98, 126, 92, 255],
    [144, 184, 122, 255],
    [206, 234, 176, 255],
    [200, 46, 76, 255],
    [255, 108, 120, 255],
    [255, 230, 150, 255],
    [72, 104, 148, 255],
    [192, 220, 246, 255],
    [100, 230, 255, 255],
    [28, 46, 76, 255],
    [248, 252, 255, 255],
];

const STAGE3_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],
    [14, 12, 26, 255],
    [44, 34, 72, 255],
    [78, 60, 118, 255],
    [128, 104, 176, 255],
    [56, 108, 138, 255],
    [94, 172, 206, 255],
    [164, 232, 255, 255],
    [190, 40, 110, 255],
    [255, 92, 184, 255],
    [255, 240, 150, 255],
    [32, 26, 54, 255],
    [62, 54, 98, 255],
    [120, 245, 255, 255],
    [20, 16, 38, 255],
    [244, 242, 255, 255],
];

const P1_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],         // 0: transparent
    [14, 16, 28, 255],    // 1: outline
    [34, 86, 184, 255],   // 2: body dark (Azure)
    [72, 156, 252, 255],  // 3: body mid
    [164, 224, 255, 255], // 4: body bright
    [242, 206, 168, 255], // 5: skin/visor
    [255, 224, 92, 255],  // 6: trim gold
    [248, 250, 255, 255], // 7: blade/eye white
    [76, 236, 255, 255],  // 8: energy cyan
    [255, 130, 56, 255],  // 9: spark orange
    [255, 76, 92, 255],   // 10: crimson
    [98, 238, 136, 255],  // 11: heal green
    [186, 128, 255, 255], // 12: violet
    [110, 122, 144, 255], // 13: metal
    [48, 56, 74, 255],    // 14: boot dark
    [255, 255, 255, 255], // 15: pure white
];

const P2_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],
    [22, 12, 18, 255],
    [164, 34, 52, 255],   // 2: body dark (Crimson)
    [236, 74, 86, 255],   // 3: body mid
    [255, 158, 146, 255], // 4: body bright
    [238, 198, 160, 255],
    [255, 208, 72, 255],
    [255, 246, 240, 255],
    [255, 144, 72, 255],
    [255, 224, 96, 255],
    [96, 210, 255, 255],
    [98, 238, 136, 255],
    [216, 108, 255, 255],
    [122, 108, 124, 255],
    [54, 36, 48, 255],
    [255, 255, 255, 255],
];

const FX_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],
    [16, 20, 32, 255],
    [44, 144, 216, 255],
    [92, 218, 255, 255],
    [192, 248, 255, 255],
    [255, 244, 186, 255],
    [255, 204, 58, 255],
    [255, 255, 255, 255],
    [64, 232, 255, 255],
    [255, 122, 48, 255],
    [255, 72, 108, 255],
    [88, 236, 128, 255],
    [190, 255, 205, 255],
    [134, 148, 174, 255],
    [64, 74, 96, 255],
    [255, 255, 255, 255],
];

const FLASH_COLORS: [Rgba8; 16] = [
    [0, 0, 0, 0],
    [255, 180, 180, 255],
    [255, 235, 235, 255],
    [255, 255, 255, 255],
    [255, 255, 255, 255],
    [255, 245, 220, 255],
    [255, 255, 200, 255],
    [255, 255, 255, 255],
    [255, 255, 255, 255],
    [255, 220, 180, 255],
    [255, 190, 190, 255],
    [220, 255, 220, 255],
    [255, 255, 255, 255],
    [240, 240, 255, 255],
    [220, 220, 235, 255],
    [255, 255, 255, 255],
];

fn build_stage_blueprint(index: u8) -> Result<StageLayout, DuelAssetError> {
    let (name, sky_rgba, palette_bank, rows): (
        &'static str,
        u32,
        u8,
        [&'static str; STAGE_ROWS as usize],
    ) = match index {
        1 => (
            "Foundry Deck",
            0x1418_26FF,
            0,
            [
                "########################",
                "#......................#",
                "#......................#",
                "#......................#",
                "#..........*...........#",
                "#.......========.......#",
                "#......................#",
                "#..====..........====..#",
                "#......................#",
                "#......................#",
                "#....1............2....#",
                "#^^##################^^#",
                "########################",
            ],
        ),
        2 => (
            "Sky Pillars",
            0x1E34_58FF,
            1,
            [
                "########################",
                "#......................#",
                "#......................#",
                "#......................#",
                "#..........*...........#",
                "#..====..======..====..#",
                "#......................#",
                "#......................#",
                "#....====......====....#",
                "#......................#",
                "#....1............2....#",
                "#^^######.====.######^^#",
                "########################",
            ],
        ),
        3 => (
            "Storm Spire",
            0x120E_24FF,
            2,
            [
                "########################",
                "#......................#",
                "#......................#",
                "#......................#",
                "#..........*...........#",
                "#......==========......#",
                "#......................#",
                "#..====..........====..#",
                "#......................#",
                "#.......########.......#",
                "#....1..########..2....#",
                "#^^###..########..###^^#",
                "########################",
            ],
        ),
        _ => return Err(DuelAssetError::InvalidStage(index)),
    };

    let mut tiles = [tile_id::EMPTY; STAGE_CELLS];
    let mut p1_spawn = None;
    let mut p2_spawn = None;
    let mut powerup_spawn = None;

    for (ty, row) in rows.iter().enumerate() {
        let bytes = row.as_bytes();
        if bytes.len() != STAGE_COLS as usize {
            return Err(DuelAssetError::CorruptPayload("stage row width"));
        }
        for (tx, &ch) in bytes.iter().enumerate() {
            let idx = ty * (STAGE_COLS as usize) + tx;
            let tid = match ch {
                b'.' => tile_id::EMPTY,
                b'#' => {
                    if ty == 0
                        || tx == 0
                        || tx + 1 == STAGE_COLS as usize
                        || ty + 1 == STAGE_ROWS as usize
                    {
                        tile_id::BORDER
                    } else if index == 2 {
                        tile_id::PILLAR
                    } else {
                        tile_id::STEEL
                    }
                }
                b'=' => tile_id::GIRDER,
                b'^' => tile_id::HAZARD,
                b'1' => {
                    p1_spawn = Some((tx as u16, ty as u16));
                    tile_id::EMPTY
                }
                b'2' => {
                    p2_spawn = Some((tx as u16, ty as u16));
                    tile_id::EMPTY
                }
                b'*' => {
                    powerup_spawn = Some((tx as u16, ty as u16));
                    tile_id::EMPTY
                }
                _ => return Err(DuelAssetError::CorruptPayload("unknown stage glyph")),
            };
            tiles[idx] = tid;
        }
    }

    Ok(StageLayout {
        index,
        name,
        sky_rgba,
        palette_bank,
        tiles,
        p1_spawn: p1_spawn.ok_or(DuelAssetError::CorruptPayload("missing P1 spawn"))?,
        p2_spawn: p2_spawn.ok_or(DuelAssetError::CorruptPayload("missing P2 spawn"))?,
        powerup_spawn: powerup_spawn.ok_or(DuelAssetError::CorruptPayload("missing powerup"))?,
    })
}

fn glyph_char_to_bg_index(ch: u8) -> u8 {
    match ch {
        b'.' => 0,
        b'k' => 1,
        b'd' => 2,
        b'm' => 3,
        b'h' => 4,
        b'r' => 5,
        b'a' => 6,
        b'y' => 7,
        b'R' => 8,
        b'O' => 9,
        b'Y' => 10,
        b't' => 11,
        b'T' => 12,
        b'c' => 13,
        b'b' => 14,
        b'w' => 15,
        _ => 0,
    }
}

fn glyph_char_to_spr_index(ch: u8) -> u8 {
    match ch {
        b'.' => 0,
        b'k' => 1,
        b'd' => 2,
        b'm' => 3,
        b'b' => 4,
        b's' => 5,
        b'g' => 6,
        b'w' => 7,
        b'c' => 8,
        b'o' => 9,
        b'r' => 10,
        b'h' => 11,
        b'v' => 12,
        b'l' => 13,
        b'n' => 14,
        b'W' => 15,
        _ => 0,
    }
}

fn pack_doubled_8x8_glyphs(
    glyphs: &[[&str; 8]],
    mapper: fn(u8) -> u8,
) -> Result<Vec<u8>, DuelAssetError> {
    let mut out = vec![0_u8; glyphs.len() * TILE_BYTES];
    let mut indices = [0_u8; 16];
    for (tile_idx, glyph) in glyphs.iter().enumerate() {
        let base = tile_idx * TILE_BYTES;
        for (gy, row_str) in glyph.iter().enumerate() {
            let row_bytes = row_str.as_bytes();
            for (gx, &ch) in row_bytes.iter().enumerate().take(8) {
                let idx = mapper(ch);
                indices[gx * 2] = idx;
                indices[gx * 2 + 1] = idx;
            }
            for sub_y in 0..2 {
                let row_off = base + (gy * 2 + sub_y) * 8;
                pack_row_into(BitDepth::Bpp4, &indices, &mut out[row_off..row_off + 8])?;
            }
        }
    }
    Ok(out)
}

fn build_bg_tiles_bpp4() -> Result<Vec<u8>, DuelAssetError> {
    const BG_GLYPHS: [[&str; 8]; BG_TILE_COUNT] = [
        // 0: EMPTY
        [
            "........", "........", "........", "........", "........", "........", "........",
            "........",
        ],
        // 1: STEEL
        [
            "hhhhhhhh", "hmmmmmmk", "hmccccmk", "hmmmmmmk", "hmdmmdmk", "hmmmmmmk", "dddddddd",
            "kkkkkkkk",
        ],
        // 2: GIRDER (one-way)
        [
            "yyyyyyyy", "aaaaaaaa", "arararar", "kkkkkkkk", ".k....k.", ".k....k.", "........",
            "........",
        ],
        // 3: HAZARD (plasma/lava pit)
        [
            "........", "..Y..Y..", ".OYOOYO.", "ROORROOR", "RRRRRRRR", "RRRRRRRR", "kRRRRRRk",
            "kkkkkkkk",
        ],
        // 4: PILLAR
        [
            "hhhhhhhh", "mhmhmhmh", "mmmmmmmm", "mdmmdmdm", "mmmmmmmm", "dddddddd", "dkdkdkdk",
            "kkkkkkkk",
        ],
        // 5: DECO_GRID (backdrop)
        [
            "t......t", ".t....t.", "..t..t..", "...TT...", "..t..t..", ".t....t.", "t......t",
            "tttttttt",
        ],
        // 6: DECO_CLOUD (backdrop)
        [
            "........", "..TTTT..", ".TTTTTT.", "TTTTTTTT", ".tttttt.", "........", "........",
            "........",
        ],
        // 7: BORDER
        [
            "bbbbbbbb", "bmbbbbmb", "bbbbbbbb", "bbbmbbbb", "bbbbbbbb", "bmbbbbmb", "bbbbbbbb",
            "kkkkkkkk",
        ],
    ];
    pack_doubled_8x8_glyphs(&BG_GLYPHS, glyph_char_to_bg_index)
}

fn build_sprite_tiles_bpp4() -> Result<Vec<u8>, DuelAssetError> {
    const SPRITE_GLYPHS: [[&str; 8]; SPRITE_COUNT] = [
        // 0: IDLE0
        [
            "..kkkk..", ".kbbbbk.", ".kbwwsk.", ".kmmmmk.", ".kmggmk.", ".kddddk.", "..k..k..",
            ".kn..nk.",
        ],
        // 1: IDLE1
        [
            "........", "..kkkk..", ".kbbbbk.", ".kbwwsk.", ".kmmmmk.", ".kmggmk.", ".kddddk.",
            ".kn..nk.",
        ],
        // 2: RUN0
        [
            "..kkkk..", ".kbbbbk.", ".kbwwsk.", ".kmmmmk.", "kmmggmk.", ".kddddk.", ".k....k.",
            "kn....nk",
        ],
        // 3: RUN1
        [
            "..kkkk..", ".kbbbbk.", ".kbwwsk.", ".kmmmmk.", ".kmggmkk", ".kddddk.", "..k..k..",
            "..knnk..",
        ],
        // 4: JUMP
        [
            "..kkkk..", ".kbbbbk.", ".kbwwsk.", "kmmmmmmk", ".kmggmk.", ".kddddk.", ".k....k.",
            "........",
        ],
        // 5: ATTACK0 (dash-strike lunge)
        [
            "..kkkk..", ".kbbbbk.", ".kbwwsk.", "kmmmmwww", ".kmggwcc", ".kddddk.", ".k....k.",
            "kn....nk",
        ],
        // 6: ATTACK1
        [
            "..kkkk..", ".kbbbbk.", ".kbwwsk.", ".kmmmwcc", ".kmggw..", ".kddddk.", "..k..k..",
            ".kn..nk.",
        ],
        // 7: HURT
        [
            ".kkkk...", "krrrrk..", "krssrk..", ".kmmrk..", ".kddk...", ".k..k...", "kn..nk..",
            "........",
        ],
        // 8: KO
        [
            "........", "........", "........", "........", ".kkkkkk.", "kbbmmddk", "kssggnnk",
            "kkkkkkkk",
        ],
        // 9: VICTORY
        [
            ".wkkkk..", ".wkbbbk.", ".wkbwsk.", ".wkmmmk.", "..kmggmk", "..kddddk", "..k..k..",
            ".kn..nk.",
        ],
        // 10: SLASH_ARC
        [
            "....cc..", "...cccW.", "..ccWW..", "..ccWW..", "..ccWW..", "...cccW.", "....cc..",
            "........",
        ],
        // 11: PARRY_SHIELD
        [
            "..cccc..", ".cWWWWc.", "cW....Wc", "cW....Wc", "cW....Wc", "cW....Wc", ".cWWWWc.",
            "..cccc..",
        ],
        // 12: BOLT0
        [
            "........", "...cc...", "..cWWc..", ".cWWWWc.", ".cWWWWc.", "..cWWc..", "...cc...",
            "........",
        ],
        // 13: BOLT1
        [
            "........", "..cccc..", ".cWWWWc.", "cWWccWWc", "cWWccWWc", ".cWWWWc.", "..cccc..",
            "........",
        ],
        // 14: SPARK0
        [
            ".g....g.", "..W..W..", "...WW...", ".gWWWWg.", "...WW...", "..W..W..", ".g....g.",
            "........",
        ],
        // 15: SPARK1
        [
            "o......o", "........", "..o..o..", "...WW...", "...WW...", "..o..o..", "........",
            "o......o",
        ],
        // 16: POWER_HEAL
        [
            "..kkkk..", ".khhhhk.", "khWWWWgk", "khWWWWgk", "khhhhhhk", ".khhhhk.", "..kkkk..",
            "........",
        ],
        // 17: POWER_ENERGY
        [
            "..kkkk..", ".kggggk.", "kgWWWWok", "kgoWWWok", "kggggggk", ".kggggk.", "..kkkk..",
            "........",
        ],
    ];
    pack_doubled_8x8_glyphs(&SPRITE_GLYPHS, glyph_char_to_spr_index)
}
