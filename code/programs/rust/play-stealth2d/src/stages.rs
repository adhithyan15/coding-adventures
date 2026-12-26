//! # Handcrafted Stealth Heist Stages & `GAP1` Asset Pack (`play-stealth2d`)
//!
//! Defines three deterministic, completable `24 x 16` stealth heist stages
//! (`384 x 256` pixels at `16 px` per tile), procedural `Bpp4` tilesets/sprites,
//! and palettes, all packed into a canonical `game-asset-pack` (`GAP1`) archive
//! and loaded **exclusively** via verified `decode()` + `get_by_path()`:
//!
//! 1. **Stage 1: Lantern Vault** (`stages/01_lantern_vault.bin`)
//! 2. **Stage 2: Shadow Cistern** (`stages/02_shadow_cistern.bin`)
//! 3. **Stage 3: Obsidian Treasury** (`stages/03_obsidian_treasury.bin`)
//!
//! 100% pure integer / fixed-point module (zero floats).

use game_asset_pack::{
    decode as decode_gap1, encode as encode_gap1, AssetError, AssetKind, AssetPack,
};
use game_grid_nav::{NavCoord, NavError, NavGrid};
use lighting2d_visibility::{CellOpacity, VisibilityError, VisibilityGrid};
use palette_indexed::{packed_row_len, set_index, BitDepth, Palette, PaletteError, Rgba8};
use physics2d_kinematic::{PhysicsError, TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX};
use std::fmt;
use tilemap2d::{TileCell, ATTR_HAZARD, ATTR_SOLID, ATTR_WATER};

/// Stage grid width in tiles (`24 * 16 px = 384 px`).
pub const STAGE_COLS: u16 = 24;

/// Stage grid height in tiles (`16 * 16 px = 256 px`).
pub const STAGE_ROWS: u16 = 16;

/// Total cells per stage (`384`).
pub const STAGE_CELLS: usize = (STAGE_COLS as usize) * (STAGE_ROWS as usize);

/// Logical tile side length in pixels (`16`).
pub const TILE_PX: u16 = 16;

/// Logical tile side length in `Q24.8` subpixels (`4096`).
pub const TILE_SUBPX: i32 = DEFAULT_TILE_SUBPX;

/// Traversal cost for normal dungeon floor or shadow alcove (`1`).
pub const COST_FLOOR: u16 = 1;

/// Traversal cost for laser tripwire conduits (`3` — passable but avoided when possible).
pub const COST_LASER: u16 = 3;

/// Traversal cost for shallow cistern water (`4` — slow wading, A* routes around).
pub const COST_CISTERN: u16 = 4;

/// Traversal cost for impassable walls and pillars (`0`).
pub const COST_WALL: u16 = 0;

/// Number of background tiles in `tiles/bg_4bpp.bin`.
pub const NUM_BG_TILES: usize = 10;

/// Number of sprite tiles in `sprites/actors_4bpp.bin`.
pub const NUM_SPRITE_TILES: usize = 16;

/// Packed `Bpp4` bytes per `16x16` tile (`128` bytes).
pub const TILE_PACKED_BYTES: usize = (TILE_PX as usize / 2) * (TILE_PX as usize);

/// Maximum asset entries allocated inside the `GAP1` pack (`32`).
pub const STEALTH_PACK_MAX_ASSETS: usize = 32;

/// Maximum payload bytes allocated inside the `GAP1` pack (`32 KiB`).
pub const STEALTH_PACK_MAX_PAYLOAD: usize = 32_768;

/// Maximum `GAP1` wire buffer bytes (`40 KiB`).
pub const STEALTH_PACK_MAX_WIRE: usize = 40_960;

/// Canonical `GAP1` logical asset paths.
pub mod asset_path {
    /// Stage 1 binary layout path.
    pub const STAGE_1: &str = "stages/01_lantern_vault.bin";
    /// Stage 2 binary layout path.
    pub const STAGE_2: &str = "stages/02_shadow_cistern.bin";
    /// Stage 3 binary layout path.
    pub const STAGE_3: &str = "stages/03_obsidian_treasury.bin";
    /// Packed `Bpp4` background tileset path.
    pub const BG_TILES: &str = "tiles/bg_4bpp.bin";
    /// Packed `Bpp4` actor/item sprite sheet path.
    pub const SPRITE_SHEET: &str = "sprites/actors_4bpp.bin";
    /// Stage 1 background palette path.
    pub const PAL_STAGE_1: &str = "palettes/stage_01.pal";
    /// Stage 2 background palette path.
    pub const PAL_STAGE_2: &str = "palettes/stage_02.pal";
    /// Stage 3 background palette path.
    pub const PAL_STAGE_3: &str = "palettes/stage_03.pal";
    /// Actor palette 0 (Thief).
    pub const PAL_ACTORS_0: &str = "palettes/actors_00.pal";
    /// Actor palette 1 (Patrol Guard).
    pub const PAL_ACTORS_1: &str = "palettes/actors_01.pal";
    /// Actor palette 2 (Lantern Sentinel / Alert).
    pub const PAL_ACTORS_2: &str = "palettes/actors_02.pal";
    /// Actor palette 3 (Loot / Extraction).
    pub const PAL_ACTORS_3: &str = "palettes/actors_03.pal";
    /// Actor palette 4 (Smoke / Sparks / FX).
    pub const PAL_ACTORS_4: &str = "palettes/actors_04.pal";
}

/// All 13 canonical asset paths expected in the verified `GAP1` pack.
pub const ALL_ASSET_PATHS: [&str; 13] = [
    asset_path::STAGE_1,
    asset_path::STAGE_2,
    asset_path::STAGE_3,
    asset_path::BG_TILES,
    asset_path::SPRITE_SHEET,
    asset_path::PAL_STAGE_1,
    asset_path::PAL_STAGE_2,
    asset_path::PAL_STAGE_3,
    asset_path::PAL_ACTORS_0,
    asset_path::PAL_ACTORS_1,
    asset_path::PAL_ACTORS_2,
    asset_path::PAL_ACTORS_3,
    asset_path::PAL_ACTORS_4,
];

/// Tile graphic indices into `tiles/bg_4bpp.bin`.
pub mod tile_id {
    /// Blank tile (`0`).
    pub const BLANK: u16 = 0;
    /// Deep parallax brick/stone grid backdrop (`1`).
    pub const BG_GRID: u16 = 1;
    /// Stone wall / pillar (`2`).
    pub const WALL: u16 = 2;
    /// Dungeon flagstone floor (`3`).
    pub const FLOOR: u16 = 3;
    /// Shallow cistern water (`4`).
    pub const CISTERN: u16 = 4;
    /// Laser tripwire conduit (`5`).
    pub const LASER: u16 = 5;
    /// Dim shadow alcove / stealth rug (`6`).
    pub const SHADOW: u16 = 6;
    /// Wall torch sconce floor tile (`7`).
    pub const TORCH: u16 = 7;
    /// Locked extraction gate (`8`).
    pub const EXIT_LOCKED: u16 = 8;
    /// Unlocked extraction gate (`9`).
    pub const EXIT_OPEN: u16 = 9;
}

/// Sprite tile indices into `sprites/actors_4bpp.bin`.
pub mod sprite_tile {
    /// Thief idle frame 0.
    pub const THIEF_IDLE_0: u16 = 0;
    /// Thief sneak/move frame 1.
    pub const THIEF_IDLE_1: u16 = 1;
    /// Thief shadow-dash frame.
    pub const THIEF_DASH: u16 = 2;
    /// Thief hurt frame.
    pub const THIEF_HURT: u16 = 3;
    /// Thief heist-cleared victory frame.
    pub const THIEF_VICTORY: u16 = 4;
    /// Patrol guard frame 0.
    pub const GUARD_0: u16 = 5;
    /// Patrol guard stride frame 1.
    pub const GUARD_1: u16 = 6;
    /// Suspicious guard frame.
    pub const GUARD_SUSPICIOUS: u16 = 7;
    /// Alert pursuing guard frame.
    pub const GUARD_ALERT: u16 = 8;
    /// Lantern sentinel frame 0.
    pub const SENTINEL_0: u16 = 9;
    /// Lantern sentinel scan/alert frame.
    pub const SENTINEL_ALERT: u16 = 10;
    /// Loot gem frame 0.
    pub const LOOT_GEM_0: u16 = 11;
    /// Loot gem glint frame 1.
    pub const LOOT_GEM_1: u16 = 12;
    /// Smoke bomb supply pickup.
    pub const SMOKE_SUPPLY: u16 = 13;
    /// Smoke cloud overlay sprite.
    pub const SMOKE_PUFF: u16 = 14;
    /// Alert exclamation spark.
    pub const ALARM_SPARK: u16 = 15;
}

/// Errors returned while packing, verifying, or decoding `GAP1` stage assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageAssetError {
    /// Underlying `game-asset-pack` error.
    Pack(AssetError),
    /// Underlying `palette-indexed` error.
    Palette(PaletteError),
    /// Underlying `game-grid-nav` error.
    Nav(NavError),
    /// Underlying `physics2d-kinematic` error.
    Physics(PhysicsError),
    /// Underlying `lighting2d-visibility` error.
    Visibility(VisibilityError),
    /// Missing expected asset path in decoded `GAP1` pack.
    MissingAsset(&'static str),
    /// Corrupted or invalid binary stage payload.
    InvalidStagePayload(&'static str),
    /// Invalid palette payload length (expected `64` bytes = 16 RGBA8 entries).
    InvalidPalettePayload(&'static str),
}

impl fmt::Display for StageAssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pack(e) => write!(f, "GAP1 asset pack error: {e}"),
            Self::Palette(e) => write!(f, "palette error: {e}"),
            Self::Nav(e) => write!(f, "nav error: {e}"),
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Visibility(e) => write!(f, "visibility error: {e}"),
            Self::MissingAsset(path) => write!(f, "missing required GAP1 asset: {path}"),
            Self::InvalidStagePayload(msg) => write!(f, "invalid stage payload: {msg}"),
            Self::InvalidPalettePayload(path) => write!(f, "invalid palette payload: {path}"),
        }
    }
}

impl std::error::Error for StageAssetError {}

impl From<AssetError> for StageAssetError {
    fn from(v: AssetError) -> Self {
        Self::Pack(v)
    }
}
impl From<PaletteError> for StageAssetError {
    fn from(v: PaletteError) -> Self {
        Self::Palette(v)
    }
}
impl From<NavError> for StageAssetError {
    fn from(v: NavError) -> Self {
        Self::Nav(v)
    }
}
impl From<PhysicsError> for StageAssetError {
    fn from(v: PhysicsError) -> Self {
        Self::Physics(v)
    }
}
impl From<VisibilityError> for StageAssetError {
    fn from(v: VisibilityError) -> Self {
        Self::Visibility(v)
    }
}

/// Logical terrain cell kind used for FOV opacity, navigation costs, collision, and rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellKind {
    /// Impassable stone wall or pillar (`cost = 0`, `Opaque`, `Solid`).
    Wall = 0,
    /// Standard dungeon flagstone floor (`cost = 1`, `Transparent`, `Empty`).
    Floor = 1,
    /// Shallow cistern water (`cost = 4`, `Transparent`, `Empty` + `ATTR_WATER`).
    Cistern = 2,
    /// Laser tripwire conduit (`cost = 3`, `Transparent`, `Hazard` when active).
    Laser = 3,
    /// Shadow alcove reducing detection range (`cost = 1`, `Transparent`, `Empty`).
    Shadow = 4,
    /// Mounted torch sconce (`cost = 1`, `Transparent`, `Empty`, emits flickering torchlight).
    Torch = 5,
    /// Extraction gate (`cost = 1`, `Transparent`, `Empty`, unlocks once all gems collected).
    ExitGate = 6,
}

impl CellKind {
    /// Convert to `game-grid-nav` integer movement cost.
    pub const fn nav_cost(self) -> u16 {
        match self {
            Self::Wall => COST_WALL,
            Self::Floor | Self::Shadow | Self::Torch | Self::ExitGate => COST_FLOOR,
            Self::Cistern => COST_CISTERN,
            Self::Laser => COST_LASER,
        }
    }

    /// Convert to `lighting2d-visibility` base cell opacity.
    pub const fn opacity(self) -> CellOpacity {
        match self {
            Self::Wall => CellOpacity::Opaque,
            _ => CellOpacity::Transparent,
        }
    }

    /// Convert to `physics2d-kinematic` tile solidity (`lasers_active` gates `Laser` hazard).
    pub const fn solidity(self, lasers_active: bool) -> TileSolidity {
        match self {
            Self::Wall => TileSolidity::Solid,
            Self::Laser if lasers_active => TileSolidity::Hazard,
            _ => TileSolidity::Empty,
        }
    }

    /// Convert to `tilemap2d::TileCell` (`exit_open` selects locked vs open gate graphic).
    pub const fn to_tile_cell(self, stage: u8, exit_open: bool) -> TileCell {
        let bank = match stage {
            2 => 1,
            3 => 2,
            _ => 0,
        };
        match self {
            Self::Wall => TileCell::tile(tile_id::WALL)
                .with_bank(bank)
                .with_attr(ATTR_SOLID),
            Self::Floor => TileCell::tile(tile_id::FLOOR).with_bank(bank),
            Self::Cistern => TileCell::tile(tile_id::CISTERN)
                .with_bank(bank)
                .with_attr(ATTR_WATER),
            Self::Laser => TileCell::tile(tile_id::LASER)
                .with_bank(bank)
                .with_attr(ATTR_HAZARD),
            Self::Shadow => TileCell::tile(tile_id::SHADOW).with_bank(bank),
            Self::Torch => TileCell::tile(tile_id::TORCH).with_bank(bank),
            Self::ExitGate => {
                let tid = if exit_open {
                    tile_id::EXIT_OPEN
                } else {
                    tile_id::EXIT_LOCKED
                };
                TileCell::tile(tid).with_bank(bank)
            }
        }
    }

    /// ASCII glyph representing this terrain cell.
    pub const fn ascii_glyph(self) -> char {
        match self {
            Self::Wall => '#',
            Self::Floor => '.',
            Self::Cistern => '~',
            Self::Laser => '^',
            Self::Shadow => ':',
            Self::Torch => 'T',
            Self::ExitGate => 'E',
        }
    }

    /// Encode to compact `u8`.
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    /// Decode from `u8` with strict validation (`CWE-20`).
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Wall),
            1 => Some(Self::Floor),
            2 => Some(Self::Cistern),
            3 => Some(Self::Laser),
            4 => Some(Self::Shadow),
            5 => Some(Self::Torch),
            6 => Some(Self::ExitGate),
            _ => None,
        }
    }
}

/// Entity spawn kind declared by a heist stage blueprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SpawnKind {
    /// Patrol guard (`G`) walking between `coord` and `patrol_target`.
    GuardPatrol = 0,
    /// Lantern sentinel (`S`) carrying a dynamic light source and scanning corridor.
    LanternSentinel = 1,
    /// Loot gem (`$`) required to unlock the extraction gate.
    LootGem = 2,
    /// Smoke bomb supply pickup (`B`).
    SmokeSupply = 3,
}

impl SpawnKind {
    /// Encode to compact `u8`.
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    /// Decode from `u8`.
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::GuardPatrol),
            1 => Some(Self::LanternSentinel),
            2 => Some(Self::LootGem),
            3 => Some(Self::SmokeSupply),
            _ => None,
        }
    }
}

/// Spawn record parsed from a stage asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageSpawn {
    /// Spawn entity kind.
    pub kind: SpawnKind,
    /// Initial grid coordinate `(x, y)`.
    pub coord: NavCoord,
    /// Secondary patrol waypoint (used for guards/sentinels).
    pub patrol_target: NavCoord,
}

/// Parsed representation of one `24 x 16` stealth heist stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageLayout {
    /// Stage number (`1..=3`).
    pub stage: u8,
    /// Human-readable heist stage title.
    pub name: &'static str,
    /// Row-major `24 x 16` terrain grid.
    pub cells: [CellKind; STAGE_CELLS],
    /// Player thief starting grid coordinate.
    pub player_start: NavCoord,
    /// Extraction gate coordinate.
    pub exit_coord: NavCoord,
    /// Initial stage spawns (guards, sentinels, loot gems, smoke supplies).
    pub spawns: Vec<StageSpawn>,
}

const STAGE_1_MAP: [&str; 16] = [
    "########################",
    "#..T....#......#....T..#",
    "#..$....#..B...#.......#",
    "#.......#......#...G...#",
    "#..###..:......:..###..#",
    "#.......:......:.......#",
    "#...T......##......T...#",
    "#.@........##.......$E.#",
    "#..........##..........#",
    "#...T..............T...#",
    "#.......:......:.......#",
    "#..###..:..G...:..###..#",
    "#.......#......#.......#",
    "#.......#..$...#.......#",
    "#..T....#......#....T..#",
    "########################",
];

const STAGE_2_MAP: [&str; 16] = [
    "########################",
    "#..T...~~~~..~~~~...T..#",
    "#..$...~~~~..~~~~...$..#",
    "#......#........#......#",
    "#..##..#...B....#..##..#",
    "#..##..:..^..^..:..##..#",
    "#......:........:......#",
    "#.@....T...##...T...E..#",
    "#......:........:......#",
    "#..##..:..^..^..:..##..#",
    "#..##..#....S...#..##..#",
    "#......#........#......#",
    "#..G...~~~~..~~~~...G..#",
    "#......~~~~..~~~~..$...#",
    "#..T................T..#",
    "########################",
];

const STAGE_3_MAP: [&str; 16] = [
    "########################",
    "#..T...#........#...T..#",
    "#..$...#...B....#...$..#",
    "#......:..^..^..:......#",
    "#..##..............##..#",
    "#..##..T...##...T..##..#",
    "#......S...##...S......#",
    "#.@........##.......E..#",
    "#..........##..........#",
    "#......T...##...T......#",
    "#..##..............##..#",
    "#..##..:..^..^..:..##..#",
    "#..$...#...G....#...$..#",
    "#......#........#......#",
    "#..T.......G........T..#",
    "########################",
];

/// Return the canonical heist stage title for stage `1..=3`.
pub const fn stage_name(stage: u8) -> &'static str {
    match stage {
        1 => "Lantern Vault",
        2 => "Shadow Cistern",
        3 => "Obsidian Treasury",
        _ => "Unknown Stage",
    }
}

/// Return the canonical `GAP1` logical path for stage `1..=3`.
pub const fn stage_asset_path(stage: u8) -> Option<&'static str> {
    match stage {
        1 => Some(asset_path::STAGE_1),
        2 => Some(asset_path::STAGE_2),
        3 => Some(asset_path::STAGE_3),
        _ => None,
    }
}

/// Build canonical stage binary payload bytes for packing into `GAP1`.
fn build_stage_payload(stage: u8) -> Option<Vec<u8>> {
    let rows = match stage {
        1 => &STAGE_1_MAP,
        2 => &STAGE_2_MAP,
        3 => &STAGE_3_MAP,
        _ => return None,
    };

    let mut cells = [CellKind::Floor; STAGE_CELLS];
    let mut player_start = NavCoord::new(2, 7);
    let mut exit_coord = NavCoord::new(21, 7);
    let mut spawns: Vec<StageSpawn> = Vec::with_capacity(16);

    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let coord = NavCoord::new(x as u16, y as u16);
            let idx = y * usize::from(STAGE_COLS) + x;
            let cell = match ch {
                '#' => CellKind::Wall,
                '~' => CellKind::Cistern,
                '^' => CellKind::Laser,
                ':' => CellKind::Shadow,
                'T' => CellKind::Torch,
                'E' => {
                    exit_coord = coord;
                    CellKind::ExitGate
                }
                '@' => {
                    player_start = coord;
                    CellKind::Floor
                }
                'G' => {
                    let patrol_target = patrol_endpoint_for(stage, coord);
                    spawns.push(StageSpawn {
                        kind: SpawnKind::GuardPatrol,
                        coord,
                        patrol_target,
                    });
                    CellKind::Floor
                }
                'S' => {
                    let patrol_target = patrol_endpoint_for(stage, coord);
                    spawns.push(StageSpawn {
                        kind: SpawnKind::LanternSentinel,
                        coord,
                        patrol_target,
                    });
                    CellKind::Floor
                }
                '$' => {
                    spawns.push(StageSpawn {
                        kind: SpawnKind::LootGem,
                        coord,
                        patrol_target: coord,
                    });
                    CellKind::Floor
                }
                'B' => {
                    spawns.push(StageSpawn {
                        kind: SpawnKind::SmokeSupply,
                        coord,
                        patrol_target: coord,
                    });
                    CellKind::Floor
                }
                _ => CellKind::Floor,
            };
            if let Some(dst) = cells.get_mut(idx) {
                *dst = cell;
            }
        }
    }

    let mut out = Vec::with_capacity(8 + STAGE_CELLS + spawns.len() * 5);
    out.push(stage);
    out.push(STAGE_COLS as u8);
    out.push(STAGE_ROWS as u8);
    out.push(player_start.x as u8);
    out.push(player_start.y as u8);
    out.push(exit_coord.x as u8);
    out.push(exit_coord.y as u8);
    out.push(spawns.len() as u8);
    for c in cells {
        out.push(c.to_u8());
    }
    for sp in spawns {
        out.push(sp.kind.to_u8());
        out.push(sp.coord.x as u8);
        out.push(sp.coord.y as u8);
        out.push(sp.patrol_target.x as u8);
        out.push(sp.patrol_target.y as u8);
    }
    Some(out)
}

const fn patrol_endpoint_for(stage: u8, coord: NavCoord) -> NavCoord {
    match (stage, coord.x, coord.y) {
        (1, 19, 3) => NavCoord::new(19, 12),
        (1, 11, 11) => NavCoord::new(14, 11),
        (2, 3, 12) => NavCoord::new(6, 12),
        (2, 20, 12) => NavCoord::new(17, 12),
        (2, 12, 10) => NavCoord::new(9, 10),
        (3, 7, 6) => NavCoord::new(7, 9),
        (3, 16, 6) => NavCoord::new(16, 9),
        (3, 11, 12) => NavCoord::new(14, 12),
        (3, 11, 14) => NavCoord::new(18, 14),
        _ => coord,
    }
}

/// Decode a validated [`StageLayout`] from a `GAP1` `AssetKind::LevelData` payload.
pub fn decode_stage_payload(bytes: &[u8]) -> Result<StageLayout, StageAssetError> {
    if bytes.len() < 8 + STAGE_CELLS {
        return Err(StageAssetError::InvalidStagePayload(
            "truncated stage header/grid",
        ));
    }
    let stage = bytes[0];
    if !(1..=3).contains(&stage) {
        return Err(StageAssetError::InvalidStagePayload("invalid stage number"));
    }
    let cols = bytes[1];
    let rows = bytes[2];
    if u16::from(cols) != STAGE_COLS || u16::from(rows) != STAGE_ROWS {
        return Err(StageAssetError::InvalidStagePayload(
            "stage dimensions mismatch",
        ));
    }
    let px = bytes[3];
    let py = bytes[4];
    let ex = bytes[5];
    let ey = bytes[6];
    if u16::from(px) >= STAGE_COLS
        || u16::from(py) >= STAGE_ROWS
        || u16::from(ex) >= STAGE_COLS
        || u16::from(ey) >= STAGE_ROWS
    {
        return Err(StageAssetError::InvalidStagePayload(
            "start/exit out of bounds",
        ));
    }
    let spawn_count = usize::from(bytes[7]);
    let expected_len = 8 + STAGE_CELLS + spawn_count * 5;
    if bytes.len() != expected_len {
        return Err(StageAssetError::InvalidStagePayload(
            "stage payload length mismatch",
        ));
    }

    let mut cells = [CellKind::Floor; STAGE_CELLS];
    for (dst, &raw) in cells.iter_mut().zip(bytes[8..8 + STAGE_CELLS].iter()) {
        *dst = CellKind::from_u8(raw)
            .ok_or(StageAssetError::InvalidStagePayload("unknown cell tag"))?;
    }

    let mut spawns = Vec::with_capacity(spawn_count);
    let spawn_bytes = &bytes[8 + STAGE_CELLS..];
    for chunk in spawn_bytes.as_chunks::<5>().0 {
        let kind = SpawnKind::from_u8(chunk[0])
            .ok_or(StageAssetError::InvalidStagePayload("unknown spawn tag"))?;
        let sx = chunk[1];
        let sy = chunk[2];
        let tx = chunk[3];
        let ty = chunk[4];
        if u16::from(sx) >= STAGE_COLS
            || u16::from(sy) >= STAGE_ROWS
            || u16::from(tx) >= STAGE_COLS
            || u16::from(ty) >= STAGE_ROWS
        {
            return Err(StageAssetError::InvalidStagePayload(
                "spawn coordinate out of bounds",
            ));
        }
        spawns.push(StageSpawn {
            kind,
            coord: NavCoord::new(u16::from(sx), u16::from(sy)),
            patrol_target: NavCoord::new(u16::from(tx), u16::from(ty)),
        });
    }

    Ok(StageLayout {
        stage,
        name: stage_name(stage),
        cells,
        player_start: NavCoord::new(u16::from(px), u16::from(py)),
        exit_coord: NavCoord::new(u16::from(ex), u16::from(ey)),
        spawns,
    })
}

/// Build the canonical `GAP1` wire archive containing all 3 heist stages, `Bpp4`
/// tilesets/sprites, and 16-color palettes.
pub fn build_canonical_gap1_wire() -> Result<Vec<u8>, StageAssetError> {
    let mut pack = AssetPack::new(STEALTH_PACK_MAX_ASSETS, STEALTH_PACK_MAX_PAYLOAD)?;

    for stage in 1..=3_u8 {
        let path = stage_asset_path(stage)
            .ok_or(StageAssetError::InvalidStagePayload("invalid stage index"))?;
        let payload = build_stage_payload(stage)
            .ok_or(StageAssetError::InvalidStagePayload("stage build failed"))?;
        let _ = pack.insert(AssetKind::LevelData, path, &payload)?;
    }

    let bg_tiles = build_bg_tiles_bpp4()?;
    let _ = pack.insert(AssetKind::Tilemap, asset_path::BG_TILES, &bg_tiles)?;

    let sprite_tiles = build_sprite_tiles_bpp4()?;
    let _ = pack.insert(
        AssetKind::SpriteSheet,
        asset_path::SPRITE_SHEET,
        &sprite_tiles,
    )?;

    let stage1_pal = serialize_palette_16(&[
        [0, 0, 0, 0],
        [14, 16, 26, 255],    // 1: mortar / dark line
        [28, 32, 48, 255],    // 2: stone detail
        [52, 58, 78, 255],    // 3: wall face
        [94, 102, 128, 255],  // 4: wall highlight
        [26, 30, 42, 255],    // 5: flagstone floor
        [38, 44, 62, 255],    // 6: floor speck
        [20, 62, 92, 255],    // 7: water dark
        [44, 126, 174, 255],  // 8: water ripple
        [218, 52, 68, 255],   // 9: laser crimson
        [255, 185, 65, 255],  // 10: torch ember gold
        [12, 14, 22, 255],    // 11: bg parallax base
        [16, 18, 32, 255],    // 12: shadow alcove
        [40, 140, 88, 255],   // 13: exit open emerald
        [130, 44, 52, 255],   // 14: exit locked ruby
        [255, 232, 130, 255], // 15: torch core
    ]);
    let stage2_pal = serialize_palette_16(&[
        [0, 0, 0, 0],
        [10, 20, 30, 255],
        [20, 40, 56, 255],
        [40, 74, 92, 255],
        [78, 134, 156, 255],
        [20, 32, 42, 255],
        [32, 50, 64, 255],
        [16, 78, 118, 255],
        [54, 168, 212, 255],
        [232, 54, 78, 255],
        [255, 195, 72, 255],
        [8, 16, 24, 255],
        [12, 22, 34, 255],
        [48, 175, 108, 255],
        [150, 46, 58, 255],
        [255, 240, 145, 255],
    ]);
    let stage3_pal = serialize_palette_16(&[
        [0, 0, 0, 0],
        [18, 12, 24, 255],
        [36, 24, 48, 255],
        [62, 42, 82, 255],
        [114, 78, 148, 255],
        [24, 18, 34, 255],
        [38, 28, 52, 255],
        [26, 48, 96, 255],
        [68, 114, 192, 255],
        [248, 48, 82, 255],
        [255, 208, 76, 255],
        [12, 8, 18, 255],
        [14, 10, 24, 255],
        [56, 196, 118, 255],
        [176, 42, 64, 255],
        [255, 244, 160, 255],
    ]);

    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_STAGE_1, &stage1_pal)?;
    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_STAGE_2, &stage2_pal)?;
    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_STAGE_3, &stage3_pal)?;

    let thief_pal = make_actor_palette(
        [32, 88, 148, 255],
        [64, 168, 224, 255],
        [180, 232, 255, 255],
        [255, 255, 255, 255],
    );
    let guard_pal = make_actor_palette(
        [112, 46, 52, 255],
        [188, 72, 76, 255],
        [244, 178, 128, 255],
        [255, 240, 215, 255],
    );
    let sentinel_pal = make_actor_palette(
        [136, 56, 24, 255],
        [232, 124, 42, 255],
        [255, 218, 92, 255],
        [255, 250, 225, 255],
    );
    let loot_pal = make_actor_palette(
        [36, 138, 92, 255],
        [72, 224, 148, 255],
        [255, 224, 72, 255],
        [255, 255, 230, 255],
    );
    let fx_pal = make_actor_palette(
        [96, 108, 128, 255],
        [168, 184, 206, 255],
        [255, 210, 72, 255],
        [255, 255, 245, 255],
    );

    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_ACTORS_0, &thief_pal)?;
    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_ACTORS_1, &guard_pal)?;
    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_ACTORS_2, &sentinel_pal)?;
    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_ACTORS_3, &loot_pal)?;
    let _ = pack.insert(AssetKind::Palette, asset_path::PAL_ACTORS_4, &fx_pal)?;

    let wire_len = pack.encoded_size()?;
    let mut wire = vec![0_u8; wire_len];
    let written = encode_gap1(&pack, &mut wire)?;
    wire.truncate(written);
    Ok(wire)
}

/// Decode and authenticate the canonical `GAP1` asset pack via `game_asset_pack::decode()`,
/// verifying that every expected logical asset path is present via `get_by_path()`.
pub fn load_verified_gap1_pack() -> Result<AssetPack, StageAssetError> {
    let wire = build_canonical_gap1_wire()?;
    decode_and_verify_gap1_wire(&wire)
}

/// Decode an arbitrary `GAP1` wire buffer and verify all expected `play-stealth2d` paths exist.
pub fn decode_and_verify_gap1_wire(wire: &[u8]) -> Result<AssetPack, StageAssetError> {
    let mut pack = AssetPack::new(STEALTH_PACK_MAX_ASSETS, STEALTH_PACK_MAX_PAYLOAD)?;
    decode_gap1(wire, &mut pack)?;
    for path in ALL_ASSET_PATHS {
        if pack.get_by_path(path).is_none() {
            return Err(StageAssetError::MissingAsset(path));
        }
    }
    Ok(pack)
}

/// Load a [`StageLayout`] (`1..=3`) exclusively via `AssetPack::get_payload_by_path()`.
pub fn load_stage_from_pack(pack: &AssetPack, stage: u8) -> Result<StageLayout, StageAssetError> {
    let path = stage_asset_path(stage)
        .ok_or(StageAssetError::InvalidStagePayload("stage out of 1..=3"))?;
    let (_entry, payload) = pack
        .get_payload_by_path(path)
        .ok_or(StageAssetError::MissingAsset(path))?;
    decode_stage_payload(payload)
}

/// Load a 16-color `Bpp4` [`Palette`] from a `GAP1` pack by logical path.
pub fn load_palette_from_pack(
    pack: &AssetPack,
    path: &'static str,
) -> Result<Palette, StageAssetError> {
    let (_entry, bytes) = pack
        .get_payload_by_path(path)
        .ok_or(StageAssetError::MissingAsset(path))?;
    if bytes.len() != 64 {
        return Err(StageAssetError::InvalidPalettePayload(path));
    }
    let mut colors = [[0_u8; 4]; 16];
    for (dst, chunk) in colors.iter_mut().zip(bytes.as_chunks::<4>().0.iter()) {
        *dst = *chunk;
    }
    Ok(Palette::from_colors(BitDepth::Bpp4, &colors)?)
}

/// Synchronize `game-grid-nav::NavGrid` movement costs from `cells`.
pub fn sync_nav_from_cells(cells: &[CellKind], nav: &mut NavGrid) -> Result<(), StageAssetError> {
    for (idx, cell) in cells.iter().enumerate() {
        let x = (idx % usize::from(STAGE_COLS)) as u16;
        let y = (idx / usize::from(STAGE_COLS)) as u16;
        nav.set_cost(NavCoord::new(x, y), cell.nav_cost())?;
    }
    Ok(())
}

/// Synchronize `physics2d-kinematic::TileColliderGrid` from `cells` and laser phase.
pub fn sync_collider_from_cells(
    cells: &[CellKind],
    lasers_active: bool,
    collider: &mut TileColliderGrid,
) -> Result<(), StageAssetError> {
    for (idx, cell) in cells.iter().enumerate() {
        let x = (idx % usize::from(STAGE_COLS)) as u16;
        let y = (idx / usize::from(STAGE_COLS)) as u16;
        collider.set_tile(x, y, cell.solidity(lasers_active))?;
    }
    Ok(())
}

/// Synchronize `lighting2d-visibility::VisibilityGrid` base opacities from `cells`
/// plus active smoke-bomb cloud coordinates (`CellOpacity::Opaque`).
pub fn sync_visibility_opacities(
    cells: &[CellKind],
    smoke_tiles: &[NavCoord],
    grid: &mut VisibilityGrid,
) -> Result<(), StageAssetError> {
    for (idx, cell) in cells.iter().enumerate() {
        let x = (idx % usize::from(STAGE_COLS)) as i32;
        let y = (idx / usize::from(STAGE_COLS)) as i32;
        grid.set_opacity(x, y, cell.opacity())?;
    }
    for coord in smoke_tiles {
        grid.set_opacity(i32::from(coord.x), i32::from(coord.y), CellOpacity::Opaque)?;
    }
    Ok(())
}

fn serialize_palette_16(colors: &[Rgba8; 16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    for c in colors {
        out.extend_from_slice(c);
    }
    out
}

fn make_actor_palette(dark: Rgba8, mid: Rgba8, accent: Rgba8, bright: Rgba8) -> Vec<u8> {
    let mut colors = [[0_u8; 4]; 16];
    colors[0] = [0, 0, 0, 0];
    colors[1] = [14, 14, 20, 255];
    colors[2] = dark;
    colors[3] = mid;
    colors[4] = accent;
    colors[5] = bright;
    colors[6] = [255, 64, 72, 255];
    colors[7] = [255, 218, 75, 255];
    colors[8] = [72, 232, 255, 255];
    serialize_palette_16(&colors)
}

fn pack_16x16_tile(
    buf: &mut [u8],
    tile_index: usize,
    mut pixel_fn: impl FnMut(usize, usize) -> u8,
) -> Result<(), StageAssetError> {
    let row_bytes = packed_row_len(BitDepth::Bpp4, u32::from(TILE_PX))?;
    let tile_offset = tile_index * TILE_PACKED_BYTES;
    for y in 0..usize::from(TILE_PX) {
        let row_start = tile_offset + y * row_bytes;
        let row_end = row_start + row_bytes;
        let row_slice = buf
            .get_mut(row_start..row_end)
            .ok_or(StageAssetError::InvalidStagePayload("tile buffer bounds"))?;
        for x in 0..usize::from(TILE_PX) {
            let color_idx = pixel_fn(x, y) & 0x0F;
            set_index(BitDepth::Bpp4, row_slice, x, color_idx)?;
        }
    }
    Ok(())
}

fn build_bg_tiles_bpp4() -> Result<Vec<u8>, StageAssetError> {
    let mut bytes = vec![0_u8; NUM_BG_TILES * TILE_PACKED_BYTES];

    pack_16x16_tile(&mut bytes, tile_id::BLANK as usize, |_, _| 0)?;
    pack_16x16_tile(&mut bytes, tile_id::BG_GRID as usize, |x, y| {
        if x == 0 || y == 0 {
            2
        } else if (x + y).is_multiple_of(8) {
            1
        } else {
            11
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::WALL as usize, |x, y| {
        if x == 0 || y == 0 || x == 15 || y == 15 {
            4
        } else if (x == 3 || x == 12) && (3..=12).contains(&y) {
            2
        } else {
            3
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::FLOOR as usize, |x, y| {
        if (x == 0 || y == 0) && (x + y).is_multiple_of(2) {
            1
        } else if (x == 7 && y == 7) || (x == 8 && y == 8) {
            6
        } else {
            5
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::CISTERN as usize, |x, y| {
        if (y == 4 || y == 11) && (x + y) % 4 < 2 {
            8
        } else {
            7
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::LASER as usize, |x, y| {
        if (6..=9).contains(&x) && (6..=9).contains(&y) {
            9
        } else if (x == 0 || x == 15) && (y == 7 || y == 8) {
            10
        } else {
            5
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::SHADOW as usize, |x, y| {
        if (x + y).is_multiple_of(4) {
            1
        } else {
            12
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::TORCH as usize, |x, y| {
        if (6..=9).contains(&x) && (5..=8).contains(&y) {
            15
        } else if (5..=10).contains(&x) && (4..=10).contains(&y) {
            10
        } else {
            5
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::EXIT_LOCKED as usize, |x, y| {
        if x <= 1 || x >= 14 || y <= 1 || y >= 14 {
            14
        } else if x == 7 || x == 8 {
            4
        } else {
            1
        }
    })?;
    pack_16x16_tile(&mut bytes, tile_id::EXIT_OPEN as usize, |x, y| {
        if x <= 1 || x >= 14 || y <= 1 || y >= 14 {
            13
        } else if (5..=10).contains(&x) && (5..=10).contains(&y) {
            15
        } else {
            13
        }
    })?;

    Ok(bytes)
}

fn build_sprite_tiles_bpp4() -> Result<Vec<u8>, StageAssetError> {
    let mut bytes = vec![0_u8; NUM_SPRITE_TILES * TILE_PACKED_BYTES];

    for idx in [sprite_tile::THIEF_IDLE_0, sprite_tile::THIEF_IDLE_1] {
        let cloak = usize::from(idx == sprite_tile::THIEF_IDLE_1);
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (5..=10).contains(&x) && (2..=6).contains(&y) {
                if y == 4 && (x == 6 || x == 9) {
                    5
                } else {
                    4
                }
            } else if (4..=11).contains(&x) && (7..=12 + cloak).contains(&y) {
                3
            } else if (x == 5 || x == 10) && y == 13 {
                2
            } else {
                0
            }
        })?;
    }

    pack_16x16_tile(&mut bytes, sprite_tile::THIEF_DASH as usize, |x, y| {
        if (4..=11).contains(&x) && (3..=12).contains(&y) {
            8
        } else {
            0
        }
    })?;

    pack_16x16_tile(&mut bytes, sprite_tile::THIEF_HURT as usize, |x, y| {
        if (4..=11).contains(&x) && (3..=12).contains(&y) {
            6
        } else {
            0
        }
    })?;

    pack_16x16_tile(&mut bytes, sprite_tile::THIEF_VICTORY as usize, |x, y| {
        if (4..=11).contains(&x) && (2..=13).contains(&y) {
            7
        } else {
            0
        }
    })?;

    for idx in [sprite_tile::GUARD_0, sprite_tile::GUARD_1] {
        let stride = usize::from(idx == sprite_tile::GUARD_1);
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (4..=11).contains(&x) && (3..=12).contains(&y) {
                if y <= 5 {
                    4
                } else if y == 6 {
                    1
                } else {
                    3
                }
            } else if (x == 5 + stride || x == 10 - stride) && y == 13 {
                2
            } else {
                0
            }
        })?;
    }

    pack_16x16_tile(
        &mut bytes,
        sprite_tile::GUARD_SUSPICIOUS as usize,
        |x, y| {
            if (4..=11).contains(&x) && (3..=12).contains(&y) {
                if y <= 5 {
                    7
                } else {
                    3
                }
            } else {
                0
            }
        },
    )?;

    pack_16x16_tile(&mut bytes, sprite_tile::GUARD_ALERT as usize, |x, y| {
        if (4..=11).contains(&x) && (3..=12).contains(&y) {
            if y <= 5 {
                6
            } else {
                3
            }
        } else {
            0
        }
    })?;

    for idx in [sprite_tile::SENTINEL_0, sprite_tile::SENTINEL_ALERT] {
        let alert = idx == sprite_tile::SENTINEL_ALERT;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (3..=12).contains(&x) && (3..=12).contains(&y) {
                if (x == 11 || x == 12) && (6..=9).contains(&y) {
                    7
                } else if alert && y <= 5 {
                    6
                } else {
                    3
                }
            } else {
                0
            }
        })?;
    }

    for idx in [sprite_tile::LOOT_GEM_0, sprite_tile::LOOT_GEM_1] {
        let glint = idx == sprite_tile::LOOT_GEM_1;
        pack_16x16_tile(&mut bytes, idx as usize, |x, y| {
            if (x.abs_diff(7) + y.abs_diff(7)) <= 4 {
                if glint && (x == 7 || y == 7) {
                    5
                } else {
                    4
                }
            } else {
                0
            }
        })?;
    }

    pack_16x16_tile(&mut bytes, sprite_tile::SMOKE_SUPPLY as usize, |x, y| {
        let dx = x as i32 - 7;
        let dy = y as i32 - 8;
        if dx * dx + dy * dy <= 16 {
            2
        } else if (x == 7 || x == 8) && (2..=4).contains(&y) {
            7
        } else {
            0
        }
    })?;

    pack_16x16_tile(&mut bytes, sprite_tile::SMOKE_PUFF as usize, |x, y| {
        let dx = x as i32 - 7;
        let dy = y as i32 - 7;
        if dx * dx + dy * dy <= 25 {
            2
        } else {
            0
        }
    })?;

    pack_16x16_tile(&mut bytes, sprite_tile::ALARM_SPARK as usize, |x, y| {
        if (x == 7 || x == 8) && ((3..=9).contains(&y) || y == 11 || y == 12) {
            6
        } else {
            0
        }
    })?;

    Ok(bytes)
}
