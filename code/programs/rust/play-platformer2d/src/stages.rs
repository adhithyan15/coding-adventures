//! # Handcrafted Stages (ASCII level maps -> `physics2d-kinematic` + `tilemap2d`)
//!
//! Each stage is a hand-drawn ASCII map. One character is one 16x16 tile.
//! [`parse_stage`] validates the map (bounded size, known characters, exactly
//! one player start and one goal) and lowers it into two parallel views:
//!
//! ```text
//!                    ┌──► TileColliderGrid (physics2d-kinematic)  Solid / OneWay / Hazard
//!   ASCII map ──►────┤
//!                    ├──► Vec<TileCell>     (tilemap2d)           grass / dirt / plank / spikes
//!                    └──► Vec<Spawn>        (game-entity-handles) coins, springs, checkpoints, ...
//! ```
//!
//! ## Legend
//!
//! | char | meaning                          | collider          |
//! |------|----------------------------------|-------------------|
//! | `.`  | empty air                        | `Empty`           |
//! | `#`  | ground (grass on top, dirt below)| `Solid`           |
//! | `B`  | stone block                      | `Solid`           |
//! | `-`  | one-way plank                    | `OneWayPlatform`  |
//! | `^`  | spikes                           | `Hazard`          |
//! | `o`  | coin                             | entity            |
//! | `S`  | spring                           | entity            |
//! | `C`  | checkpoint                       | entity            |
//! | `E`  | patrolling hazard beetle         | entity            |
//! | `P`  | player start (exactly one)       | entity            |
//! | `G`  | goal flag (exactly one)          | entity            |
//!
//! Rows may be ragged: short rows are right-padded with empty air, so a map
//! only spells out what it contains. Any column whose bottom cell is empty
//! becomes a bottomless **pit**: its bottom cell is silently marked `Hazard`
//! so falling off the world is fatal rather than a soft landing on the
//! world-clamp floor.

use crate::art::{TILE_DIRT, TILE_GRASS, TILE_PLANK, TILE_SPIKES, TILE_STONE};
use physics2d_kinematic::{PhysicsError, TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX};
use tilemap2d::{TileCell, ATTR_HAZARD, ATTR_ONE_WAY, ATTR_SOLID};

/// Maximum stage width in tiles (`physics2d_kinematic::MAX_GRID_DIM`).
pub const MAX_STAGE_WIDTH: usize = 256;
/// Maximum stage height in tiles.
pub const MAX_STAGE_HEIGHT: usize = 64;
/// Maximum number of entity spawns per stage (`CWE-400`).
pub const MAX_SPAWNS: usize = 192;
/// Number of built-in stages.
pub const STAGE_COUNT: u8 = 3;

/// Static description of a built-in stage.
#[derive(Debug, Clone, Copy)]
pub struct StageDef {
    /// Display name.
    pub name: &'static str,
    /// ASCII rows, top to bottom.
    pub rows: &'static [&'static str],
}

/// Stage 1: gentle introduction — steps, small pits, coins.
pub const STAGE_1: StageDef = StageDef {
    name: "Sunlit Meadow",
    rows: &[
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "..................................oo......................ooo",
        "........ooo...............o....................o........................o",
        "..................................BB....................#######",
        "..P...........B...................BB....................#######...............................G",
        "#########################...##################...######################...##########################",
        "#########################...##################...######################...##########################",
    ],
};

/// Stage 2: one-way plank bridges over wide gaps and spring launches over walls.
pub const STAGE_2: StageDef = StageDef {
    name: "Sky Bridges",
    rows: &[
        "",
        "",
        "",
        ".....................................ooooo",
        "....................................-------...........................................ooooo",
        "...........................................BB.......................................---------",
        "...........................................BB........ooo",
        "...........................................BB.......-----",
        ".........................ooo...............BB",
        "..................ooo...-----..............BB",
        ".................-----.....................BB....-----",
        "...........................................BB..................---------",
        "..P...................................S....BB...................................S.......................G",
        "###############...............##############################.............#####################################",
        "###############...............##############################.............#####################################",
    ],
};

/// Stage 3: checkpoints, spike fields, patrolling hazards, and stone spires.
pub const STAGE_3: StageDef = StageDef {
    name: "Spire Gauntlet",
    rows: &[
        "",
        "",
        "",
        "",
        "",
        "",
        ".......................................................oo",
        "......................................................----",
        "..............................................oo.................oo........oo.............................oo",
        "..............................................BB................----......----............................BB",
        "....................................---.......BB..........................................................BB",
        "............................................BBBB........................................................BBBB",
        "..P......B....E...B.......^^...C............BBBB....B....E.....B^^^^......^^^^....C.....B.....E......B..BBBB......G",
        "###################################.....################################################################################",
        "###################################.....################################################################################",
    ],
};

/// All built-in stages, indexed by `stage - 1`.
pub const STAGES: [StageDef; STAGE_COUNT as usize] = [STAGE_1, STAGE_2, STAGE_3];

/// Entity kinds that a stage map can spawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnKind {
    /// Collectible coin.
    Coin,
    /// Bounce spring.
    Spring,
    /// Respawn checkpoint.
    Checkpoint,
    /// Patrolling hazard beetle.
    Patrol,
    /// Stage-clear goal flag.
    Goal,
}

/// One entity spawn point in tile coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spawn {
    /// Entity kind.
    pub kind: SpawnKind,
    /// Tile column.
    pub tx: u16,
    /// Tile row.
    pub ty: u16,
}

/// Errors raised while validating a stage map (`CWE-20` / `CWE-400`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageError {
    /// Stage number outside `1..=STAGE_COUNT`.
    UnknownStage(u8),
    /// Map has zero rows, zero columns, or exceeds the size limits.
    InvalidDimensions {
        /// Widest row in tiles.
        width: usize,
        /// Row count.
        height: usize,
    },
    /// Map contains a character outside the legend.
    InvalidChar {
        /// Offending byte.
        ch: u8,
        /// Tile column.
        tx: usize,
        /// Tile row.
        ty: usize,
    },
    /// Map must contain exactly one `P`.
    PlayerStartCount(usize),
    /// Map must contain exactly one `G`.
    GoalCount(usize),
    /// More than [`MAX_SPAWNS`] entities.
    TooManySpawns(usize),
    /// Collider grid construction failed.
    Physics(PhysicsError),
}

impl core::fmt::Display for StageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnknownStage(s) => write!(f, "unknown stage {s} (expected 1..={STAGE_COUNT})"),
            Self::InvalidDimensions { width, height } => write!(
                f,
                "invalid stage dimensions {width}x{height} (max {MAX_STAGE_WIDTH}x{MAX_STAGE_HEIGHT})"
            ),
            Self::InvalidChar { ch, tx, ty } => {
                write!(f, "invalid stage byte 0x{ch:02x} at ({tx}, {ty})")
            }
            Self::PlayerStartCount(n) => write!(f, "stage needs exactly one P, found {n}"),
            Self::GoalCount(n) => write!(f, "stage needs exactly one G, found {n}"),
            Self::TooManySpawns(n) => write!(f, "stage has {n} spawns (max {MAX_SPAWNS})"),
            Self::Physics(e) => write!(f, "stage collider error: {e}"),
        }
    }
}

impl std::error::Error for StageError {}

impl From<PhysicsError> for StageError {
    fn from(value: PhysicsError) -> Self {
        Self::Physics(value)
    }
}

/// A fully validated, lowered stage.
#[derive(Debug, Clone)]
pub struct StageData {
    /// Display name.
    pub name: &'static str,
    /// Width in tiles.
    pub width: u16,
    /// Height in tiles.
    pub height: u16,
    /// Physics collider grid (`16 px` tiles in `Q24.8` subpixels).
    pub collider: TileColliderGrid,
    /// Row-major `tilemap2d` cells for the playfield layer.
    pub cells: Vec<TileCell>,
    /// Entity spawns (excluding the player).
    pub spawns: Vec<Spawn>,
    /// Player start tile `(tx, ty)`.
    pub player_start: (u16, u16),
}

impl StageData {
    /// Collider solidity at `(tx, ty)`, treating out-of-bounds as `Empty`.
    pub fn solidity(&self, tx: i32, ty: i32) -> TileSolidity {
        match (u16::try_from(tx), u16::try_from(ty)) {
            (Ok(x), Ok(y)) => self.collider.get_tile(x, y).unwrap_or(TileSolidity::Empty),
            _ => TileSolidity::Empty,
        }
    }
}

/// Load built-in stage `stage` (`1..=STAGE_COUNT`).
pub fn load_stage(stage: u8) -> Result<StageData, StageError> {
    let def = stage
        .checked_sub(1)
        .and_then(|i| STAGES.get(usize::from(i)))
        .ok_or(StageError::UnknownStage(stage))?;
    parse_stage(def.name, def.rows)
}

/// Validate and lower an ASCII stage map.
pub fn parse_stage(name: &'static str, rows: &[&str]) -> Result<StageData, StageError> {
    let height = rows.len();
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if width == 0 || height == 0 || width > MAX_STAGE_WIDTH || height > MAX_STAGE_HEIGHT {
        return Err(StageError::InvalidDimensions { width, height });
    }
    let dims_err = || StageError::InvalidDimensions { width, height };
    let w16 = u16::try_from(width).map_err(|_| dims_err())?;
    let h16 = u16::try_from(height).map_err(|_| dims_err())?;

    // Pass 1: validate every byte and count spawns before allocating anything
    // proportional to entity count.
    let mut players = 0usize;
    let mut goals = 0usize;
    let mut spawn_count = 0usize;
    for (ty, row) in rows.iter().enumerate() {
        for (tx, &ch) in row.as_bytes().iter().enumerate() {
            match ch {
                b'.' | b'#' | b'B' | b'-' | b'^' => {}
                b'P' => players += 1,
                b'G' => {
                    goals += 1;
                    spawn_count += 1;
                }
                b'o' | b'S' | b'C' | b'E' => spawn_count += 1,
                _ => return Err(StageError::InvalidChar { ch, tx, ty }),
            }
        }
    }
    if players != 1 {
        return Err(StageError::PlayerStartCount(players));
    }
    if goals != 1 {
        return Err(StageError::GoalCount(goals));
    }
    if spawn_count > MAX_SPAWNS {
        return Err(StageError::TooManySpawns(spawn_count));
    }

    let cell_at = |tx: usize, ty: usize| -> u8 {
        rows.get(ty)
            .and_then(|r| r.as_bytes().get(tx))
            .copied()
            .unwrap_or(b'.')
    };

    let mut collider = TileColliderGrid::new(w16, h16, DEFAULT_TILE_SUBPX)?;
    let mut cells = vec![TileCell::default(); width * height];
    let mut spawns = Vec::with_capacity(spawn_count);
    let mut player_start = (0u16, 0u16);

    for (ty, (row_cells, ty16)) in cells.chunks_exact_mut(width).zip(0u16..).enumerate() {
        for (tx, (cell, tx16)) in row_cells.iter_mut().zip(0u16..).enumerate() {
            let ch = cell_at(tx, ty);
            let (solidity, tile) = match ch {
                b'#' => {
                    let above_ground = ty > 0 && cell_at(tx, ty - 1) == b'#';
                    let id = if above_ground { TILE_DIRT } else { TILE_GRASS };
                    (
                        TileSolidity::Solid,
                        TileCell::tile(id).with_attr(ATTR_SOLID),
                    )
                }
                b'B' => (
                    TileSolidity::Solid,
                    TileCell::tile(TILE_STONE).with_attr(ATTR_SOLID),
                ),
                b'-' => (
                    TileSolidity::OneWayPlatform,
                    TileCell::tile(TILE_PLANK).with_attr(ATTR_ONE_WAY),
                ),
                b'^' => (
                    TileSolidity::Hazard,
                    TileCell::tile(TILE_SPIKES).with_attr(ATTR_HAZARD),
                ),
                _ => (TileSolidity::Empty, TileCell::default()),
            };
            let pit = ty + 1 == height && solidity == TileSolidity::Empty;
            let solidity = if pit { TileSolidity::Hazard } else { solidity };
            collider.set_tile(tx16, ty16, solidity)?;
            *cell = tile;

            let kind = match ch {
                b'o' => Some(SpawnKind::Coin),
                b'S' => Some(SpawnKind::Spring),
                b'C' => Some(SpawnKind::Checkpoint),
                b'E' => Some(SpawnKind::Patrol),
                b'G' => Some(SpawnKind::Goal),
                b'P' => {
                    player_start = (tx16, ty16);
                    None
                }
                _ => None,
            };
            if let Some(kind) = kind {
                spawns.push(Spawn {
                    kind,
                    tx: tx16,
                    ty: ty16,
                });
            }
        }
    }

    Ok(StageData {
        name,
        width: w16,
        height: h16,
        collider,
        cells,
        spawns,
        player_start,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_stages_parse() {
        for stage in 1..=STAGE_COUNT {
            let data = load_stage(stage).expect("stage parses");
            assert_eq!(data.height, 15);
            assert!(data.width >= 90);
            assert_eq!(
                data.spawns
                    .iter()
                    .filter(|s| s.kind == SpawnKind::Goal)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn stage_features_match_design() {
        let s2 = load_stage(2).expect("s2");
        assert!(s2.spawns.iter().any(|s| s.kind == SpawnKind::Spring));
        assert!(s2.collider.tiles().contains(&TileSolidity::OneWayPlatform));
        let s3 = load_stage(3).expect("s3");
        for kind in [SpawnKind::Checkpoint, SpawnKind::Patrol] {
            assert!(s3.spawns.iter().any(|s| s.kind == kind));
        }
        assert!(s3.cells.iter().any(|c| c.tile_id == TILE_SPIKES));
    }

    #[test]
    fn pits_become_bottom_row_hazards() {
        let s1 = load_stage(1).expect("s1");
        assert_eq!(s1.solidity(26, 14), TileSolidity::Hazard);
        assert_eq!(s1.solidity(0, 14), TileSolidity::Solid);
        assert_eq!(s1.solidity(-5, 900), TileSolidity::Empty);
    }

    #[test]
    fn hostile_maps_are_rejected() {
        assert!(matches!(
            parse_stage("x", &[]),
            Err(StageError::InvalidDimensions { .. })
        ));
        assert!(matches!(
            parse_stage("x", &["P.G", "#Z#"]),
            Err(StageError::InvalidChar { ch: b'Z', .. })
        ));
        assert_eq!(
            parse_stage("x", &["..G", "###"]).err(),
            Some(StageError::PlayerStartCount(0))
        );
        assert_eq!(
            parse_stage("x", &["PPG", "###"]).err(),
            Some(StageError::PlayerStartCount(2))
        );
        assert_eq!(
            parse_stage("x", &["P..", "###"]).err(),
            Some(StageError::GoalCount(0))
        );
        let wide = "P".to_string() + &".".repeat(MAX_STAGE_WIDTH) + "G";
        assert!(matches!(
            parse_stage("x", &[wide.as_str()]),
            Err(StageError::InvalidDimensions { .. })
        ));
        let coins = "o".repeat(MAX_SPAWNS + 1);
        assert_eq!(
            parse_stage("x", &["PG", coins.as_str()]).err(),
            Some(StageError::TooManySpawns(MAX_SPAWNS + 2))
        );
        assert_eq!(load_stage(0).err(), Some(StageError::UnknownStage(0)));
        assert_eq!(load_stage(4).err(), Some(StageError::UnknownStage(4)));
    }
}
