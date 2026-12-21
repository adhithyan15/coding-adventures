//! # Handcrafted Top-Down Arena Waves (`play-arena2d`)
//!
//! Defines three deterministic, completable `24 x 16` wave arenas
//! (`384 x 256` pixels at `16 px` per tile):
//!
//! 1. **Wave 1: Neon Courtyard** — open cyber-arena with 4 tactical cover
//!    pillars, chaser drones, dasher interceptors, shield cell, and overdrive core.
//! 2. **Wave 2: Pillar Crucible** — dense cover pillars, coolant slow-fields
//!    (`cost = 4`), plasma hazard conduits (`cost = 3`), sniper turrets with
//!    laser telegraphs, chasers, and dashers.
//! 3. **Wave 3: Reactor Core** — symmetrical core chamber with cover pillars,
//!    hazard edges, sniper support, chasers, and the **Core Overlord** wave boss.
//!
//! 100% pure integer / fixed-point module (zero floats).

use game_grid_nav::{NavCoord, NavError, NavGrid};
use physics2d_kinematic::{PhysicsError, TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX};
use tilemap2d::{TileCell, ATTR_HAZARD, ATTR_SOLID, ATTR_WATER};

/// Arena grid width in tiles (`24 * 16 px = 384 px`).
pub const ARENA_COLS: u16 = 24;

/// Arena grid height in tiles (`16 * 16 px = 256 px`).
pub const ARENA_ROWS: u16 = 16;

/// Total cells per arena (`384`).
pub const ARENA_CELLS: usize = (ARENA_COLS as usize) * (ARENA_ROWS as usize);

/// Logical tile side length in pixels (`16`).
pub const TILE_PX: u16 = 16;

/// Logical tile side length in `Q24.8` subpixels (`4096`).
pub const TILE_SUBPX: i32 = DEFAULT_TILE_SUBPX;

/// Traversal cost for normal cyber-arena floor (`1`).
pub const COST_FLOOR: u16 = 1;

/// Traversal cost for plasma hazard conduits (`3` — passable but avoided by A* when detouring).
pub const COST_HAZARD: u16 = 3;

/// Traversal cost for coolant slow-field (`4` — heavy drag, A* steers around).
pub const COST_COOLANT: u16 = 4;

/// Traversal cost for impassable arena walls and pillars (`0`).
pub const COST_WALL: u16 = 0;

/// Tile graphic indices into the procedural `tilemap2d::Tileset`.
pub mod tile_id {
    /// Blank tile (`0`).
    pub const BLANK: u16 = 0;
    /// Deep parallax cyber-grid backdrop (`1`).
    pub const BG_GRID: u16 = 1;
    /// Arena perimeter wall / reinforced pillar (`2`).
    pub const PILLAR: u16 = 2;
    /// Neon courtyard metal floor plate (`3`).
    pub const FLOOR: u16 = 3;
    /// Coolant slow-field pool (`4`).
    pub const COOLANT: u16 = 4;
    /// Plasma hazard conduit (`5`).
    pub const HAZARD: u16 = 5;
}

/// Logical terrain cell kind used for navigation costs, collision, and rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellKind {
    /// Impassable perimeter wall or cover pillar (`cost = 0`, `Solid`).
    Wall = 0,
    /// Standard arena floor plate (`cost = 1`, `Empty`).
    Floor = 1,
    /// Heavy coolant pool slowing movement (`cost = 4`, `Empty` + `ATTR_WATER`).
    Coolant = 2,
    /// Energized hazard conduit dealing contact damage (`cost = 3`, `Hazard`).
    Hazard = 3,
}

impl CellKind {
    /// Convert to `game-grid-nav` integer movement cost.
    pub const fn nav_cost(self) -> u16 {
        match self {
            Self::Wall => COST_WALL,
            Self::Floor => COST_FLOOR,
            Self::Coolant => COST_COOLANT,
            Self::Hazard => COST_HAZARD,
        }
    }

    /// Convert to `physics2d-kinematic` tile solidity.
    pub const fn solidity(self) -> TileSolidity {
        match self {
            Self::Wall => TileSolidity::Solid,
            Self::Hazard => TileSolidity::Hazard,
            Self::Floor | Self::Coolant => TileSolidity::Empty,
        }
    }

    /// Convert to `tilemap2d::TileCell` and `DrawCommand::TileSpan` metadata `(tile_index, bank)`.
    pub const fn to_tile_cell(self, wave: u8) -> TileCell {
        let bank = match wave {
            2 => 1,
            3 => 2,
            _ => 0,
        };
        match self {
            Self::Wall => TileCell::tile(tile_id::PILLAR)
                .with_bank(bank)
                .with_attr(ATTR_SOLID),
            Self::Floor => TileCell::tile(tile_id::FLOOR).with_bank(bank),
            Self::Coolant => TileCell::tile(tile_id::COOLANT)
                .with_bank(bank)
                .with_attr(ATTR_WATER),
            Self::Hazard => TileCell::tile(tile_id::HAZARD)
                .with_bank(bank)
                .with_attr(ATTR_HAZARD),
        }
    }

    /// ASCII glyph representing this terrain cell.
    pub const fn ascii_glyph(self) -> char {
        match self {
            Self::Wall => '#',
            Self::Floor => '.',
            Self::Coolant => '~',
            Self::Hazard => '^',
        }
    }

    /// Encode to compact `u8` for deterministic checkpoint serialization.
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    /// Decode from checkpoint byte with strict validation (`CWE-20`).
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Wall),
            1 => Some(Self::Floor),
            2 => Some(Self::Coolant),
            3 => Some(Self::Hazard),
            _ => None,
        }
    }
}

/// Entity spawn kind declared by an arena wave blueprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnKind {
    /// Fast pursuit chaser drone (`C`).
    Chaser,
    /// Burst-dash interceptor (`D`).
    Dasher,
    /// Long-range laser-telegraph sniper turret (`N`).
    Sniper,
    /// Wave 3 Core Overlord boss (`B`).
    Boss,
    /// Shield restoration cell (`S`).
    ShieldPickup,
    /// Rapid-fire twin-bolt overdrive core (`*`).
    OverdrivePickup,
}

/// Spawn record parsed from a handcrafted wave arena map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaSpawn {
    /// Kind of entity to spawn.
    pub kind: SpawnKind,
    /// Grid coordinate `(x, y)`.
    pub coord: NavCoord,
}

/// Parsed representation of one `24 x 16` wave arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaLayout {
    /// Wave number (`1..=3`).
    pub wave: u8,
    /// Human-readable arena title.
    pub name: &'static str,
    /// Row-major `24 x 16` terrain grid.
    pub cells: [CellKind; ARENA_CELLS],
    /// Player starting grid coordinate.
    pub player_start: NavCoord,
    /// Initial wave spawns (enemies and pickups).
    pub spawns: Vec<ArenaSpawn>,
}

/// Legend:
/// - `#` Wall / Cover Pillar
/// - `.` Arena Floor
/// - `~` Coolant Slow-Field (cost 4)
/// - `^` Plasma Hazard Conduit (cost 3, hazard)
/// - `@` Player Spawn
/// - `C` Chaser Drone
/// - `D` Dasher Interceptor
/// - `N` Sniper Turret (laser telegraph)
/// - `B` Core Overlord Wave Boss
/// - `S` Shield Pickup
/// - `*` Overdrive Pickup
const WAVE_1_MAP: [&str; 16] = [
    "########################",
    "#......................#",
    "#..*................C..#",
    "#......##......##......#",
    "#......##......##......#",
    "#..............C.......#",
    "#......................#",
    "#..@................D..#",
    "#......................#",
    "#..............S.......#",
    "#......##......##......#",
    "#......##......##..C...#",
    "#......................#",
    "#..................D...#",
    "#......................#",
    "########################",
];

const WAVE_2_MAP: [&str; 16] = [
    "########################",
    "#....................N.#",
    "#...##..........##.....#",
    "#...##...~~~~...##...C.#",
    "#........~~~~..........#",
    "#..*.............D.....#",
    "#......##....##........#",
    "#..@...##....##.....N..#",
    "#......##....##........#",
    "#...........S....C.....#",
    "#........^^^^..........#",
    "#...##...^^^^...##.....#",
    "#...##..........##..D..#",
    "#....................C.#",
    "#......................#",
    "########################",
];

const WAVE_3_MAP: [&str; 16] = [
    "########################",
    "#^^..................^^#",
    "#*......##....##......N#",
    "#.......##....##.......#",
    "#......................#",
    "#..##..............##..#",
    "#..##.......C......##..#",
    "#..@...........B.......#",
    "#..##.......S......##..#",
    "#..##..............##..#",
    "#......................#",
    "#.......##....##.......#",
    "#C......##....##......N#",
    "#^^..................^^#",
    "#......................#",
    "########################",
];

/// Return the canonical wave arena title for wave `1..=3`.
pub const fn wave_name(wave: u8) -> &'static str {
    match wave {
        1 => "Neon Courtyard",
        2 => "Pillar Crucible",
        3 => "Reactor Core",
        _ => "Unknown Wave",
    }
}

/// Build the parsed [`ArenaLayout`] for wave `1`, `2`, or `3`.
pub fn load_wave_layout(wave: u8) -> Option<ArenaLayout> {
    let rows = match wave {
        1 => &WAVE_1_MAP,
        2 => &WAVE_2_MAP,
        3 => &WAVE_3_MAP,
        _ => return None,
    };

    let mut cells = [CellKind::Floor; ARENA_CELLS];
    let mut player_start = NavCoord::new(3, 7);
    let mut spawns = Vec::with_capacity(24);

    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let coord = NavCoord::new(x as u16, y as u16);
            let idx = y * usize::from(ARENA_COLS) + x;
            let cell = match ch {
                '#' => CellKind::Wall,
                '~' => CellKind::Coolant,
                '^' => CellKind::Hazard,
                '@' => {
                    player_start = coord;
                    CellKind::Floor
                }
                'C' => {
                    spawns.push(ArenaSpawn {
                        kind: SpawnKind::Chaser,
                        coord,
                    });
                    CellKind::Floor
                }
                'D' => {
                    spawns.push(ArenaSpawn {
                        kind: SpawnKind::Dasher,
                        coord,
                    });
                    CellKind::Floor
                }
                'N' => {
                    spawns.push(ArenaSpawn {
                        kind: SpawnKind::Sniper,
                        coord,
                    });
                    CellKind::Floor
                }
                'B' => {
                    spawns.push(ArenaSpawn {
                        kind: SpawnKind::Boss,
                        coord,
                    });
                    CellKind::Floor
                }
                'S' => {
                    spawns.push(ArenaSpawn {
                        kind: SpawnKind::ShieldPickup,
                        coord,
                    });
                    CellKind::Floor
                }
                '*' => {
                    spawns.push(ArenaSpawn {
                        kind: SpawnKind::OverdrivePickup,
                        coord,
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

    Some(ArenaLayout {
        wave,
        name: wave_name(wave),
        cells,
        player_start,
        spawns,
    })
}

/// Synchronize `game-grid-nav::NavGrid` movement costs from `cells`.
pub fn sync_nav_from_cells(
    cells: &[CellKind; ARENA_CELLS],
    nav: &mut NavGrid,
) -> Result<(), NavError> {
    for (idx, cell) in cells.iter().enumerate() {
        let x = (idx % usize::from(ARENA_COLS)) as u16;
        let y = (idx / usize::from(ARENA_COLS)) as u16;
        nav.set_cost(NavCoord::new(x, y), cell.nav_cost())?;
    }
    Ok(())
}

/// Synchronize `physics2d-kinematic::TileColliderGrid` solidity from `cells`.
pub fn sync_collider_from_cells(
    cells: &[CellKind; ARENA_CELLS],
    collider: &mut TileColliderGrid,
) -> Result<(), PhysicsError> {
    for (idx, cell) in cells.iter().enumerate() {
        let x = (idx % usize::from(ARENA_COLS)) as u16;
        let y = (idx / usize::from(ARENA_COLS)) as u16;
        collider.set_tile(x, y, cell.solidity())?;
    }
    Ok(())
}
