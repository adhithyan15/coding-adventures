//! # Pure Integer 2D Top-Down Tactics Simulation (`play-tactics2d`)
//!
//! Composes all six Phase 3 2D engine bricks with **zero floating-point math**
//! (`100%` integer / `Q24.8` fixed-point), zero `unsafe`, and zero panics:
//!
//! - **`game-grid-nav`**: A* auto-pathing, multi-goal Dijkstra distance fields,
//!   and integer movement costs (`floor = 1`, `trap = 2`, `mud = 4`, `wall/gate = 0`).
//! - **`game-entity-handles`**: ABA-safe generational [`EntityAllocator`], dense
//!   [`SparseSet`] component stores, and deterministic [`TickScheduler`].
//! - **`physics2d-kinematic`**: zero-gravity `step_topdown_body` swept-AABB
//!   wall sliding and hazard contact detection.
//! - **`camera2d-viewport`**: deadzone, lookahead, smooth `Q24.8` tracking,
//!   world-bounds clamping, deterministic trauma screen shake, and parallax scroll.
//! - **`game-anim-tick`**: shared [`AnimBank`] + per-entity [`AnimStateMachine`]
//!   and [`AnimPlayer`] emitting frame-entry [`AnimEvent`] cues and [`AnimBox`] hitboxes.
//! - **`game-replay-checkpoint`**: deterministic SHA-256 state digest &
//!   validated little-endian checkpoint serialization (`T2D1`) for [`CheckpointStore`]
//!   rewind.

use crate::levels::{
    floor_name, load_floor_layout, sync_collider_from_cells, sync_nav_from_cells, CellKind,
    SpawnKind, FLOOR_CELLS, FLOOR_COLS, FLOOR_ROWS, TILE_PX, TILE_SUBPX,
};
use arcade_sfx::{
    AdsrEnvelope, SfxBank, SfxError, SfxPatch, SfxPreset, Waveform, DUTY_25_PERCENT,
    DUTY_50_PERCENT, UNITY_GAIN_Q16,
};
use camera2d_viewport::{
    Camera2D, CameraConfig, CameraError, ParallaxLayer, ViewportRect, WorldBounds, SUBPX_PER_PX,
};
use game_anim_tick::{
    AnimBank, AnimBox, AnimError, AnimEvent, AnimFrame, AnimPlayer, AnimStateMachine,
    AnimStateSpec, ClipId, LoopMode, StateId, TriggerId, NO_EVENT_TAG,
};
use game_entity_handles::{
    EntityAllocator, EntityError, EntityId, SparseSet, TickScheduler, INITIAL_GENERATION,
};
use game_grid_nav::{
    NavAlgorithm, NavCoord, NavError, NavGrid, NavOutcome, NavScratch, Topology,
    UNREACHABLE_DISTANCE,
};
use game_input_frame::{ActionFrame, InputState, PlayerId};
use game_replay_checkpoint::{hash_bytes_sha256, ReplayError};
use physics2d_kinematic::{
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, TileColliderGrid,
};
use std::fmt;

/// Logical software framebuffer width in pixels (`320`).
pub const VIEWPORT_WIDTH_PX: u16 = 320;

/// Logical software framebuffer height in pixels (`180`).
pub const VIEWPORT_HEIGHT_PX: u16 = 180;

/// Hard entity capacity per dungeon floor (`64 <= MAX_ENTITIES`, `CWE-400`).
pub const MAX_WORLD_ENTITIES: usize = 64;

/// Maximum A* / Dijkstra node expansions per query (`2_048 <= MAX_EXPANSIONS`, `CWE-835`).
pub const MAX_NAV_EXPANSIONS: u32 = 2_048;

/// Maximum serialized checkpoint payload size in bytes (`16 KiB`).
pub const MAX_TACTICS_CHECKPOINT_BYTES: usize = 16_384;

/// Checkpoint capture cadence in simulation ticks (`10`).
pub const CHECKPOINT_INTERVAL_TICKS: u64 = 10;

/// Maximum generation bump allowed per slot on checkpoint restore (`CWE-835`).
const MAX_RESTORE_GEN_PER_SLOT: u32 = 4_096;

/// Checkpoint binary magic prefix (`b"T2D1"`).
const CHECKPOINT_MAGIC: [u8; 4] = *b"T2D1";

/// Button slot 0: move Up.
pub const BTN_UP: u8 = 0;
/// Button slot 1: move Down.
pub const BTN_DOWN: u8 = 1;
/// Button slot 2: move Left.
pub const BTN_LEFT: u8 = 2;
/// Button slot 3: move Right.
pub const BTN_RIGHT: u8 = 3;
/// Button slot 4: sword slash Attack.
pub const BTN_ATTACK: u8 = 4;
/// Button slot 5: Interact / use / open.
pub const BTN_INTERACT: u8 = 5;
/// Button slot 6: deterministic SHA-256 Rewind (`U` key).
pub const BTN_REWIND: u8 = 6;
/// Button slot 7: pointer click auto-path guidance (coordinates in `axes[0..2]`).
pub const BTN_CLICK_MOVE: u8 = 7;
/// Button slot 8: Quit session.
pub const BTN_QUIT: u8 = 8;

/// Axis slot 0: click-to-move target tile X + 1 (`0` = none).
pub const AXIS_CLICK_TILE_X: usize = 0;
/// Axis slot 1: click-to-move target tile Y + 1 (`0` = none).
pub const AXIS_CLICK_TILE_Y: usize = 1;

/// Sprite tile IDs used by `AnimFrame::sprite_tile` and `sprite-oam`.
pub mod sprite_tile {
    /// Hero idle / walk frame 0.
    pub const HERO_IDLE_0: u16 = 0;
    /// Hero idle / walk frame 1.
    pub const HERO_IDLE_1: u16 = 1;
    /// Hero sword slash frame.
    pub const HERO_ATTACK: u16 = 2;
    /// Hero hurt frame.
    pub const HERO_HURT: u16 = 3;
    /// Hero victory pose.
    pub const HERO_VICTORY: u16 = 4;
    /// Slime frame 0.
    pub const SLIME_0: u16 = 5;
    /// Slime frame 1.
    pub const SLIME_1: u16 = 6;
    /// Sentinel archer frame 0.
    pub const SENTINEL_0: u16 = 7;
    /// Sentinel archer draw/fire frame.
    pub const SENTINEL_FIRE: u16 = 8;
    /// Obsidian Warden boss frame 0.
    pub const BOSS_0: u16 = 9;
    /// Obsidian Warden boss strike frame.
    pub const BOSS_ATTACK: u16 = 10;
    /// Wall torch frame 0.
    pub const TORCH_0: u16 = 11;
    /// Wall torch frame 1.
    pub const TORCH_1: u16 = 12;
    /// Treasure chest closed.
    pub const CHEST_CLOSED: u16 = 13;
    /// Treasure chest open.
    pub const CHEST_OPEN: u16 = 14;
    /// Brass dungeon key.
    pub const KEY: u16 = 15;
    /// Crimson healing potion.
    pub const POTION: u16 = 16;
    /// Sentinel / boss energy bolt.
    pub const BOLT: u16 = 17;
    /// Sword slash arc FX / combat popup.
    pub const SLASH_FX: u16 = 18;
    /// Exit portal swirl frame 0.
    pub const PORTAL_0: u16 = 19;
    /// Exit portal swirl frame 1.
    pub const PORTAL_1: u16 = 20;
}

/// Animation event tags emitted by `game-anim-tick`.
pub mod anim_event {
    /// Hero footstep cue.
    pub const FOOTSTEP: u16 = 1;
    /// Hero sword slash active hitbox window.
    pub const HERO_SLASH: u16 = 2;
    /// Sentinel projectile release.
    pub const SENTINEL_SHOOT: u16 = 3;
    /// Boss heavy cleave cue.
    pub const BOSS_CLEAVE: u16 = 4;
}

/// State IDs for hero `AnimStateMachine`.
const HERO_ST_IDLE: StateId = 0;
const HERO_ST_WALK: StateId = 1;
const HERO_ST_ATTACK: StateId = 2;
const HERO_ST_HURT: StateId = 3;
const HERO_ST_VICTORY: StateId = 4;

/// State IDs for sentinel `AnimStateMachine`.
const SENTINEL_ST_IDLE: StateId = 0;
const SENTINEL_ST_ATTACK: StateId = 1;

/// State IDs for boss `AnimStateMachine`.
const BOSS_ST_IDLE: StateId = 0;
const BOSS_ST_ATTACK: StateId = 1;
const BOSS_ST_HURT: StateId = 2;

/// State IDs for chest `AnimStateMachine`.
const CHEST_ST_CLOSED: StateId = 0;
const CHEST_ST_OPEN: StateId = 1;

/// Animation trigger IDs.
const TRIG_IDLE: TriggerId = 1;
const TRIG_WALK: TriggerId = 2;
const TRIG_ATTACK: TriggerId = 3;
const TRIG_HURT: TriggerId = 4;
const TRIG_VICTORY: TriggerId = 5;
const TRIG_OPEN: TriggerId = 6;

/// Deterministic system IDs registered in `TickScheduler`.
const SYS_ANIM: u32 = 1;
const SYS_AI_FIELD: u32 = 2;
const SYS_ENEMY_ACT: u32 = 3;
const SYS_BOLTS: u32 = 4;
const SYS_POPUPS: u32 = 5;

/// Overall tactical dungeon session outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GameStatus {
    /// Player is actively exploring/fighting in the dungeon.
    Active = 0,
    /// Player defeated the Obsidian Warden and entered the final portal.
    Victory = 1,
    /// Hero HP reached zero.
    Defeat = 2,
}

impl GameStatus {
    /// Canonical lowercase slug for telemetry reports.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Victory => "victory",
            Self::Defeat => "defeat",
        }
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Active),
            1 => Some(Self::Victory),
            2 => Some(Self::Defeat),
            _ => None,
        }
    }
}

/// Entity archetype stored in `SparseSet<EntityKind>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EntityKind {
    /// Player hero.
    Hero = 0,
    /// Slime chaser enemy.
    Slime = 1,
    /// Ranged sentinel archer enemy.
    Sentinel = 2,
    /// Floor 3 Obsidian Warden boss.
    Boss = 3,
    /// Brass dungeon key.
    Key = 4,
    /// Healing potion.
    Potion = 5,
    /// Treasure chest (closed or opened).
    Chest = 6,
    /// Flickering wall torch prop.
    Torch = 7,
    /// Exit portal marker.
    Portal = 8,
    /// Enemy bolt projectile.
    Bolt = 9,
    /// Ephemeral combat popup indicator.
    Popup = 10,
}

impl EntityKind {
    const fn to_u8(self) -> u8 {
        self as u8
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Hero),
            1 => Some(Self::Slime),
            2 => Some(Self::Sentinel),
            3 => Some(Self::Boss),
            4 => Some(Self::Key),
            5 => Some(Self::Potion),
            6 => Some(Self::Chest),
            7 => Some(Self::Torch),
            8 => Some(Self::Portal),
            9 => Some(Self::Bolt),
            10 => Some(Self::Popup),
            _ => None,
        }
    }

    /// ASCII character used to display this entity on the dungeon board.
    pub const fn ascii_char(self) -> char {
        match self {
            Self::Hero => '@',
            Self::Slime => 's',
            Self::Sentinel => 'a',
            Self::Boss => 'B',
            Self::Key => 'k',
            Self::Potion => '!',
            Self::Chest => '*',
            Self::Torch => 't',
            Self::Portal => '>',
            Self::Bolt => '-',
            Self::Popup => '+',
        }
    }
}

/// Combat statistics stored in `SparseSet<CombatStats>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatStats {
    /// Current hit points.
    pub hp: u16,
    /// Maximum hit points.
    pub max_hp: u16,
    /// Melee/contact attack power.
    pub attack: u16,
    /// Remaining attack/action cooldown ticks.
    pub cooldown: u16,
    /// Remaining invulnerability ticks after taking damage.
    pub invuln: u16,
    /// Facing direction X (`-1`, `0`, or `1`).
    pub facing_x: i8,
    /// Facing direction Y (`-1`, `0`, or `1`).
    pub facing_y: i8,
}

/// Pickup / chest metadata stored in `SparseSet<PickupData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickupData {
    /// Whether this chest or pickup has already been claimed/opened.
    pub opened: bool,
    /// Score value granted on claim.
    pub score_value: u32,
    /// HP restored on claim.
    pub heal_amount: u16,
}

/// Projectile state stored in `SparseSet<BoltData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoltData {
    /// Subpixel velocity X per tick.
    pub vx_subpx: i32,
    /// Subpixel velocity Y per tick.
    pub vy_subpx: i32,
    /// Damage dealt to hero on impact.
    pub damage: u16,
    /// Remaining lifetime in ticks.
    pub ttl: u16,
}

/// Ephemeral combat popup stored in `SparseSet<PopupData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupData {
    /// Popup value (damage/heal/score).
    pub value: u16,
    /// Remaining lifetime in ticks.
    pub ttl: u16,
}

/// Per-entity animation player paired with its finite state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityAnim {
    /// State machine routing triggers and `on_finish_state` auto-transitions.
    pub sm: AnimStateMachine,
    /// Zero-alloc clip playback cursor.
    pub player: AnimPlayer,
}

/// Shared clip IDs inside [`DungeonAnimBank`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipIds {
    /// Hero idle clip.
    pub hero_idle: ClipId,
    /// Hero walk clip.
    pub hero_walk: ClipId,
    /// Hero attack clip (`OnceHold`).
    pub hero_attack: ClipId,
    /// Hero hurt clip (`OnceHold`).
    pub hero_hurt: ClipId,
    /// Hero victory clip.
    pub hero_victory: ClipId,
    /// Slime ping-pong clip.
    pub slime: ClipId,
    /// Sentinel idle clip.
    pub sentinel_idle: ClipId,
    /// Sentinel attack clip (`OnceHold`).
    pub sentinel_attack: ClipId,
    /// Boss idle clip.
    pub boss_idle: ClipId,
    /// Boss attack clip (`OnceHold`).
    pub boss_attack: ClipId,
    /// Boss hurt clip (`OnceHold`).
    pub boss_hurt: ClipId,
    /// Flickering torch clip.
    pub torch: ClipId,
    /// Closed chest clip.
    pub chest_closed: ClipId,
    /// Open chest clip (`OnceHold`).
    pub chest_open: ClipId,
    /// Swirling portal clip.
    pub portal: ClipId,
    /// Key sparkle clip.
    pub key: ClipId,
    /// Potion bob clip.
    pub potion: ClipId,
    /// Energy bolt clip.
    pub bolt: ClipId,
    /// Slash/combat popup clip (`OnceHold`).
    pub popup: ClipId,
}

/// Immutable shared `game-anim-tick::AnimBank` for all dungeon entities.
#[derive(Debug, Clone)]
pub struct DungeonAnimBank {
    /// Underlying bounded clip bank.
    pub bank: AnimBank,
    /// Named clip indices.
    pub clips: ClipIds,
}

impl DungeonAnimBank {
    /// Build and validate the deterministic dungeon animation clip library.
    pub fn build() -> Result<Self, TacticsSimError> {
        let mut bank = AnimBank::with_capacity(32, 64)?;
        let no_box = AnimBox::new(0, 0, 0, 0);
        let slash_box = AnimBox::new(0, 0, 18, 18);
        let boss_box = AnimBox::new(-4, -4, 24, 24);

        let hero_idle = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_0,
                    18,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_1,
                    18,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let hero_walk = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_0,
                    6,
                    0,
                    0,
                    false,
                    false,
                    anim_event::FOOTSTEP,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_1,
                    6,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let hero_attack = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_1,
                    2,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::HERO_ATTACK,
                    6,
                    0,
                    0,
                    false,
                    false,
                    anim_event::HERO_SLASH,
                    slash_box,
                )?,
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_0,
                    4,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let hero_hurt = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::HERO_HURT,
                    8,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_0,
                    4,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let hero_victory = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::HERO_VICTORY,
                    12,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::HERO_IDLE_0,
                    12,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let slime = bank.add_clip(
            LoopMode::PingPong,
            &[
                AnimFrame::new(
                    sprite_tile::SLIME_0,
                    12,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SLIME_1,
                    10,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let sentinel_idle = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::SENTINEL_0,
                16,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let sentinel_attack = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::SENTINEL_0,
                    4,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SENTINEL_FIRE,
                    8,
                    0,
                    0,
                    false,
                    false,
                    anim_event::SENTINEL_SHOOT,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SENTINEL_0,
                    4,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let boss_idle = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    14,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    14,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let boss_attack = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    4,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::BOSS_ATTACK,
                    8,
                    0,
                    0,
                    false,
                    false,
                    anim_event::BOSS_CLEAVE,
                    boss_box,
                )?,
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    4,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let boss_hurt = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::HERO_HURT,
                8,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let torch = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::TORCH_0,
                    8,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::TORCH_1,
                    8,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let chest_closed = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::CHEST_CLOSED,
                20,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let chest_open = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::CHEST_OPEN,
                20,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let portal = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::PORTAL_0,
                    10,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::PORTAL_1,
                    10,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let key = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::KEY,
                    14,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::KEY,
                    14,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let potion = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::POTION,
                    14,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::POTION,
                    14,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let bolt = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::BOLT,
                8,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let popup = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::SLASH_FX,
                16,
                0,
                -2,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        Ok(Self {
            bank,
            clips: ClipIds {
                hero_idle,
                hero_walk,
                hero_attack,
                hero_hurt,
                hero_victory,
                slime,
                sentinel_idle,
                sentinel_attack,
                boss_idle,
                boss_attack,
                boss_hurt,
                torch,
                chest_closed,
                chest_open,
                portal,
                key,
                potion,
                bolt,
                popup,
            },
        })
    }

    fn build_state_machine(
        &self,
        kind: EntityKind,
        initial_state: StateId,
    ) -> Result<AnimStateMachine, TacticsSimError> {
        match kind {
            EntityKind::Hero => {
                let states = [
                    AnimStateSpec::new(self.clips.hero_idle, None),
                    AnimStateSpec::new(self.clips.hero_walk, None),
                    AnimStateSpec::new(self.clips.hero_attack, Some(HERO_ST_IDLE)),
                    AnimStateSpec::new(self.clips.hero_hurt, Some(HERO_ST_IDLE)),
                    AnimStateSpec::new(self.clips.hero_victory, None),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_IDLE,
                    TRIG_WALK,
                    HERO_ST_WALK,
                    self.clips.hero_walk,
                    false,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_WALK,
                    TRIG_IDLE,
                    HERO_ST_IDLE,
                    self.clips.hero_idle,
                    false,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_IDLE,
                    TRIG_ATTACK,
                    HERO_ST_ATTACK,
                    self.clips.hero_attack,
                    true,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_WALK,
                    TRIG_ATTACK,
                    HERO_ST_ATTACK,
                    self.clips.hero_attack,
                    true,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_IDLE,
                    TRIG_HURT,
                    HERO_ST_HURT,
                    self.clips.hero_hurt,
                    true,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_WALK,
                    TRIG_HURT,
                    HERO_ST_HURT,
                    self.clips.hero_hurt,
                    true,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_IDLE,
                    TRIG_VICTORY,
                    HERO_ST_VICTORY,
                    self.clips.hero_victory,
                    false,
                )?;
                sm.add_transition(
                    &self.bank,
                    HERO_ST_WALK,
                    TRIG_VICTORY,
                    HERO_ST_VICTORY,
                    self.clips.hero_victory,
                    false,
                )?;
                Ok(sm)
            }
            EntityKind::Sentinel => {
                let states = [
                    AnimStateSpec::new(self.clips.sentinel_idle, None),
                    AnimStateSpec::new(self.clips.sentinel_attack, Some(SENTINEL_ST_IDLE)),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    SENTINEL_ST_IDLE,
                    TRIG_ATTACK,
                    SENTINEL_ST_ATTACK,
                    self.clips.sentinel_attack,
                    true,
                )?;
                Ok(sm)
            }
            EntityKind::Boss => {
                let states = [
                    AnimStateSpec::new(self.clips.boss_idle, None),
                    AnimStateSpec::new(self.clips.boss_attack, Some(BOSS_ST_IDLE)),
                    AnimStateSpec::new(self.clips.boss_hurt, Some(BOSS_ST_IDLE)),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    BOSS_ST_IDLE,
                    TRIG_ATTACK,
                    BOSS_ST_ATTACK,
                    self.clips.boss_attack,
                    true,
                )?;
                sm.add_transition(
                    &self.bank,
                    BOSS_ST_IDLE,
                    TRIG_HURT,
                    BOSS_ST_HURT,
                    self.clips.boss_hurt,
                    true,
                )?;
                Ok(sm)
            }
            EntityKind::Chest => {
                let states = [
                    AnimStateSpec::new(self.clips.chest_closed, None),
                    AnimStateSpec::new(self.clips.chest_open, None),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    CHEST_ST_CLOSED,
                    TRIG_OPEN,
                    CHEST_ST_OPEN,
                    self.clips.chest_open,
                    false,
                )?;
                Ok(sm)
            }
            EntityKind::Slime => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.slime, None)],
                0,
            )?),
            EntityKind::Torch => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.torch, None)],
                0,
            )?),
            EntityKind::Portal => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.portal, None)],
                0,
            )?),
            EntityKind::Key => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.key, None)],
                0,
            )?),
            EntityKind::Potion => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.potion, None)],
                0,
            )?),
            EntityKind::Bolt => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.bolt, None)],
                0,
            )?),
            EntityKind::Popup => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.popup, None)],
                0,
            )?),
        }
    }

    fn spawn_anim(&self, kind: EntityKind) -> Result<EntityAnim, TacticsSimError> {
        let sm = self.build_state_machine(kind, 0)?;
        let player = sm.sync_player(&self.bank)?;
        Ok(EntityAnim { sm, player })
    }
}

/// Typed errors raised by the tactics simulation or checkpoint codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TacticsSimError {
    /// Invalid dungeon floor number (`1..=3`).
    InvalidFloor(u8),
    /// `game-entity-handles` error.
    Entity(EntityError),
    /// `game-grid-nav` error.
    Nav(NavError),
    /// `physics2d-kinematic` error.
    Physics(PhysicsError),
    /// `camera2d-viewport` error.
    Camera(CameraError),
    /// `game-anim-tick` error.
    Anim(AnimError),
    /// `game-replay-checkpoint` error.
    Replay(ReplayError),
    /// `arcade-sfx` error.
    Sfx(SfxError),
    /// Checkpoint payload is truncated, malformed, or out of domain bounds (`CWE-20` / `CWE-345`).
    CorruptCheckpoint(&'static str),
    /// Caller checkpoint buffer is too small.
    CheckpointBufferTooSmall,
}

impl fmt::Display for TacticsSimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFloor(fl) => write!(f, "invalid floor {fl} (expected 1..=3)"),
            Self::Entity(e) => write!(f, "entity error: {e}"),
            Self::Nav(e) => write!(f, "nav error: {e}"),
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Camera(e) => write!(f, "camera error: {e}"),
            Self::Anim(e) => write!(f, "anim error: {e}"),
            Self::Replay(e) => write!(f, "replay/checkpoint error: {e}"),
            Self::Sfx(e) => write!(f, "sfx error: {e}"),
            Self::CorruptCheckpoint(msg) => write!(f, "corrupt checkpoint: {msg}"),
            Self::CheckpointBufferTooSmall => write!(f, "checkpoint buffer too small"),
        }
    }
}

impl std::error::Error for TacticsSimError {}

impl From<EntityError> for TacticsSimError {
    fn from(v: EntityError) -> Self {
        Self::Entity(v)
    }
}
impl From<NavError> for TacticsSimError {
    fn from(v: NavError) -> Self {
        Self::Nav(v)
    }
}
impl From<PhysicsError> for TacticsSimError {
    fn from(v: PhysicsError) -> Self {
        Self::Physics(v)
    }
}
impl From<CameraError> for TacticsSimError {
    fn from(v: CameraError) -> Self {
        Self::Camera(v)
    }
}
impl From<AnimError> for TacticsSimError {
    fn from(v: AnimError) -> Self {
        Self::Anim(v)
    }
}
impl From<ReplayError> for TacticsSimError {
    fn from(v: ReplayError) -> Self {
        Self::Replay(v)
    }
}
impl From<SfxError> for TacticsSimError {
    fn from(v: SfxError) -> Self {
        Self::Sfx(v)
    }
}

/// Pure integer deterministic world state of `play-tactics2d`.
#[derive(Debug, Clone)]
pub struct TacticsWorld {
    /// Active floor (`1..=3`).
    pub floor: u8,
    /// Current floor terrain grid (`24 x 16`).
    pub cells: [CellKind; FLOOR_CELLS],
    /// Weighted `game-grid-nav` navigation grid.
    pub nav: NavGrid,
    /// Reusable zero-alloc `NavScratch`.
    pub nav_scratch: NavScratch,
    /// Precomputed Dijkstra distance field from hero (`FLOOR_CELLS`).
    pub distance_field: Vec<u64>,
    /// `physics2d-kinematic` tile collider grid.
    pub collider: TileColliderGrid,
    /// `camera2d-viewport` camera state (`Q24.8` fixed-point).
    pub camera: Camera2D,
    /// Parallax backdrop specification (`1/2` scroll ratio).
    pub parallax: ParallaxLayer,
    /// ABA-safe generational entity allocator.
    pub entities: EntityAllocator,
    /// Entity archetype sparse set.
    pub kinds: SparseSet<EntityKind>,
    /// Kinematic AABB bodies sparse set.
    pub bodies: SparseSet<KinematicBody2D>,
    /// Combat stats sparse set.
    pub combat: SparseSet<CombatStats>,
    /// Animation state machine + player sparse set.
    pub anims: SparseSet<EntityAnim>,
    /// Pickup / chest metadata sparse set.
    pub pickups: SparseSet<PickupData>,
    /// Bolt projectile data sparse set.
    pub bolts: SparseSet<BoltData>,
    /// Combat popup data sparse set.
    pub popups: SparseSet<PopupData>,
    /// Deterministic system scheduler.
    pub scheduler: TickScheduler,
    /// Hero entity handle.
    pub hero_id: EntityId,
    /// Portal entity handle.
    pub portal_id: EntityId,
    /// Current simulation tick counter (rolls back on Rewind).
    pub sim_tick: u64,
    /// Deterministic SplitMix64 PRNG state.
    pub rng_state: u64,
    /// Hero keys held on current floor.
    pub keys: u16,
    /// Cumulative dungeon score.
    pub score: u32,
    /// Enemies defeated across run.
    pub enemies_defeated: u32,
    /// Whether the Floor 3 boss has been defeated.
    pub boss_defeated: bool,
    /// Active click/A* auto-path coordinates (`start..goal`).
    pub auto_path: Vec<NavCoord>,
    /// Current index in `auto_path`.
    pub auto_path_cursor: usize,
    /// Current session outcome.
    pub status: GameStatus,
    /// Previous frame button mask for edge-triggered actions.
    pub prev_buttons: u64,
}

impl TacticsWorld {
    /// Construct and initialize a new [`TacticsWorld`] on `floor` (`1..=3`) with `seed`.
    pub fn new(floor: u8, seed: u64, bank: &DungeonAnimBank) -> Result<Self, TacticsSimError> {
        let layout = load_floor_layout(floor).ok_or(TacticsSimError::InvalidFloor(floor))?;
        let nav = NavGrid::new(FLOOR_COLS, FLOOR_ROWS, 1)?;
        let nav_scratch = NavScratch::for_grid(FLOOR_COLS, FLOOR_ROWS)?;
        let distance_field = vec![UNREACHABLE_DISTANCE; FLOOR_CELLS];
        let collider = TileColliderGrid::new(FLOOR_COLS, FLOOR_ROWS, TILE_SUBPX)?;

        let viewport = ViewportRect::new(VIEWPORT_WIDTH_PX, VIEWPORT_HEIGHT_PX)?;
        let bounds = WorldBounds::from_pixels(
            0,
            0,
            i32::from(FLOOR_COLS) * i32::from(TILE_PX),
            i32::from(FLOOR_ROWS) * i32::from(TILE_PX),
        )?;
        let cam_cfg = CameraConfig::new(
            viewport,
            bounds,
            32 * SUBPX_PER_PX,
            24 * SUBPX_PER_PX,
            8 * SUBPX_PER_PX,
            8 * SUBPX_PER_PX,
            1,
            4,
            4,
            4096,
        )?;
        let camera = Camera2D::new(cam_cfg, seed)?;
        let parallax = ParallaxLayer::new(
            1,
            2,
            1,
            2,
            u32::from(FLOOR_COLS) * u32::from(TILE_PX),
            u32::from(FLOOR_ROWS) * u32::from(TILE_PX),
        )?;

        let mut scheduler = TickScheduler::with_capacity(16)?;
        scheduler.register_system(SYS_ANIM, 0, 0, 1, 0)?;
        scheduler.register_system(SYS_AI_FIELD, 1, 0, 4, 0)?;
        scheduler.register_system(SYS_ENEMY_ACT, 1, 1, 1, 0)?;
        scheduler.register_system(SYS_BOLTS, 2, 0, 1, 0)?;
        scheduler.register_system(SYS_POPUPS, 3, 0, 1, 0)?;

        let mut world = Self {
            floor,
            cells: layout.cells,
            nav,
            nav_scratch,
            distance_field,
            collider,
            camera,
            parallax,
            entities: EntityAllocator::new(MAX_WORLD_ENTITIES)?,
            kinds: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            bodies: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            combat: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            anims: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            pickups: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            bolts: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            popups: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            scheduler,
            hero_id: EntityId::new(0, INITIAL_GENERATION)?,
            portal_id: EntityId::new(0, INITIAL_GENERATION)?,
            sim_tick: 0,
            rng_state: seed ^ 0x9E37_79B9_7F4A_7C15,
            keys: 0,
            score: 0,
            enemies_defeated: 0,
            boss_defeated: false,
            auto_path: Vec::with_capacity(FLOOR_CELLS),
            auto_path_cursor: 0,
            status: GameStatus::Active,
            prev_buttons: 0,
        };

        world.populate_floor(&layout, bank, None)?;
        Ok(world)
    }

    fn populate_floor(
        &mut self,
        layout: &crate::levels::FloorLayout,
        bank: &DungeonAnimBank,
        carry_hero: Option<(u16, u16, u32)>,
    ) -> Result<(), TacticsSimError> {
        self.floor = layout.floor;
        self.cells = layout.cells;
        sync_nav_from_cells(&self.cells, &mut self.nav)?;
        sync_collider_from_cells(&self.cells, &mut self.collider)?;

        self.entities.clear_reset();
        self.kinds.clear();
        self.bodies.clear();
        self.combat.clear();
        self.anims.clear();
        self.pickups.clear();
        self.bolts.clear();
        self.popups.clear();
        self.keys = 0;
        self.boss_defeated = false;
        self.auto_path.clear();
        self.auto_path_cursor = 0;

        let (hp, max_hp, score) = carry_hero.unwrap_or((10, 10, 0));
        self.score = score;

        let hero_x = i32::from(layout.hero_start.x) * TILE_SUBPX + 2 * SUBPX_PER_PX;
        let hero_y = i32::from(layout.hero_start.y) * TILE_SUBPX + 2 * SUBPX_PER_PX;
        let hero_id = self.entities.spawn()?;
        self.kinds
            .insert_alive(&self.entities, hero_id, EntityKind::Hero)?;
        self.bodies.insert_alive(
            &self.entities,
            hero_id,
            KinematicBody2D::new(hero_x, hero_y, 12 * SUBPX_PER_PX, 12 * SUBPX_PER_PX)?,
        )?;
        self.combat.insert_alive(
            &self.entities,
            hero_id,
            CombatStats {
                hp,
                max_hp,
                attack: 2,
                cooldown: 0,
                invuln: 0,
                facing_x: 1,
                facing_y: 0,
            },
        )?;
        self.anims
            .insert_alive(&self.entities, hero_id, bank.spawn_anim(EntityKind::Hero)?)?;
        self.hero_id = hero_id;

        let portal_x = i32::from(layout.portal_coord.x) * TILE_SUBPX;
        let portal_y = i32::from(layout.portal_coord.y) * TILE_SUBPX;
        let portal_id = self.entities.spawn()?;
        self.kinds
            .insert_alive(&self.entities, portal_id, EntityKind::Portal)?;
        self.bodies.insert_alive(
            &self.entities,
            portal_id,
            KinematicBody2D::new(portal_x, portal_y, TILE_SUBPX, TILE_SUBPX)?,
        )?;
        self.anims.insert_alive(
            &self.entities,
            portal_id,
            bank.spawn_anim(EntityKind::Portal)?,
        )?;
        self.portal_id = portal_id;

        for spawn in &layout.spawns {
            self.spawn_floor_entity(*spawn, bank)?;
        }

        self.camera
            .snap_to_target(hero_x + 6 * SUBPX_PER_PX, hero_y + 6 * SUBPX_PER_PX);
        let _ = self.nav.compute_distance_field_into(
            &[layout.hero_start],
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut self.nav_scratch,
            &mut self.distance_field,
        )?;

        Ok(())
    }

    fn spawn_floor_entity(
        &mut self,
        spawn: crate::levels::FloorSpawn,
        bank: &DungeonAnimBank,
    ) -> Result<EntityId, TacticsSimError> {
        let id = self.entities.spawn()?;
        let base_x = i32::from(spawn.coord.x) * TILE_SUBPX;
        let base_y = i32::from(spawn.coord.y) * TILE_SUBPX;
        let kind = match spawn.kind {
            SpawnKind::Slime => EntityKind::Slime,
            SpawnKind::Sentinel => EntityKind::Sentinel,
            SpawnKind::Boss => EntityKind::Boss,
            SpawnKind::Key => EntityKind::Key,
            SpawnKind::Potion => EntityKind::Potion,
            SpawnKind::Chest => EntityKind::Chest,
            SpawnKind::Torch => EntityKind::Torch,
        };
        self.kinds.insert_alive(&self.entities, id, kind)?;
        self.anims
            .insert_alive(&self.entities, id, bank.spawn_anim(kind)?)?;

        match spawn.kind {
            SpawnKind::Slime => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(
                        base_x + 2 * SUBPX_PER_PX,
                        base_y + 2 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                    )?,
                )?;
                self.combat.insert_alive(
                    &self.entities,
                    id,
                    CombatStats {
                        hp: 3,
                        max_hp: 3,
                        attack: 1,
                        cooldown: 0,
                        invuln: 0,
                        facing_x: -1,
                        facing_y: 0,
                    },
                )?;
            }
            SpawnKind::Sentinel => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(
                        base_x + 2 * SUBPX_PER_PX,
                        base_y + 2 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                    )?,
                )?;
                self.combat.insert_alive(
                    &self.entities,
                    id,
                    CombatStats {
                        hp: 4,
                        max_hp: 4,
                        attack: 1,
                        cooldown: 24,
                        invuln: 0,
                        facing_x: -1,
                        facing_y: 0,
                    },
                )?;
            }
            SpawnKind::Boss => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(
                        base_x + SUBPX_PER_PX,
                        base_y + SUBPX_PER_PX,
                        14 * SUBPX_PER_PX,
                        14 * SUBPX_PER_PX,
                    )?,
                )?;
                self.combat.insert_alive(
                    &self.entities,
                    id,
                    CombatStats {
                        hp: 10,
                        max_hp: 10,
                        attack: 2,
                        cooldown: 20,
                        invuln: 0,
                        facing_x: -1,
                        facing_y: 0,
                    },
                )?;
            }
            SpawnKind::Key => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(
                        base_x + 2 * SUBPX_PER_PX,
                        base_y + 2 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                    )?,
                )?;
                self.pickups.insert_alive(
                    &self.entities,
                    id,
                    PickupData {
                        opened: false,
                        score_value: 75,
                        heal_amount: 0,
                    },
                )?;
            }
            SpawnKind::Potion => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(
                        base_x + 2 * SUBPX_PER_PX,
                        base_y + 2 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                        12 * SUBPX_PER_PX,
                    )?,
                )?;
                self.pickups.insert_alive(
                    &self.entities,
                    id,
                    PickupData {
                        opened: false,
                        score_value: 25,
                        heal_amount: 4,
                    },
                )?;
            }
            SpawnKind::Chest => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(base_x, base_y, TILE_SUBPX, TILE_SUBPX)?,
                )?;
                self.pickups.insert_alive(
                    &self.entities,
                    id,
                    PickupData {
                        opened: false,
                        score_value: 50,
                        heal_amount: 2,
                    },
                )?;
            }
            SpawnKind::Torch => {
                self.bodies.insert_alive(
                    &self.entities,
                    id,
                    KinematicBody2D::new(base_x, base_y, TILE_SUBPX, TILE_SUBPX)?,
                )?;
            }
        }
        Ok(id)
    }

    /// Return the hero's current tile coordinate `(tx, ty)` clamped inside grid bounds.
    pub fn hero_tile(&self) -> NavCoord {
        if let Some(body) = self.bodies.get(self.hero_id) {
            body_center_tile(body)
        } else {
            NavCoord::new(1, 1)
        }
    }

    /// Return `(hp, max_hp)` of the hero.
    pub fn hero_hp(&self) -> (u16, u16) {
        if let Some(c) = self.combat.get(self.hero_id) {
            (c.hp, c.max_hp)
        } else {
            (0, 10)
        }
    }

    /// Compute the A* path from hero's current tile to `goal` using `game-grid-nav`.
    pub fn compute_auto_path(&mut self, goal: NavCoord) -> Result<bool, TacticsSimError> {
        let start = self.hero_tile();
        if !self.nav.in_bounds(goal) || !self.nav.is_passable(goal)? {
            return Ok(false);
        }
        let mut buf = vec![NavCoord::new(0, 0); FLOOR_CELLS];
        let outcome = self.nav.find_path_into(
            start,
            goal,
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut self.nav_scratch,
            &mut buf,
        )?;
        match outcome {
            NavOutcome::Found { path_len, .. } => {
                self.auto_path.clear();
                self.auto_path.extend_from_slice(&buf[..path_len]);
                self.auto_path_cursor = usize::from(path_len > 1);
                Ok(true)
            }
            NavOutcome::Unreachable { .. } | NavOutcome::ExpansionLimitReached { .. } => Ok(false),
        }
    }

    /// Advance the tactical dungeon simulation by one fixed simulation tick.
    pub fn step_tick(
        &mut self,
        action: &ActionFrame,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        if self.status != GameStatus::Active {
            self.prev_buttons = action.held_buttons;
            return Ok(());
        }

        self.sim_tick = self.sim_tick.saturating_add(1);
        let rising = action.held_buttons & !self.prev_buttons;

        // 1. Handle optional click-to-move A* guidance in `axes[0..2]`.
        if (rising & (1_u64 << BTN_CLICK_MOVE)) != 0 {
            let ax_x = action.axes[AXIS_CLICK_TILE_X];
            let ax_y = action.axes[AXIS_CLICK_TILE_Y];
            if ax_x > 0 && ax_y > 0 {
                let gx = (ax_x - 1) as u16;
                let gy = (ax_y - 1) as u16;
                if gx < FLOOR_COLS && gy < FLOOR_ROWS {
                    let _ = self.compute_auto_path(NavCoord::new(gx, gy))?;
                }
            }
        }

        // 2. Hero directional input (manual input cancels click auto-path).
        let mut move_x: i8 = 0;
        let mut move_y: i8 = 0;
        if (action.held_buttons & (1_u64 << BTN_LEFT)) != 0 {
            move_x -= 1;
        }
        if (action.held_buttons & (1_u64 << BTN_RIGHT)) != 0 {
            move_x += 1;
        }
        if (action.held_buttons & (1_u64 << BTN_UP)) != 0 {
            move_y -= 1;
        }
        if (action.held_buttons & (1_u64 << BTN_DOWN)) != 0 {
            move_y += 1;
        }
        if move_x != 0 || move_y != 0 {
            self.auto_path.clear();
            self.auto_path_cursor = 0;
        } else if self.auto_path_cursor < self.auto_path.len() {
            let target_tile = self.auto_path[self.auto_path_cursor];
            if let Some(hero_body) = self.bodies.get(self.hero_id) {
                let (dx, dy, arrived) = steer_toward_tile(hero_body, target_tile);
                if arrived {
                    self.auto_path_cursor += 1;
                    if self.auto_path_cursor < self.auto_path.len() {
                        let next_t = self.auto_path[self.auto_path_cursor];
                        let (ndx, ndy, _) = steer_toward_tile(hero_body, next_t);
                        move_x = ndx;
                        move_y = ndy;
                    }
                } else {
                    move_x = dx;
                    move_y = dy;
                }
            }
        }

        // 3. Update hero facing & movement via `physics2d-kinematic::step_topdown_body`.
        let hero_tile_before = self.hero_tile();
        let on_mud = self.cell_at(hero_tile_before) == Some(CellKind::Mud);
        let hero_speed = if on_mud { 256 } else { 512 };
        let hero_phys_cfg = KinematicConfig {
            gravity_subpx: 0,
            max_fall_speed_subpx: 0,
            max_move_speed_subpx: hero_speed,
            accel_ground_subpx: 256,
            accel_air_subpx: 256,
            friction_ground_subpx: 256,
            jump_speed_subpx: 0,
            jump_cut_num: 1,
            jump_cut_den: 2,
            coyote_window_ticks: 0,
            jump_buffer_window_ticks: 0,
            wall_slide_max_fall_subpx: 0,
            max_substeps: 8,
            clamp_to_world: true,
        };

        let mut hero_contacts = physics2d_kinematic::StepContacts::default();
        if let Some(hero_body) = self.bodies.get_mut(self.hero_id) {
            hero_contacts = self.collider.step_topdown_body(
                hero_body,
                &hero_phys_cfg,
                KinematicInput {
                    move_x,
                    move_y,
                    jump_pressed: false,
                    jump_held: false,
                    drop_through: false,
                },
            )?;
        }

        if let Some(hc) = self.combat.get_mut(self.hero_id) {
            hc.cooldown = hc.cooldown.saturating_sub(1);
            hc.invuln = hc.invuln.saturating_sub(1);
            if move_x != 0 || move_y != 0 {
                hc.facing_x = move_x;
                hc.facing_y = move_y;
            }
        }

        // Spike trap hazard check from `physics2d-kinematic` StepContacts!
        if hero_contacts.touching_hazard {
            self.damage_hero(1, sfx, bank)?;
        }

        // 4. Hero Attack trigger + animation state transitions.
        let want_attack = (action.held_buttons & (1_u64 << BTN_ATTACK)) != 0;
        let can_attack = self
            .combat
            .get(self.hero_id)
            .map(|c| c.cooldown == 0)
            .unwrap_or(false);
        if want_attack && can_attack {
            if let Some(hc) = self.combat.get_mut(self.hero_id) {
                hc.cooldown = 14;
            }
            if let Some(anim) = self.anims.get_mut(self.hero_id) {
                let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_ATTACK)?;
            }
            trigger_sfx_custom(sfx, sfx_sword_slash())?;
        } else if let Some(anim) = self.anims.get_mut(self.hero_id) {
            let trig = if move_x != 0 || move_y != 0 {
                TRIG_WALK
            } else {
                TRIG_IDLE
            };
            let _ = anim.sm.trigger(&mut anim.player, &bank.bank, trig)?;
        }

        // 5. Plan and run deterministic systems via `TickScheduler`.
        let mut due_ids = [0_u32; 8];
        let due_count = self.scheduler.plan_tick(self.sim_tick, &mut due_ids)?;
        for &sys_id in due_ids.iter().take(due_count) {
            match sys_id {
                SYS_ANIM => self.run_anim_system(bank, sfx)?,
                SYS_AI_FIELD => self.recompute_hero_distance_field()?,
                SYS_ENEMY_ACT => self.run_enemy_system(bank, sfx)?,
                SYS_BOLTS => self.run_bolt_system(bank, sfx)?,
                SYS_POPUPS => self.run_popup_system()?,
                _ => {}
            }
        }

        // 6. Pickups, chests, locked gates, and portal transitions.
        let want_interact = (rising & (1_u64 << BTN_INTERACT)) != 0;
        self.process_pickups_and_portal(want_interact, bank, sfx)?;

        // 7. Update `camera2d-viewport` tracking hero with lookahead + trauma shake.
        if let Some(hero_body) = self.bodies.get(self.hero_id) {
            let (fx, fy) = self
                .combat
                .get(self.hero_id)
                .map(|c| (c.facing_x, c.facing_y))
                .unwrap_or((1, 0));
            let target_x = hero_body.x + hero_body.w / 2;
            let target_y = hero_body.y + hero_body.h / 2;
            self.camera.step(target_x, target_y, fx, fy);
        }

        // 8. Prune despawned components cleanly across all `SparseSet`s.
        self.prune_all_sparse_sets();
        self.prev_buttons = action.held_buttons;
        Ok(())
    }

    fn run_anim_system(
        &mut self,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let mut events_buf = [AnimEvent {
            clip_id: 0,
            frame_index: 0,
            event_tag: 0,
            tick_offset: 0,
        }; 16];

        let mut pending_hero_slash = false;
        let mut pending_sentinel_shoots: Vec<EntityId> = Vec::new();
        let mut pending_boss_cleave: Option<EntityId> = None;

        for (id, anim) in self.anims.iter_mut() {
            let summary = anim.sm.step_with_auto_transition(
                &mut anim.player,
                &bank.bank,
                1,
                &mut events_buf,
            )?;
            for ev in events_buf.iter().take(summary.events_emitted) {
                match ev.event_tag {
                    anim_event::HERO_SLASH if *id == self.hero_id => {
                        pending_hero_slash = true;
                    }
                    anim_event::SENTINEL_SHOOT => {
                        pending_sentinel_shoots.push(*id);
                    }
                    anim_event::BOSS_CLEAVE => {
                        pending_boss_cleave = Some(*id);
                    }
                    _ => {}
                }
            }
        }

        if pending_hero_slash {
            self.resolve_hero_slash(bank, sfx)?;
        }
        for sentinel_id in pending_sentinel_shoots {
            self.spawn_sentinel_bolt(sentinel_id, bank, sfx)?;
        }
        if let Some(boss_id) = pending_boss_cleave {
            self.resolve_boss_cleave(boss_id, bank, sfx)?;
        }
        Ok(())
    }

    fn resolve_hero_slash(
        &mut self,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let Some(hero_body) = self.bodies.get(self.hero_id).copied() else {
            return Ok(());
        };
        let Some(hero_combat) = self.combat.get(self.hero_id).copied() else {
            return Ok(());
        };
        let frame = self
            .anims
            .get(self.hero_id)
            .map(|a| a.player.current_frame(&bank.bank))
            .transpose()?;
        let reach_w = frame
            .map(|f| i32::from(f.hitbox.w.max(26)) * SUBPX_PER_PX)
            .unwrap_or(26 * SUBPX_PER_PX);
        let reach_h = frame
            .map(|f| i32::from(f.hitbox.h.max(26)) * SUBPX_PER_PX)
            .unwrap_or(26 * SUBPX_PER_PX);

        let cx = hero_body.x + hero_body.w / 2 + i32::from(hero_combat.facing_x) * 6 * SUBPX_PER_PX;
        let cy = hero_body.y + hero_body.h / 2 + i32::from(hero_combat.facing_y) * 6 * SUBPX_PER_PX;
        let atk_x = cx - reach_w / 2;
        let atk_y = cy - reach_h / 2;

        let mut hit_targets: Vec<(EntityId, EntityKind)> = Vec::new();
        for &(eid, kind) in self.kinds.iter() {
            if !matches!(
                kind,
                EntityKind::Slime | EntityKind::Sentinel | EntityKind::Boss | EntityKind::Chest
            ) {
                continue;
            }
            if let Some(eb) = self.bodies.get(eid) {
                if aabb_intersects([atk_x, atk_y, reach_w, reach_h], [eb.x, eb.y, eb.w, eb.h]) {
                    hit_targets.push((eid, kind));
                }
            }
        }

        for (eid, kind) in hit_targets {
            if kind == EntityKind::Chest {
                self.open_chest(eid, bank, sfx)?;
                continue;
            }
            let mut defeated = false;
            let mut popup_pos = None;
            if let Some(ec) = self.combat.get_mut(eid) {
                ec.hp = ec.hp.saturating_sub(hero_combat.attack);
                defeated = ec.hp == 0;
            }
            if let Some(eb) = self.bodies.get(eid) {
                popup_pos = Some((eb.x, eb.y));
            }
            if kind == EntityKind::Boss && !defeated {
                if let Some(anim) = self.anims.get_mut(eid) {
                    let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_HURT)?;
                }
            }
            self.camera.add_trauma(18_000);
            trigger_sfx_custom(sfx, sfx_hit_enemy())?;
            if let Some((px, py)) = popup_pos {
                self.spawn_popup(px, py, hero_combat.attack, bank)?;
            }
            if defeated {
                let pts = match kind {
                    EntityKind::Slime => 100,
                    EntityKind::Sentinel => 200,
                    EntityKind::Boss => {
                        self.boss_defeated = true;
                        self.camera.add_trauma(32_000);
                        500
                    }
                    _ => 50,
                };
                self.score = self.score.saturating_add(pts);
                self.enemies_defeated = self.enemies_defeated.saturating_add(1);
                let _ = self.entities.despawn(eid);
            }
        }
        Ok(())
    }

    fn recompute_hero_distance_field(&mut self) -> Result<(), TacticsSimError> {
        let hero_t = self.hero_tile();
        if self.nav.is_passable(hero_t)? {
            let _ = self.nav.compute_distance_field_into(
                &[hero_t],
                Topology::Cardinal4,
                MAX_NAV_EXPANSIONS,
                &mut self.nav_scratch,
                &mut self.distance_field,
            )?;
        }
        Ok(())
    }

    fn run_enemy_system(
        &mut self,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let Some(hero_body) = self.bodies.get(self.hero_id).copied() else {
            return Ok(());
        };
        let hero_tile = body_center_tile(&hero_body);

        let enemy_ids: Vec<(EntityId, EntityKind)> = self
            .kinds
            .iter()
            .filter_map(|&(id, k)| {
                if matches!(
                    k,
                    EntityKind::Slime | EntityKind::Sentinel | EntityKind::Boss
                ) {
                    Some((id, k))
                } else {
                    None
                }
            })
            .collect();

        let enemy_phys_cfg = KinematicConfig {
            gravity_subpx: 0,
            max_fall_speed_subpx: 0,
            max_move_speed_subpx: 192,
            accel_ground_subpx: 192,
            accel_air_subpx: 192,
            friction_ground_subpx: 192,
            jump_speed_subpx: 0,
            jump_cut_num: 1,
            jump_cut_den: 2,
            coyote_window_ticks: 0,
            jump_buffer_window_ticks: 0,
            wall_slide_max_fall_subpx: 0,
            max_substeps: 4,
            clamp_to_world: true,
        };

        for (eid, kind) in enemy_ids {
            let Some(eb) = self.bodies.get(eid).copied() else {
                continue;
            };
            let etile = body_center_tile(&eb);
            let manhattan_tiles = etile.x.abs_diff(hero_tile.x) + etile.y.abs_diff(hero_tile.y);

            let mut move_x = 0_i8;
            let mut move_y = 0_i8;
            let mut trigger_attack = false;
            let mut contact_damage = 0_u16;
            let los = self.has_line_of_sight(etile, hero_tile);

            if let Some(ec) = self.combat.get_mut(eid) {
                ec.cooldown = ec.cooldown.saturating_sub(1);

                match kind {
                    EntityKind::Slime => {
                        if manhattan_tiles <= 10 {
                            if let Some(next_t) = self.nav.next_step_from_distance_field(
                                &self.distance_field,
                                etile,
                                Topology::Cardinal4,
                            )? {
                                let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                                move_x = dx;
                                move_y = dy;
                            }
                        }
                        if aabb_intersects(
                            [eb.x, eb.y, eb.w, eb.h],
                            [hero_body.x, hero_body.y, hero_body.w, hero_body.h],
                        ) {
                            contact_damage = ec.attack;
                        }
                    }
                    EntityKind::Sentinel => {
                        let aligned_x = etile.x == hero_tile.x && manhattan_tiles <= 8;
                        let aligned_y = etile.y == hero_tile.y && manhattan_tiles <= 8;
                        if (aligned_x || aligned_y) && ec.cooldown == 0 && los {
                            ec.facing_x =
                                (i32::from(hero_tile.x) - i32::from(etile.x)).signum() as i8;
                            ec.facing_y =
                                (i32::from(hero_tile.y) - i32::from(etile.y)).signum() as i8;
                            ec.cooldown = 44;
                            trigger_attack = true;
                        } else if manhattan_tiles <= 9 {
                            if let Some(next_t) = self.nav.next_step_from_distance_field(
                                &self.distance_field,
                                etile,
                                Topology::Cardinal4,
                            )? {
                                let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                                move_x = dx;
                                move_y = dy;
                            }
                        }
                    }
                    EntityKind::Boss if manhattan_tiles <= 9 => {
                        if let Some(next_t) = self.nav.next_step_from_distance_field(
                            &self.distance_field,
                            etile,
                            Topology::Cardinal4,
                        )? {
                            let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                            move_x = dx;
                            move_y = dy;
                        }
                        if manhattan_tiles <= 2 && ec.cooldown == 0 {
                            ec.cooldown = 32;
                            trigger_attack = true;
                        }
                    }
                    _ => {}
                }
            }

            if move_x != 0 || move_y != 0 {
                if let Some(body_mut) = self.bodies.get_mut(eid) {
                    let _ = self.collider.step_topdown_body(
                        body_mut,
                        &enemy_phys_cfg,
                        KinematicInput {
                            move_x,
                            move_y,
                            jump_pressed: false,
                            jump_held: false,
                            drop_through: false,
                        },
                    )?;
                }
            }

            if trigger_attack {
                if let Some(anim) = self.anims.get_mut(eid) {
                    let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_ATTACK)?;
                }
            }

            if contact_damage > 0 {
                self.damage_hero(contact_damage, sfx, bank)?;
            }
        }

        Ok(())
    }

    fn spawn_sentinel_bolt(
        &mut self,
        sentinel_id: EntityId,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        if self.entities.available_count() == 0 {
            return Ok(());
        }
        let Some(sb) = self.bodies.get(sentinel_id).copied() else {
            return Ok(());
        };
        let Some(sc) = self.combat.get(sentinel_id).copied() else {
            return Ok(());
        };
        let bolt_id = self.entities.spawn()?;
        let bx = sb.x + 3 * SUBPX_PER_PX;
        let by = sb.y + 3 * SUBPX_PER_PX;
        self.kinds
            .insert_alive(&self.entities, bolt_id, EntityKind::Bolt)?;
        self.bodies.insert_alive(
            &self.entities,
            bolt_id,
            KinematicBody2D::new(bx, by, 6 * SUBPX_PER_PX, 6 * SUBPX_PER_PX)?,
        )?;
        self.bolts.insert_alive(
            &self.entities,
            bolt_id,
            BoltData {
                vx_subpx: i32::from(sc.facing_x) * 384,
                vy_subpx: i32::from(sc.facing_y) * 384,
                damage: sc.attack,
                ttl: 70,
            },
        )?;
        self.anims
            .insert_alive(&self.entities, bolt_id, bank.spawn_anim(EntityKind::Bolt)?)?;
        trigger_sfx_custom(sfx, sfx_bolt_shoot())?;
        Ok(())
    }

    fn resolve_boss_cleave(
        &mut self,
        boss_id: EntityId,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let Some(bb) = self.bodies.get(boss_id).copied() else {
            return Ok(());
        };
        let Some(hb) = self.bodies.get(self.hero_id).copied() else {
            return Ok(());
        };
        let dmg = self.combat.get(boss_id).map(|c| c.attack).unwrap_or(2);
        let pad = 8 * SUBPX_PER_PX;
        if aabb_intersects(
            [bb.x - pad, bb.y - pad, bb.w + 2 * pad, bb.h + 2 * pad],
            [hb.x, hb.y, hb.w, hb.h],
        ) {
            self.damage_hero(dmg, sfx, bank)?;
        }
        self.camera.add_trauma(14_000);
        Ok(())
    }

    fn run_bolt_system(
        &mut self,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let Some(hero_body) = self.bodies.get(self.hero_id).copied() else {
            return Ok(());
        };
        let bolt_ids: Vec<EntityId> = self.bolts.iter().map(|&(id, _)| id).collect();
        let mut hit_damage = 0_u16;

        for bid in bolt_ids {
            let Some(mut data) = self.bolts.get(bid).copied() else {
                continue;
            };
            if data.ttl == 0 {
                let _ = self.entities.despawn(bid);
                continue;
            }
            data.ttl -= 1;

            let Some(mut body) = self.bodies.get(bid).copied() else {
                let _ = self.entities.despawn(bid);
                continue;
            };
            let nx = body.x.saturating_add(data.vx_subpx);
            let ny = body.y.saturating_add(data.vy_subpx);
            body.x = nx;
            body.y = ny;

            if self.collider.body_overlaps_solid(&body).unwrap_or(true) {
                let _ = self.entities.despawn(bid);
                continue;
            }
            if aabb_intersects(
                [body.x, body.y, body.w, body.h],
                [hero_body.x, hero_body.y, hero_body.w, hero_body.h],
            ) {
                hit_damage = hit_damage.saturating_add(data.damage);
                let _ = self.entities.despawn(bid);
                continue;
            }
            let _ = self.bodies.insert(bid, body);
            let _ = self.bolts.insert(bid, data);
        }

        if hit_damage > 0 {
            self.damage_hero(hit_damage, sfx, bank)?;
        }
        Ok(())
    }

    fn run_popup_system(&mut self) -> Result<(), TacticsSimError> {
        let ids: Vec<EntityId> = self.popups.iter().map(|&(id, _)| id).collect();
        for pid in ids {
            let Some(mut p) = self.popups.get(pid).copied() else {
                continue;
            };
            if p.ttl == 0 {
                let _ = self.entities.despawn(pid);
                continue;
            }
            p.ttl -= 1;
            if let Some(b) = self.bodies.get_mut(pid) {
                b.y = b.y.saturating_sub(SUBPX_PER_PX / 2);
            }
            let _ = self.popups.insert(pid, p);
        }
        Ok(())
    }

    fn spawn_popup(
        &mut self,
        x_subpx: i32,
        y_subpx: i32,
        value: u16,
        bank: &DungeonAnimBank,
    ) -> Result<(), TacticsSimError> {
        if self.entities.available_count() == 0 {
            return Ok(());
        }
        let id = self.entities.spawn()?;
        self.kinds
            .insert_alive(&self.entities, id, EntityKind::Popup)?;
        self.bodies.insert_alive(
            &self.entities,
            id,
            KinematicBody2D::new(x_subpx, y_subpx, 8 * SUBPX_PER_PX, 8 * SUBPX_PER_PX)?,
        )?;
        self.popups
            .insert_alive(&self.entities, id, PopupData { value, ttl: 16 })?;
        self.anims
            .insert_alive(&self.entities, id, bank.spawn_anim(EntityKind::Popup)?)?;
        Ok(())
    }

    fn damage_hero(
        &mut self,
        amount: u16,
        sfx: &mut SfxBank<4>,
        bank: &DungeonAnimBank,
    ) -> Result<(), TacticsSimError> {
        let Some(hc) = self.combat.get_mut(self.hero_id) else {
            return Ok(());
        };
        if hc.invuln > 0 || amount == 0 {
            return Ok(());
        }
        hc.hp = hc.hp.saturating_sub(amount);
        hc.invuln = 24;
        let dead = hc.hp == 0;
        if let Some(anim) = self.anims.get_mut(self.hero_id) {
            let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_HURT)?;
        }
        self.camera.add_trauma(24_000);
        trigger_sfx_custom(sfx, sfx_hero_hurt())?;
        if let Some(hb) = self.bodies.get(self.hero_id).copied() {
            self.spawn_popup(hb.x, hb.y, amount, bank)?;
        }
        if dead {
            self.status = GameStatus::Defeat;
        }
        Ok(())
    }

    fn open_chest(
        &mut self,
        chest_id: EntityId,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let Some(p) = self.pickups.get_mut(chest_id) else {
            return Ok(());
        };
        if p.opened {
            return Ok(());
        }
        p.opened = true;
        let score_val = p.score_value;
        let heal_val = p.heal_amount;
        self.score = self.score.saturating_add(score_val);
        if let Some(hc) = self.combat.get_mut(self.hero_id) {
            hc.hp = hc.hp.saturating_add(heal_val).min(hc.max_hp);
        }
        if let Some(anim) = self.anims.get_mut(chest_id) {
            let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_OPEN)?;
        }
        trigger_sfx_preset(sfx, SfxPreset::CoinInsert)?;
        if let Some(cb) = self.bodies.get(chest_id).copied() {
            self.spawn_popup(cb.x, cb.y, heal_val, bank)?;
        }
        Ok(())
    }

    fn process_pickups_and_portal(
        &mut self,
        want_interact: bool,
        bank: &DungeonAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), TacticsSimError> {
        let Some(hb) = self.bodies.get(self.hero_id).copied() else {
            return Ok(());
        };

        let pickup_ids: Vec<(EntityId, EntityKind)> = self
            .pickups
            .iter()
            .filter_map(|&(id, p)| {
                if p.opened {
                    None
                } else {
                    self.kinds.get(id).copied().map(|k| (id, k))
                }
            })
            .collect();

        for (pid, kind) in pickup_ids {
            let Some(pb) = self.bodies.get(pid).copied() else {
                continue;
            };
            let touching = aabb_intersects([hb.x, hb.y, hb.w, hb.h], [pb.x, pb.y, pb.w, pb.h]);
            let near = want_interact
                && aabb_intersects(
                    [
                        hb.x - 4 * SUBPX_PER_PX,
                        hb.y - 4 * SUBPX_PER_PX,
                        hb.w + 8 * SUBPX_PER_PX,
                        hb.h + 8 * SUBPX_PER_PX,
                    ],
                    [pb.x, pb.y, pb.w, pb.h],
                );
            if !touching && !near {
                continue;
            }
            match kind {
                EntityKind::Key => {
                    if let Some(p) = self.pickups.get(pid) {
                        self.score = self.score.saturating_add(p.score_value);
                    }
                    self.keys = self.keys.saturating_add(1);
                    self.unlock_all_gates()?;
                    let _ = self.entities.despawn(pid);
                    trigger_sfx_preset(sfx, SfxPreset::CoinInsert)?;
                }
                EntityKind::Potion => {
                    if let Some(p) = self.pickups.get(pid) {
                        let heal = p.heal_amount;
                        self.score = self.score.saturating_add(p.score_value);
                        if let Some(hc) = self.combat.get_mut(self.hero_id) {
                            hc.hp = hc.hp.saturating_add(heal).min(hc.max_hp);
                        }
                    }
                    let _ = self.entities.despawn(pid);
                    trigger_sfx_custom(sfx, sfx_potion_heal())?;
                }
                EntityKind::Chest => {
                    self.open_chest(pid, bank, sfx)?;
                }
                _ => {}
            }
        }

        // Check portal arrival!
        if let Some(pb) = self.bodies.get(self.portal_id).copied() {
            let portal_touch = aabb_intersects([hb.x, hb.y, hb.w, hb.h], [pb.x, pb.y, pb.w, pb.h]);
            if portal_touch {
                if self.floor < 3 {
                    let next_floor = self.floor + 1;
                    let (hp, max_hp) = self.hero_hp();
                    let next_score = self.score.saturating_add(250);
                    let layout = load_floor_layout(next_floor)
                        .ok_or(TacticsSimError::InvalidFloor(next_floor))?;
                    self.populate_floor(&layout, bank, Some((hp, max_hp, next_score)))?;
                    trigger_sfx_custom(sfx, sfx_portal_warp())?;
                } else if self.boss_defeated {
                    self.score = self.score.saturating_add(1_000);
                    self.status = GameStatus::Victory;
                    if let Some(anim) = self.anims.get_mut(self.hero_id) {
                        let _ = anim
                            .sm
                            .trigger(&mut anim.player, &bank.bank, TRIG_VICTORY)?;
                    }
                    trigger_sfx_custom(sfx, sfx_victory())?;
                }
            }
        }

        Ok(())
    }

    fn unlock_all_gates(&mut self) -> Result<(), TacticsSimError> {
        for cell in &mut self.cells {
            if *cell == CellKind::LockedGate {
                *cell = CellKind::OpenGate;
            }
        }
        sync_nav_from_cells(&self.cells, &mut self.nav)?;
        sync_collider_from_cells(&self.cells, &mut self.collider)?;
        Ok(())
    }

    fn prune_all_sparse_sets(&mut self) {
        let _ = self.kinds.prune_stale(&self.entities);
        let _ = self.bodies.prune_stale(&self.entities);
        let _ = self.combat.prune_stale(&self.entities);
        let _ = self.anims.prune_stale(&self.entities);
        let _ = self.pickups.prune_stale(&self.entities);
        let _ = self.bolts.prune_stale(&self.entities);
        let _ = self.popups.prune_stale(&self.entities);
    }

    /// Read terrain [`CellKind`] at `coord`.
    pub fn cell_at(&self, coord: NavCoord) -> Option<CellKind> {
        if coord.x >= FLOOR_COLS || coord.y >= FLOOR_ROWS {
            return None;
        }
        let idx = usize::from(coord.y) * usize::from(FLOOR_COLS) + usize::from(coord.x);
        self.cells.get(idx).copied()
    }

    fn has_line_of_sight(&self, a: NavCoord, b: NavCoord) -> bool {
        if a.x == b.x {
            let y0 = a.y.min(b.y);
            let y1 = a.y.max(b.y);
            for y in y0..=y1 {
                if !self.nav.is_passable(NavCoord::new(a.x, y)).unwrap_or(false) {
                    return false;
                }
            }
            true
        } else if a.y == b.y {
            let x0 = a.x.min(b.x);
            let x1 = a.x.max(b.x);
            for x in x0..=x1 {
                if !self.nav.is_passable(NavCoord::new(x, a.y)).unwrap_or(false) {
                    return false;
                }
            }
            true
        } else {
            false
        }
    }

    /// Autonomous deterministic A* autopilot deciding the next [`InputState`] using
    /// `game-grid-nav` (`NavAlgorithm::AStar`).
    ///
    /// - Collects keys (to open locked gates), potions when injured, and chests.
    /// - Engages enemies / Boss with melee attacks and avoids incoming bolts.
    /// - Exercises a deterministic checkpoint rewind on `session_tick == 75` once.
    pub fn decide_demo_input(
        &mut self,
        session_tick: u64,
        demo_rewind_tested: &mut bool,
    ) -> InputState {
        let mut buttons = 0_u64;

        if !*demo_rewind_tested && session_tick == 75 {
            *demo_rewind_tested = true;
            buttons |= 1_u64 << BTN_REWIND;
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: buttons,
                axes: [0; 16],
            };
        }

        if self.status != GameStatus::Active {
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes: [0; 16],
            };
        }

        let Some(hb) = self.bodies.get(self.hero_id).copied() else {
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes: [0; 16],
            };
        };
        let hero_t = body_center_tile(&hb);
        let (hp, _max_hp) = self.hero_hp();

        // Check melee opportunity against nearest enemy/boss/unopened chest.
        let mut nearest_enemy: Option<(NavCoord, u32, i32, i32)> = None;
        let mut boss_pos: Option<NavCoord> = None;
        let mut key_pos: Option<NavCoord> = None;
        let mut potion_pos: Option<NavCoord> = None;
        let mut chest_pos: Option<NavCoord> = None;

        for &(id, kind) in self.kinds.iter() {
            let Some(eb) = self.bodies.get(id) else {
                continue;
            };
            let et = body_center_tile(eb);
            let dist_px = (hb.x - eb.x).abs() + (hb.y - eb.y).abs();
            match kind {
                EntityKind::Slime | EntityKind::Sentinel | EntityKind::Boss => {
                    if kind == EntityKind::Boss {
                        boss_pos = Some(et);
                    }
                    let replace = match nearest_enemy {
                        None => true,
                        Some((_, d, _, _)) => (dist_px as u32) < d,
                    };
                    if replace {
                        nearest_enemy = Some((et, dist_px as u32, eb.x, eb.y));
                    }
                }
                EntityKind::Key => key_pos = Some(et),
                EntityKind::Potion => potion_pos = Some(et),
                EntityKind::Chest => {
                    if let Some(p) = self.pickups.get(id) {
                        if !p.opened {
                            chest_pos = Some(et);
                        }
                    }
                }
                _ => {}
            }
        }

        // If an enemy is in melee reach, strike!
        if let Some((_, dist_subpx, ex, ey)) = nearest_enemy {
            if dist_subpx <= (26 * SUBPX_PER_PX) as u32 {
                buttons |= 1_u64 << BTN_ATTACK;
                if dist_subpx > (15 * SUBPX_PER_PX) as u32 {
                    let dx = (ex - hb.x).signum();
                    let dy = (ey - hb.y).signum();
                    if dx < 0 {
                        buttons |= 1_u64 << BTN_LEFT;
                    } else if dx > 0 {
                        buttons |= 1_u64 << BTN_RIGHT;
                    }
                    if dy < 0 {
                        buttons |= 1_u64 << BTN_UP;
                    } else if dy > 0 {
                        buttons |= 1_u64 << BTN_DOWN;
                    }
                }
                return InputState {
                    player_id: PlayerId::new(0),
                    held_buttons: buttons,
                    axes: [0; 16],
                };
            }
        }

        let portal_t = self
            .bodies
            .get(self.portal_id)
            .map(body_center_tile)
            .unwrap_or(NavCoord::new(21, 8));

        // Choose tactical objective order for each floor.
        let target_tile = if hp <= 7 && potion_pos.is_some() {
            potion_pos.unwrap_or(portal_t)
        } else if let Some(k) = key_pos {
            k
        } else if self.floor == 3 && !self.boss_defeated {
            boss_pos.unwrap_or(portal_t)
        } else if self.floor == 1 && chest_pos.is_some() && session_tick < 95 {
            chest_pos.unwrap_or(portal_t)
        } else if self.floor == 1 && nearest_enemy.is_some() && session_tick < 110 {
            nearest_enemy.map(|x| x.0).unwrap_or(portal_t)
        } else {
            portal_t
        };

        let mut path_buf = [NavCoord::new(0, 0); FLOOR_CELLS];
        let next_tile = match self.nav.find_path_into(
            hero_t,
            target_tile,
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut self.nav_scratch,
            &mut path_buf,
        ) {
            Ok(NavOutcome::Found { path_len, .. }) if path_len > 1 => path_buf[1],
            _ => target_tile,
        };

        let (sx, sy, _) = steer_toward_tile(&hb, next_tile);
        if sx < 0 {
            buttons |= 1_u64 << BTN_LEFT;
        } else if sx > 0 {
            buttons |= 1_u64 << BTN_RIGHT;
        }
        if sy < 0 {
            buttons |= 1_u64 << BTN_UP;
        } else if sy > 0 {
            buttons |= 1_u64 << BTN_DOWN;
        }

        InputState {
            player_id: PlayerId::new(0),
            held_buttons: buttons,
            axes: [0; 16],
        }
    }

    /// Encode full simulation state into `out` using strict little-endian `T2D1` format.
    pub fn encode_checkpoint_into(&self, out: &mut [u8]) -> Result<usize, TacticsSimError> {
        let mut w = ByteWriter::new(out);
        w.write_bytes(&CHECKPOINT_MAGIC)?;
        w.write_u8(self.floor)?;
        w.write_u8(self.status as u8)?;
        w.write_u8(u8::from(self.boss_defeated))?;
        w.write_u16(self.keys)?;
        w.write_u32(self.score)?;
        w.write_u32(self.enemies_defeated)?;
        w.write_u64(self.sim_tick)?;
        w.write_u64(self.rng_state)?;
        w.write_u64(self.prev_buttons)?;
        w.write_u64(self.hero_id.to_u64())?;
        w.write_u64(self.portal_id.to_u64())?;

        // Camera state
        let (cx, cy) = self.camera.center_subpx();
        w.write_i32(cx)?;
        w.write_i32(cy)?;
        w.write_u16(self.camera.trauma())?;

        // Terrain cells (384 bytes)
        for &c in &self.cells {
            w.write_u8(c.to_u8())?;
        }

        // EntityAllocator slots (64 * 5 bytes)
        w.write_u16(MAX_WORLD_ENTITIES as u16)?;
        for slot in 0..(MAX_WORLD_ENTITIES as u32) {
            let gen = self.entities.generation_of(slot)?;
            let alive = self.entities.is_alive(EntityId::new(slot, gen)?);
            w.write_u8(u8::from(alive))?;
            w.write_u32(gen)?;
        }

        // SparseSet: kinds
        w.write_u16(self.kinds.len() as u16)?;
        for &(id, kind) in self.kinds.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u8(kind.to_u8())?;
        }

        // SparseSet: bodies
        w.write_u16(self.bodies.len() as u16)?;
        for (id, b) in self.bodies.iter() {
            w.write_u64(id.to_u64())?;
            w.write_i32(b.x)?;
            w.write_i32(b.y)?;
            w.write_i32(b.w)?;
            w.write_i32(b.h)?;
            w.write_i32(b.vx)?;
            w.write_i32(b.vy)?;
            w.write_u8(u8::from(b.touching_hazard))?;
        }

        // SparseSet: combat
        w.write_u16(self.combat.len() as u16)?;
        for (id, c) in self.combat.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u16(c.hp)?;
            w.write_u16(c.max_hp)?;
            w.write_u16(c.attack)?;
            w.write_u16(c.cooldown)?;
            w.write_u16(c.invuln)?;
            w.write_i8(c.facing_x)?;
            w.write_i8(c.facing_y)?;
        }

        // SparseSet: anims (compact state + player fields)
        w.write_u16(self.anims.len() as u16)?;
        for (id, a) in self.anims.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u16(a.sm.current_state())?;
            w.write_u16(a.player.clip_id())?;
            w.write_u16(a.player.frame_index())?;
            w.write_u16(a.player.ticks_in_frame())?;
            w.write_i8(a.player.direction())?;
            w.write_u8(u8::from(a.player.is_finished()))?;
            w.write_u32(a.player.cycle_count())?;
            w.write_u8(u8::from(a.player.is_paused()))?;
            w.write_u16(a.player.speed_num())?;
            w.write_u16(a.player.speed_den())?;
            w.write_u32(a.player.speed_accum())?;
        }

        // SparseSet: pickups
        w.write_u16(self.pickups.len() as u16)?;
        for (id, p) in self.pickups.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u8(u8::from(p.opened))?;
            w.write_u32(p.score_value)?;
            w.write_u16(p.heal_amount)?;
        }

        // SparseSet: bolts
        w.write_u16(self.bolts.len() as u16)?;
        for (id, b) in self.bolts.iter() {
            w.write_u64(id.to_u64())?;
            w.write_i32(b.vx_subpx)?;
            w.write_i32(b.vy_subpx)?;
            w.write_u16(b.damage)?;
            w.write_u16(b.ttl)?;
        }

        // SparseSet: popups
        w.write_u16(self.popups.len() as u16)?;
        for (id, p) in self.popups.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u16(p.value)?;
            w.write_u16(p.ttl)?;
        }

        // Auto-path state
        w.write_u16(self.auto_path.len() as u16)?;
        w.write_u16(self.auto_path_cursor as u16)?;
        for &c in &self.auto_path {
            w.write_u16(c.x)?;
            w.write_u16(c.y)?;
        }

        Ok(w.cursor)
    }

    /// Decode and validate a checkpoint payload (`T2D1`) into a fresh [`TacticsWorld`].
    pub fn decode_checkpoint(
        bytes: &[u8],
        bank: &DungeonAnimBank,
    ) -> Result<Self, TacticsSimError> {
        let mut r = ByteReader::new(bytes);
        let magic = r.read_exact::<4>()?;
        if magic != CHECKPOINT_MAGIC {
            return Err(TacticsSimError::CorruptCheckpoint("invalid magic"));
        }
        let floor = r.read_u8()?;
        if !(1..=3).contains(&floor) {
            return Err(TacticsSimError::CorruptCheckpoint("invalid floor"));
        }
        let status = GameStatus::from_u8(r.read_u8()?)
            .ok_or(TacticsSimError::CorruptCheckpoint("invalid status"))?;
        let boss_defeated = r.read_bool()?;
        let keys = r.read_u16()?;
        let score = r.read_u32()?;
        let enemies_defeated = r.read_u32()?;
        let sim_tick = r.read_u64()?;
        let rng_state = r.read_u64()?;
        let prev_buttons = r.read_u64()?;
        let hero_id = EntityId::from_u64(r.read_u64()?)
            .map_err(|_| TacticsSimError::CorruptCheckpoint("invalid hero_id"))?;
        let portal_id = EntityId::from_u64(r.read_u64()?)
            .map_err(|_| TacticsSimError::CorruptCheckpoint("invalid portal_id"))?;

        let cam_x = r.read_i32()?;
        let cam_y = r.read_i32()?;
        let cam_trauma = r.read_u16()?;

        let mut cells = [CellKind::Wall; FLOOR_CELLS];
        for dst in &mut cells {
            *dst = CellKind::from_u8(r.read_u8()?)
                .ok_or(TacticsSimError::CorruptCheckpoint("invalid terrain cell"))?;
        }

        let slot_cap = usize::from(r.read_u16()?);
        if slot_cap != MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("slot capacity mismatch"));
        }
        let mut slot_alive = [false; MAX_WORLD_ENTITIES];
        let mut slot_gen = [1_u32; MAX_WORLD_ENTITIES];
        let mut max_used_slot: Option<usize> = None;
        for (s, (alive_slot, gen_slot)) in
            slot_alive.iter_mut().zip(slot_gen.iter_mut()).enumerate()
        {
            let alive = r.read_bool()?;
            let gen = r.read_u32()?;
            if gen == 0 || gen > MAX_RESTORE_GEN_PER_SLOT {
                return Err(TacticsSimError::CorruptCheckpoint(
                    "generation out of bounds",
                ));
            }
            if alive || gen > 1 {
                max_used_slot = Some(s);
            }
            *alive_slot = alive;
            *gen_slot = gen;
        }

        let mut entities = EntityAllocator::new(MAX_WORLD_ENTITIES)?;
        if let Some(last_used) = max_used_slot {
            let mut spawned_handles = [EntityId::new(0, 1)?; MAX_WORLD_ENTITIES];
            for (s, dst_handle) in spawned_handles.iter_mut().enumerate().take(last_used + 1) {
                let mut handle = entities.spawn()?;
                if handle.slot() as usize != s {
                    return Err(TacticsSimError::CorruptCheckpoint("allocator slot order"));
                }
                let target_alive_gen = if slot_alive[s] {
                    slot_gen[s]
                } else {
                    if slot_gen[s] < 2 {
                        return Err(TacticsSimError::CorruptCheckpoint(
                            "dead used slot must have gen >= 2",
                        ));
                    }
                    slot_gen[s] - 1
                };
                while handle.generation() < target_alive_gen {
                    entities.despawn(handle)?;
                    handle = entities.spawn()?;
                }
                *dst_handle = handle;
            }
            for (&is_alive, &handle) in slot_alive
                .iter()
                .zip(spawned_handles.iter())
                .take(last_used + 1)
                .rev()
            {
                if !is_alive {
                    entities.despawn(handle)?;
                }
            }
        }

        if !entities.is_alive(hero_id) {
            return Err(TacticsSimError::CorruptCheckpoint("hero_id not alive"));
        }

        let mut world = Self::new(floor, rng_state, bank)?;
        world.cells = cells;
        sync_nav_from_cells(&world.cells, &mut world.nav)?;
        sync_collider_from_cells(&world.cells, &mut world.collider)?;
        world.entities = entities;
        world.kinds.clear();
        world.bodies.clear();
        world.combat.clear();
        world.anims.clear();
        world.pickups.clear();
        world.bolts.clear();
        world.popups.clear();

        world.status = status;
        world.boss_defeated = boss_defeated;
        world.keys = keys;
        world.score = score;
        world.enemies_defeated = enemies_defeated;
        world.sim_tick = sim_tick;
        world.rng_state = rng_state;
        world.prev_buttons = prev_buttons;
        world.hero_id = hero_id;
        world.portal_id = portal_id;

        world.camera.snap_to_target(cam_x, cam_y);
        world.camera.add_trauma(cam_trauma);

        let kind_len = usize::from(r.read_u16()?);
        if kind_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("kinds count too large"));
        }
        for _ in 0..kind_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad kind entity"))?;
            let kind = EntityKind::from_u8(r.read_u8()?)
                .ok_or(TacticsSimError::CorruptCheckpoint("bad entity kind"))?;
            world.kinds.insert_alive(&world.entities, id, kind)?;
        }

        let body_len = usize::from(r.read_u16()?);
        if body_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("bodies count too large"));
        }
        for _ in 0..body_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad body entity"))?;
            let x = r.read_i32()?;
            let y = r.read_i32()?;
            let w = r.read_i32()?;
            let h = r.read_i32()?;
            let vx = r.read_i32()?;
            let vy = r.read_i32()?;
            let haz = r.read_bool()?;
            let mut body = KinematicBody2D::new(x, y, w, h)?;
            body.vx = vx;
            body.vy = vy;
            body.touching_hazard = haz;
            world.bodies.insert_alive(&world.entities, id, body)?;
        }

        let combat_len = usize::from(r.read_u16()?);
        if combat_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("combat count too large"));
        }
        for _ in 0..combat_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad combat entity"))?;
            let stats = CombatStats {
                hp: r.read_u16()?,
                max_hp: r.read_u16()?,
                attack: r.read_u16()?,
                cooldown: r.read_u16()?,
                invuln: r.read_u16()?,
                facing_x: r.read_i8()?,
                facing_y: r.read_i8()?,
            };
            world.combat.insert_alive(&world.entities, id, stats)?;
        }

        let anim_len = usize::from(r.read_u16()?);
        if anim_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("anims count too large"));
        }
        for _ in 0..anim_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad anim entity"))?;
            let kind = world
                .kinds
                .get(id)
                .copied()
                .ok_or(TacticsSimError::CorruptCheckpoint("anim without kind"))?;
            let cur_state = r.read_u16()?;
            let clip_id = r.read_u16()?;
            let frame_index = r.read_u16()?;
            let ticks_in_frame = r.read_u16()?;
            let direction = r.read_i8()?;
            let finished = r.read_bool()?;
            let cycle_count = r.read_u32()?;
            let paused = r.read_bool()?;
            let speed_num = r.read_u16()?;
            let speed_den = r.read_u16()?;
            let speed_accum = r.read_u32()?;
            let sm = bank.build_state_machine(kind, cur_state)?;
            let player = AnimPlayer::restore(
                &bank.bank,
                clip_id,
                frame_index,
                ticks_in_frame,
                direction,
                finished,
                cycle_count,
                paused,
                speed_num,
                speed_den,
                speed_accum,
            )?;
            world
                .anims
                .insert_alive(&world.entities, id, EntityAnim { sm, player })?;
        }

        let pickup_len = usize::from(r.read_u16()?);
        if pickup_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint(
                "pickups count too large",
            ));
        }
        for _ in 0..pickup_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad pickup entity"))?;
            let p = PickupData {
                opened: r.read_bool()?,
                score_value: r.read_u32()?,
                heal_amount: r.read_u16()?,
            };
            world.pickups.insert_alive(&world.entities, id, p)?;
        }

        let bolt_len = usize::from(r.read_u16()?);
        if bolt_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("bolts count too large"));
        }
        for _ in 0..bolt_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad bolt entity"))?;
            let b = BoltData {
                vx_subpx: r.read_i32()?,
                vy_subpx: r.read_i32()?,
                damage: r.read_u16()?,
                ttl: r.read_u16()?,
            };
            world.bolts.insert_alive(&world.entities, id, b)?;
        }

        let popup_len = usize::from(r.read_u16()?);
        if popup_len > MAX_WORLD_ENTITIES {
            return Err(TacticsSimError::CorruptCheckpoint("popups count too large"));
        }
        for _ in 0..popup_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| TacticsSimError::CorruptCheckpoint("bad popup entity"))?;
            let p = PopupData {
                value: r.read_u16()?,
                ttl: r.read_u16()?,
            };
            world.popups.insert_alive(&world.entities, id, p)?;
        }

        let path_len = usize::from(r.read_u16()?);
        if path_len > FLOOR_CELLS {
            return Err(TacticsSimError::CorruptCheckpoint("auto_path too long"));
        }
        let path_cursor = usize::from(r.read_u16()?);
        if path_cursor > path_len {
            return Err(TacticsSimError::CorruptCheckpoint("auto_path cursor OOB"));
        }
        world.auto_path.clear();
        for _ in 0..path_len {
            let x = r.read_u16()?;
            let y = r.read_u16()?;
            if x >= FLOOR_COLS || y >= FLOOR_ROWS {
                return Err(TacticsSimError::CorruptCheckpoint("auto_path coord OOB"));
            }
            world.auto_path.push(NavCoord::new(x, y));
        }
        world.auto_path_cursor = path_cursor;

        if !r.is_eof() {
            return Err(TacticsSimError::CorruptCheckpoint("trailing bytes"));
        }

        world.recompute_hero_distance_field()?;
        Ok(world)
    }

    /// Compute the FIPS 180-4 SHA-256 digest of the deterministic simulation state.
    pub fn state_sha256(&self) -> Result<[u8; 32], TacticsSimError> {
        let mut scratch = vec![0_u8; MAX_TACTICS_CHECKPOINT_BYTES];
        let written = self.encode_checkpoint_into(&mut scratch)?;
        Ok(hash_bytes_sha256(&scratch[..written])?)
    }
}

/// Convert a body's center coordinate in `Q24.8` subpixels to its grid tile.
pub fn body_center_tile(body: &KinematicBody2D) -> NavCoord {
    let cx = body.x + body.w / 2;
    let cy = body.y + body.h / 2;
    let tx = cx
        .div_euclid(TILE_SUBPX)
        .clamp(0, i32::from(FLOOR_COLS) - 1) as u16;
    let ty = cy
        .div_euclid(TILE_SUBPX)
        .clamp(0, i32::from(FLOOR_ROWS) - 1) as u16;
    NavCoord::new(tx, ty)
}

fn steer_toward_tile(body: &KinematicBody2D, tile: NavCoord) -> (i8, i8, bool) {
    let target_x = i32::from(tile.x) * TILE_SUBPX + 2 * SUBPX_PER_PX;
    let target_y = i32::from(tile.y) * TILE_SUBPX + 2 * SUBPX_PER_PX;
    let dx = target_x - body.x;
    let dy = target_y - body.y;
    let tol = 2 * SUBPX_PER_PX;
    if dx.abs() <= tol && dy.abs() <= tol {
        return (0, 0, true);
    }
    let sx = if dx.abs() > tol { dx.signum() as i8 } else { 0 };
    let sy = if dy.abs() > tol { dy.signum() as i8 } else { 0 };
    (sx, sy, false)
}

fn aabb_intersects(a: [i32; 4], b: [i32; 4]) -> bool {
    i64::from(a[0]) < i64::from(b[0]) + i64::from(b[2])
        && i64::from(a[0]) + i64::from(a[2]) > i64::from(b[0])
        && i64::from(a[1]) < i64::from(b[1]) + i64::from(b[3])
        && i64::from(a[1]) + i64::from(a[3]) > i64::from(b[1])
}

fn trigger_sfx_preset(sfx: &mut SfxBank<4>, preset: SfxPreset) -> Result<(), TacticsSimError> {
    let _ = sfx.trigger_bank_preset(preset)?;
    Ok(())
}

fn trigger_sfx_custom(sfx: &mut SfxBank<4>, patch: SfxPatch) -> Result<(), TacticsSimError> {
    let _ = sfx.trigger_bank_patch(patch)?;
    Ok(())
}

fn sfx_sword_slash() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::LfsrNoise { short_mode: true },
        start_freq_hz: 660,
        end_freq_hz: 220,
        freq_sweep_samples: 1800,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 660,
        envelope: AdsrEnvelope {
            attack_samples: 80,
            decay_samples: 900,
            sustain_level_q16: 16_384,
            release_samples: 600,
        },
        sustain_samples: 400,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_hit_enemy() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Square {
            duty_q16: DUTY_25_PERCENT,
        },
        start_freq_hz: 320,
        end_freq_hz: 120,
        freq_sweep_samples: 2200,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 320,
        envelope: AdsrEnvelope {
            attack_samples: 60,
            decay_samples: 1100,
            sustain_level_q16: 20_000,
            release_samples: 800,
        },
        sustain_samples: 500,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_hero_hurt() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Sawtooth,
        start_freq_hz: 190,
        end_freq_hz: 85,
        freq_sweep_samples: 3500,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 190,
        envelope: AdsrEnvelope {
            attack_samples: 50,
            decay_samples: 1500,
            sustain_level_q16: 24_000,
            release_samples: 1200,
        },
        sustain_samples: 800,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_bolt_shoot() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 780,
        end_freq_hz: 340,
        freq_sweep_samples: 2000,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 780,
        envelope: AdsrEnvelope {
            attack_samples: 60,
            decay_samples: 800,
            sustain_level_q16: 18_000,
            release_samples: 600,
        },
        sustain_samples: 400,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_potion_heal() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Square {
            duty_q16: DUTY_50_PERCENT,
        },
        start_freq_hz: 523,
        end_freq_hz: 784,
        freq_sweep_samples: 2800,
        arpeggio_step_samples: 1400,
        arpeggio_freq_hz: 1046,
        envelope: AdsrEnvelope {
            attack_samples: 100,
            decay_samples: 1200,
            sustain_level_q16: 28_000,
            release_samples: 900,
        },
        sustain_samples: 1000,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_portal_warp() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 330,
        end_freq_hz: 990,
        freq_sweep_samples: 4400,
        arpeggio_step_samples: 1100,
        arpeggio_freq_hz: 660,
        envelope: AdsrEnvelope {
            attack_samples: 120,
            decay_samples: 1800,
            sustain_level_q16: 30_000,
            release_samples: 1200,
        },
        sustain_samples: 1400,
        gain_q16: UNITY_GAIN_Q16,
    }
}

/// Trigger deterministic rewind chime on [`SfxBank`].
pub fn trigger_rewind_sfx(sfx: &mut SfxBank<4>) -> Result<(), TacticsSimError> {
    let patch = SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 880,
        end_freq_hz: 440,
        freq_sweep_samples: 3000,
        arpeggio_step_samples: 1500,
        arpeggio_freq_hz: 660,
        envelope: AdsrEnvelope {
            attack_samples: 80,
            decay_samples: 1200,
            sustain_level_q16: 24_000,
            release_samples: 1000,
        },
        sustain_samples: 800,
        gain_q16: UNITY_GAIN_Q16,
    };
    trigger_sfx_custom(sfx, patch)
}

fn sfx_victory() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Square {
            duty_q16: DUTY_50_PERCENT,
        },
        start_freq_hz: 523,
        end_freq_hz: 1046,
        freq_sweep_samples: 4000,
        arpeggio_step_samples: 1200,
        arpeggio_freq_hz: 784,
        envelope: AdsrEnvelope {
            attack_samples: 120,
            decay_samples: 2000,
            sustain_level_q16: 32_768,
            release_samples: 1600,
        },
        sustain_samples: 2400,
        gain_q16: UNITY_GAIN_Q16,
    }
}

struct ByteWriter<'a> {
    buf: &'a mut [u8],
    cursor: usize,
}

impl<'a> ByteWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, cursor: 0 }
    }

    fn write_bytes(&mut self, data: &[u8]) -> Result<(), TacticsSimError> {
        let end = self
            .cursor
            .checked_add(data.len())
            .ok_or(TacticsSimError::CheckpointBufferTooSmall)?;
        let dst = self
            .buf
            .get_mut(self.cursor..end)
            .ok_or(TacticsSimError::CheckpointBufferTooSmall)?;
        dst.copy_from_slice(data);
        self.cursor = end;
        Ok(())
    }

    fn write_u8(&mut self, v: u8) -> Result<(), TacticsSimError> {
        self.write_bytes(&[v])
    }

    fn write_i8(&mut self, v: i8) -> Result<(), TacticsSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u16(&mut self, v: u16) -> Result<(), TacticsSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u32(&mut self, v: u32) -> Result<(), TacticsSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_i32(&mut self, v: i32) -> Result<(), TacticsSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u64(&mut self, v: u64) -> Result<(), TacticsSimError> {
        self.write_bytes(&v.to_le_bytes())
    }
}

struct ByteReader<'a> {
    buf: &'a [u8],
    cursor: usize,
}

impl<'a> ByteReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, cursor: 0 }
    }

    fn is_eof(&self) -> bool {
        self.cursor == self.buf.len()
    }

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], TacticsSimError> {
        let end = self
            .cursor
            .checked_add(N)
            .ok_or(TacticsSimError::CorruptCheckpoint("truncated"))?;
        let slice = self
            .buf
            .get(self.cursor..end)
            .ok_or(TacticsSimError::CorruptCheckpoint("truncated"))?;
        let mut out = [0_u8; N];
        out.copy_from_slice(slice);
        self.cursor = end;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, TacticsSimError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_bool(&mut self) -> Result<bool, TacticsSimError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(TacticsSimError::CorruptCheckpoint("invalid bool byte")),
        }
    }

    fn read_i8(&mut self) -> Result<i8, TacticsSimError> {
        Ok(i8::from_le_bytes(self.read_exact::<1>()?))
    }

    fn read_u16(&mut self) -> Result<u16, TacticsSimError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, TacticsSimError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_i32(&mut self) -> Result<i32, TacticsSimError> {
        Ok(i32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_u64(&mut self) -> Result<u64, TacticsSimError> {
        Ok(u64::from_le_bytes(self.read_exact::<8>()?))
    }
}

/// Format a human-readable floor status label.
pub const fn active_floor_title(floor: u8) -> &'static str {
    floor_name(floor)
}
