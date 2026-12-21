//! # Handcrafted Tactical Dungeon Floors (`play-tactics2d`)
//!
//! Defines three deterministic, completable `24 x 16` tactical dungeon floors:
//!
//! 1. **Floor 1: Torchlit Crypt** — stone corridors, flickering torches, slimes,
//!    a spike trap hazard, a treasure chest, a healing potion, and exit portal.
//! 2. **Floor 2: Flooded Sanctum** — high-cost mud/water tiles (`cost = 4`)
//!    visibly affecting `game-grid-nav` A* routing versus dry stone causeways
//!    (`cost = 1`), plus slimes, sentinel, locked gate + key, and portal.
//! 3. **Floor 3: Obsidian Vault** — locked vault gate + key, patrolling sentinels
//!    that fire bolts, slimes, potions, chest, and the Obsidian Warden boss
//!    guarding the final exit portal.
//!
//! Pure integer / fixed-point module (zero floats).

use game_grid_nav::NavCoord;
use physics2d_kinematic::{TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX};
use tilemap2d::{TileCell, ATTR_HAZARD, ATTR_SOLID, ATTR_TRIGGER, ATTR_WATER};

/// Dungeon grid width in tiles (`24 * 16 px = 384 px` world width).
pub const FLOOR_COLS: u16 = 24;

/// Dungeon grid height in tiles (`16 * 16 px = 256 px` world height).
pub const FLOOR_ROWS: u16 = 16;

/// Total cells per floor (`384`).
pub const FLOOR_CELLS: usize = (FLOOR_COLS as usize) * (FLOOR_ROWS as usize);

/// Logical tile side length in pixels (`16`).
pub const TILE_PX: u16 = 16;

/// Logical tile side length in `Q24.8` subpixels (`4096`).
pub const TILE_SUBPX: i32 = DEFAULT_TILE_SUBPX;

/// Traversal cost for normal dry stone floor (`1`).
pub const COST_FLOOR: u16 = 1;

/// Traversal cost for spike traps (`2` — passable but avoided when safer path exists).
pub const COST_TRAP: u16 = 2;

/// Traversal cost for deep mud / flooded water (`4` — slow wading, A* prefers dry stone).
pub const COST_MUD: u16 = 4;

/// Traversal cost for impassable walls and locked gates (`0`).
pub const COST_WALL: u16 = 0;

/// Tile graphic indices into the procedural `tilemap2d::Tileset`.
pub mod tile_id {
    /// Blank tile (`0`).
    pub const BLANK: u16 = 0;
    /// Deep crypt parallax stone backdrop (`1`).
    pub const BG_CRYPT_STONE: u16 = 1;
    /// Dungeon wall brick (`2`).
    pub const WALL: u16 = 2;
    /// Dry stone floor (`3`).
    pub const FLOOR: u16 = 3;
    /// Flooded mud/water tile (`4`).
    pub const MUD_WATER: u16 = 4;
    /// Spike trap tile (`5`).
    pub const TRAP: u16 = 5;
    /// Locked iron gate (`6`).
    pub const GATE_LOCKED: u16 = 6;
    /// Unlocked open archway (`7`).
    pub const GATE_OPEN: u16 = 7;
    /// Exit portal tile (`8`).
    pub const PORTAL: u16 = 8;
}

/// Logical kind of a floor cell used for movement cost, solidity, and rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellKind {
    /// Impassable dungeon stone wall (`cost = 0`, `Solid`).
    Wall = 0,
    /// Normal dry stone floor (`cost = 1`, `Empty`).
    Floor = 1,
    /// High-cost flooded mud/water (`cost = 4`, `Empty` + `ATTR_WATER`).
    Mud = 2,
    /// Spike hazard trap (`cost = 2`, `Hazard`).
    Trap = 3,
    /// Locked gate (`cost = 0`, `Solid` until unlocked by key).
    LockedGate = 4,
    /// Unlocked gate (`cost = 1`, `Empty`).
    OpenGate = 5,
    /// Floor exit portal (`cost = 1`, `Empty` + `ATTR_TRIGGER`).
    Portal = 6,
}

impl CellKind {
    /// Convert to `NavGrid` integer movement cost.
    pub const fn nav_cost(self) -> u16 {
        match self {
            Self::Wall | Self::LockedGate => COST_WALL,
            Self::Floor | Self::OpenGate | Self::Portal => COST_FLOOR,
            Self::Trap => COST_TRAP,
            Self::Mud => COST_MUD,
        }
    }

    /// Convert to `physics2d-kinematic` tile solidity.
    pub const fn solidity(self) -> TileSolidity {
        match self {
            Self::Wall | Self::LockedGate => TileSolidity::Solid,
            Self::Trap => TileSolidity::Hazard,
            Self::Floor | Self::Mud | Self::OpenGate | Self::Portal => TileSolidity::Empty,
        }
    }

    /// Convert to `tilemap2d::TileCell` with palette bank and collision attributes.
    pub const fn to_tile_cell(self, floor: u8) -> TileCell {
        let bank = match floor {
            2 => 1,
            3 => 2,
            _ => 0,
        };
        match self {
            Self::Wall => TileCell::tile(tile_id::WALL)
                .with_bank(bank)
                .with_attr(ATTR_SOLID),
            Self::Floor => TileCell::tile(tile_id::FLOOR).with_bank(bank),
            Self::Mud => TileCell::tile(tile_id::MUD_WATER)
                .with_bank(bank)
                .with_attr(ATTR_WATER),
            Self::Trap => TileCell::tile(tile_id::TRAP)
                .with_bank(bank)
                .with_attr(ATTR_HAZARD),
            Self::LockedGate => TileCell::tile(tile_id::GATE_LOCKED)
                .with_bank(bank)
                .with_attr(ATTR_SOLID),
            Self::OpenGate => TileCell::tile(tile_id::GATE_OPEN).with_bank(bank),
            Self::Portal => TileCell::tile(tile_id::PORTAL)
                .with_bank(bank)
                .with_attr(ATTR_TRIGGER),
        }
    }

    /// ASCII glyph representing this terrain cell.
    pub const fn ascii_glyph(self) -> char {
        match self {
            Self::Wall => '#',
            Self::Floor => '.',
            Self::Mud => '~',
            Self::Trap => '^',
            Self::LockedGate => '+',
            Self::OpenGate => '/',
            Self::Portal => '>',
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
            2 => Some(Self::Mud),
            3 => Some(Self::Trap),
            4 => Some(Self::LockedGate),
            5 => Some(Self::OpenGate),
            6 => Some(Self::Portal),
            _ => None,
        }
    }
}

/// Entity spawn kind declared by a floor blueprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnKind {
    /// Slime chaser enemy.
    Slime,
    /// Patrolling ranged sentinel archer.
    Sentinel,
    /// Floor 3 Obsidian Warden boss.
    Boss,
    /// Brass dungeon key unlocking `+` gates.
    Key,
    /// Healing potion (`+4` HP).
    Potion,
    /// Treasure chest (`+50` score, `+2` HP).
    Chest,
    /// Animated flickering wall torch.
    Torch,
}

/// Spawn record parsed from a handcrafted dungeon floor map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FloorSpawn {
    /// Kind of entity to spawn.
    pub kind: SpawnKind,
    /// Grid coordinate `(x, y)`.
    pub coord: NavCoord,
}

/// Parsed representation of one tactical dungeon floor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloorLayout {
    /// Floor number (`1..=3`).
    pub floor: u8,
    /// Human-readable floor title.
    pub name: &'static str,
    /// Row-major `24 x 16` terrain grid.
    pub cells: [CellKind; FLOOR_CELLS],
    /// Hero starting grid coordinate.
    pub hero_start: NavCoord,
    /// Exit portal grid coordinate.
    pub portal_coord: NavCoord,
    /// Initial world spawns (enemies, pickups, chests, torches).
    pub spawns: Vec<FloorSpawn>,
}

/// Legend:
/// - `#` Wall
/// - `.` Stone floor
/// - `~` Mud/Water (cost 4)
/// - `^` Spike trap (cost 2, hazard)
/// - `+` Locked gate (solid until key collected)
/// - `>` Exit portal
/// - `@` Hero spawn
/// - `S` Slime
/// - `A` Sentinel archer
/// - `B` Obsidian Warden Boss
/// - `k` Key
/// - `!` Potion
/// - `*` Chest
/// - `T` Torch
const FLOOR_1_MAP: [&str; 16] = [
    "########################",
    "#...T......T......T....#",
    "#..*........###........#",
    "#...........###...S....#",
    "#......S....###........#",
    "#...........###........#",
    "#..###...........###...#",
    "#..###...........###...#",
    "#@..........^.......>.##",
    "#..###...........###...#",
    "#..###...........###...#",
    "#...........###........#",
    "#.....!.....###....*...#",
    "#...T......T###...T....#",
    "#......................#",
    "########################",
];

const FLOOR_2_MAP: [&str; 16] = [
    "########################",
    "#..T.......*......T.#..#",
    "#.......~~~~~~~.....#..#",
    "#..~~~..~~~~~~~..~k.#..#",
    "#..~~~..~~~~~~~..~~~#..#",
    "#..~~~.....S.....~~~#..#",
    "#......~~~~~~~~~....+..#",
    "#@.S...~~~~~~~~~....+.>#",
    "#......~~~~~~~~~....+..#",
    "#..~~~...........~~~#..#",
    "#..~~~..~~~~~~~..~~~#..#",
    "#..~~~..~~~~~~~A.~~~#..#",
    "#.......~~~~~~~.....#..#",
    "#..T.......!......T.#..#",
    "#...................#..#",
    "########################",
];

const FLOOR_3_MAP: [&str; 16] = [
    "########################",
    "#..T.....T....T.#...T..#",
    "#...............#......#",
    "#....###......!.#......#",
    "#....###..A.....#......#",
    "#...............#......#",
    "#..*.....###....#......#",
    "#@....S..###....+..B..>#",
    "#........###....+......#",
    "#..###..........#......#",
    "#..###....A.....#......#",
    "#...............#......#",
    "#........###..*.#......#",
    "#..T..k..###....#T.....#",
    "#...............#......#",
    "########################",
];

/// Return the canonical floor title for floor `1..=3`.
pub const fn floor_name(floor: u8) -> &'static str {
    match floor {
        1 => "Torchlit Crypt",
        2 => "Flooded Sanctum",
        3 => "Obsidian Vault",
        _ => "Unknown Floor",
    }
}

/// Build the parsed [`FloorLayout`] for floor `1`, `2`, or `3`.
pub fn load_floor_layout(floor: u8) -> Option<FloorLayout> {
    let rows = match floor {
        1 => &FLOOR_1_MAP,
        2 => &FLOOR_2_MAP,
        3 => &FLOOR_3_MAP,
        _ => return None,
    };

    let mut cells = [CellKind::Wall; FLOOR_CELLS];
    let mut hero_start = None;
    let mut portal_coord = None;
    let mut spawns = Vec::new();

    for (y, row_str) in rows.iter().enumerate() {
        if row_str.len() != usize::from(FLOOR_COLS) {
            return None;
        }
        for (x, ch) in row_str.chars().enumerate() {
            let coord = NavCoord::new(x as u16, y as u16);
            let idx = y * usize::from(FLOOR_COLS) + x;
            let kind = match ch {
                '#' => CellKind::Wall,
                '.' => CellKind::Floor,
                '~' => CellKind::Mud,
                '^' => CellKind::Trap,
                '+' => CellKind::LockedGate,
                '>' => {
                    portal_coord = Some(coord);
                    CellKind::Portal
                }
                '@' => {
                    hero_start = Some(coord);
                    CellKind::Floor
                }
                'S' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Slime,
                        coord,
                    });
                    CellKind::Floor
                }
                'A' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Sentinel,
                        coord,
                    });
                    CellKind::Floor
                }
                'B' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Boss,
                        coord,
                    });
                    CellKind::Floor
                }
                'k' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Key,
                        coord,
                    });
                    CellKind::Floor
                }
                '!' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Potion,
                        coord,
                    });
                    CellKind::Floor
                }
                '*' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Chest,
                        coord,
                    });
                    CellKind::Floor
                }
                'T' => {
                    spawns.push(FloorSpawn {
                        kind: SpawnKind::Torch,
                        coord,
                    });
                    CellKind::Floor
                }
                _ => return None,
            };
            cells[idx] = kind;
        }
    }

    Some(FloorLayout {
        floor,
        name: floor_name(floor),
        cells,
        hero_start: hero_start?,
        portal_coord: portal_coord?,
        spawns,
    })
}

/// Populate a `physics2d_kinematic::TileColliderGrid` from `cells`.
pub fn sync_collider_from_cells(
    cells: &[CellKind; FLOOR_CELLS],
    grid: &mut TileColliderGrid,
) -> Result<(), physics2d_kinematic::PhysicsError> {
    for (idx, kind) in cells.iter().enumerate() {
        let tx = (idx % usize::from(FLOOR_COLS)) as u16;
        let ty = (idx / usize::from(FLOOR_COLS)) as u16;
        grid.set_tile(tx, ty, kind.solidity())?;
    }
    Ok(())
}

/// Populate a `game_grid_nav::NavGrid` from `cells`.
pub fn sync_nav_from_cells(
    cells: &[CellKind; FLOOR_CELLS],
    nav: &mut game_grid_nav::NavGrid,
) -> Result<(), game_grid_nav::NavError> {
    for (idx, kind) in cells.iter().enumerate() {
        let tx = (idx % usize::from(FLOOR_COLS)) as u16;
        let ty = (idx / usize::from(FLOOR_COLS)) as u16;
        nav.set_cost(NavCoord::new(tx, ty), kind.nav_cost())?;
    }
    Ok(())
}

/// Build the parallax deep-crypt backdrop layer cells (`24 x 16`).
pub fn build_parallax_cells(floor: u8) -> [TileCell; FLOOR_CELLS] {
    let bank = match floor {
        2 => 1,
        3 => 2,
        _ => 0,
    };
    let mut out = [TileCell::tile(tile_id::BG_CRYPT_STONE).with_bank(bank); FLOOR_CELLS];
    for (idx, cell) in out.iter_mut().enumerate() {
        let x = idx % usize::from(FLOOR_COLS);
        let y = idx / usize::from(FLOOR_COLS);
        *cell = TileCell::tile(tile_id::BG_CRYPT_STONE)
            .with_bank(bank)
            .with_flip((x & 1) != 0, (y & 1) != 0);
    }
    out
}
