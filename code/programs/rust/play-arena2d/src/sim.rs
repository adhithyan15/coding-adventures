//! # Pure-Integer 2D Wave Arena Simulation & Render-List Emitter (`play-arena2d`)
//!
//! Composes all seven merged Phase 3 2D engine bricks with **100% integer /
//! `Q24.8` fixed-point math** (zero floats), `#![forbid(unsafe_code)]`, and
//! zero panics:
//!
//! 1. **`game-render-list` (`GBL-057`)** — Simulation emits pure-integer
//!    [`DrawCommand`]s (`Clear`, `TileSpan`, `Line`, Y-sorted `Sprite`,
//!    `PushClip`/`FillRect`/`PopClip` HUD scissor) into a bounded [`RenderList`],
//!    finalizes [`FinalizedFrame`], and exposes its canonical SHA-256 digest.
//! 2. **`game-entity-handles`** — ABA-safe generational [`EntityAllocator`],
//!    dense [`SparseSet`] component storage, and deterministic [`TickScheduler`].
//! 3. **`game-grid-nav`** — Weighted A* (`NavAlgorithm::AStar`) and multi-goal
//!    Dijkstra distance fields around arena pillars, coolant, and hazards.
//! 4. **`physics2d-kinematic`** — Zero-gravity fixed-point `step_topdown_body`
//!    swept-AABB wall sliding and hazard conduit detection.
//! 5. **`camera2d-viewport`** — Pixel-snapped `320x180` camera tracking,
//!    deadzone, aim lookahead, world-bounds clamp, trauma shake, and parallax.
//! 6. **`game-anim-tick`** — Deterministic [`AnimBank`] + [`AnimStateMachine`]
//!    and [`AnimPlayer`] emitting frame-entry [`AnimEvent`] cues.
//! 7. **`game-replay-checkpoint`** — Deterministic `AR21` checkpoint encoding /
//!    decoding and FIPS 180-4 SHA-256 world state digests for Rewind.

use crate::arenas::{
    load_wave_layout, sync_collider_from_cells, sync_nav_from_cells, tile_id, wave_name,
    ArenaLayout, CellKind, SpawnKind, ARENA_CELLS, ARENA_COLS, ARENA_ROWS, TILE_PX, TILE_SUBPX,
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
use game_render_list::{
    DrawCommand, FinalizedFrame, IntRect, RenderError as RenderListError, RenderList,
};
use game_replay_checkpoint::{hash_bytes_sha256, ReplayError};
use physics2d_kinematic::{
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, TileColliderGrid,
};
use std::fmt;

/// Logical software framebuffer width in pixels (`320`).
pub const VIEWPORT_WIDTH_PX: u16 = 320;

/// Logical software framebuffer height in pixels (`180`).
pub const VIEWPORT_HEIGHT_PX: u16 = 180;

/// Hard entity capacity per arena wave (`96 <= MAX_ENTITIES`, `CWE-400`).
pub const MAX_WORLD_ENTITIES: usize = 96;

/// Maximum A* / Dijkstra node expansions per query (`2_048 <= MAX_EXPANSIONS`, `CWE-835`).
pub const MAX_NAV_EXPANSIONS: u32 = 2_048;

/// Maximum serialized checkpoint payload size in bytes (`24 KiB`).
pub const MAX_ARENA_CHECKPOINT_BYTES: usize = 24_576;

/// Checkpoint capture cadence in simulation ticks (`10`).
pub const CHECKPOINT_INTERVAL_TICKS: u64 = 10;

/// Bounded command capacity allocated for every [`RenderList`] (`4_096 <= 16_384`, `CWE-400`).
pub const MAX_RENDER_LIST_COMMANDS: usize = 4_096;

/// Bounded scissor clip stack depth for [`RenderList`] (`8 <= 32`, `CWE-400`).
pub const MAX_RENDER_LIST_CLIP_DEPTH: usize = 8;

/// RenderList layer indices in canonical ascending painter order.
pub const LAYER_CLEAR: i16 = -20;
/// Parallax cyber-grid backdrop layer.
pub const LAYER_BG_PARALLAX: i16 = -10;
/// Arena floor, coolant, hazard, and pillar tiles layer.
pub const LAYER_FLOOR_TILES: i16 = 0;
/// Sniper/boss laser telegraph lines and aim indicator layer.
pub const LAYER_TELEGRAPHS: i16 = 10;
/// Y-sorted entity sprite layer (`SortKey::y_sort = bottom_y_px`).
pub const LAYER_ENTITIES: i16 = 20;
/// Scissored top HUD overlay layer (`PushClip` / `FillRect` / `PopClip`).
pub const LAYER_HUD: i16 = 100;

/// Maximum generation bump allowed per slot on checkpoint restore (`CWE-835`).
const MAX_RESTORE_GEN_PER_SLOT: u32 = 4_096;

/// Checkpoint binary magic prefix (`b"AR21"`).
const CHECKPOINT_MAGIC: [u8; 4] = *b"AR21";

/// Button slot 0: move Up.
pub const BTN_UP: u8 = 0;
/// Button slot 1: move Down.
pub const BTN_DOWN: u8 = 1;
/// Button slot 2: move Left.
pub const BTN_LEFT: u8 = 2;
/// Button slot 3: move Right.
pub const BTN_RIGHT: u8 = 3;
/// Button slot 4: Fire plasma bolt(s).
pub const BTN_FIRE: u8 = 4;
/// Button slot 5: Burst Dash with brief invulnerability.
pub const BTN_DASH: u8 = 5;
/// Button slot 6: deterministic SHA-256 Rewind (`U` / `R` key).
pub const BTN_REWIND: u8 = 6;
/// Button slot 7: explicit aim vector provided in `axes[0..2]` (pointer or autopilot).
pub const BTN_AIM_VECTOR: u8 = 7;
/// Button slot 8: Quit session.
pub const BTN_QUIT: u8 = 8;

/// Axis slot 0: aim vector X delta in pixels (signed).
pub const AXIS_AIM_X: usize = 0;
/// Axis slot 1: aim vector Y delta in pixels (signed).
pub const AXIS_AIM_Y: usize = 1;

/// Sprite tile IDs used by `AnimFrame::sprite_tile`, `DrawCommand::Sprite`, and `sprite-oam`.
pub mod sprite_tile {
    /// Player mech idle frame 0.
    pub const PLAYER_IDLE_0: u16 = 0;
    /// Player mech move frame 1.
    pub const PLAYER_IDLE_1: u16 = 1;
    /// Player mech dash boost frame.
    pub const PLAYER_DASH: u16 = 2;
    /// Player mech hurt frame.
    pub const PLAYER_HURT: u16 = 3;
    /// Player mech victory pose.
    pub const PLAYER_VICTORY: u16 = 4;
    /// Chaser drone frame 0.
    pub const CHASER_0: u16 = 5;
    /// Chaser drone frame 1.
    pub const CHASER_1: u16 = 6;
    /// Dasher interceptor frame 0.
    pub const DASHER_0: u16 = 7;
    /// Dasher interceptor charge frame.
    pub const DASHER_CHARGE: u16 = 8;
    /// Sniper turret idle frame.
    pub const SNIPER_0: u16 = 9;
    /// Sniper turret aim/fire frame.
    pub const SNIPER_FIRE: u16 = 10;
    /// Core Overlord boss frame 0.
    pub const BOSS_0: u16 = 11;
    /// Core Overlord boss attack frame.
    pub const BOSS_FIRE: u16 = 12;
    /// Shield restoration pickup.
    pub const SHIELD_PICKUP: u16 = 13;
    /// Overdrive core pickup.
    pub const OVERDRIVE_PICKUP: u16 = 14;
    /// Player plasma bolt.
    pub const PLAYER_BOLT: u16 = 15;
    /// Enemy crimson bolt.
    pub const ENEMY_BOLT: u16 = 16;
    /// Hit spark frame 0.
    pub const SPARK_0: u16 = 17;
    /// Hit spark frame 1.
    pub const SPARK_1: u16 = 18;
}

/// Animation event tags emitted by `game-anim-tick`.
pub mod anim_event {
    /// Thruster / step cue.
    pub const STEP: u16 = 1;
    /// Sniper projectile release cue.
    pub const SNIPER_SHOOT: u16 = 2;
    /// Boss radial burst release cue.
    pub const BOSS_BURST: u16 = 3;
}

/// State IDs for player `AnimStateMachine`.
const PLAYER_ST_IDLE: StateId = 0;
const PLAYER_ST_MOVE: StateId = 1;
const PLAYER_ST_DASH: StateId = 2;
const PLAYER_ST_HURT: StateId = 3;
const PLAYER_ST_VICTORY: StateId = 4;

/// State IDs for dasher `AnimStateMachine`.
const DASHER_ST_IDLE: StateId = 0;
const DASHER_ST_CHARGE: StateId = 1;

/// State IDs for sniper `AnimStateMachine`.
const SNIPER_ST_IDLE: StateId = 0;
const SNIPER_ST_FIRE: StateId = 1;

/// State IDs for boss `AnimStateMachine`.
const BOSS_ST_IDLE: StateId = 0;
const BOSS_ST_FIRE: StateId = 1;
const BOSS_ST_HURT: StateId = 2;

/// Animation trigger IDs.
const TRIG_IDLE: TriggerId = 1;
const TRIG_MOVE: TriggerId = 2;
const TRIG_DASH: TriggerId = 3;
const TRIG_HURT: TriggerId = 4;
const TRIG_VICTORY: TriggerId = 5;
const TRIG_FIRE: TriggerId = 6;

/// Deterministic system IDs registered in `TickScheduler`.
const SYS_ANIM: u32 = 1;
const SYS_AI_FIELD: u32 = 2;
const SYS_ENEMY_ACT: u32 = 3;
const SYS_PROJECTILES: u32 = 4;
const SYS_SPARKS: u32 = 5;

/// Overall arena session outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GameStatus {
    /// Arena wave combat is active.
    Active = 0,
    /// All three waves including the Wave 3 Core Overlord boss cleared.
    Victory = 1,
    /// Player HP reached zero.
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
    /// Player cyber-mech.
    Player = 0,
    /// Pursuit chaser drone.
    Chaser = 1,
    /// Burst-dash interceptor.
    Dasher = 2,
    /// Long-range laser-telegraph sniper turret.
    Sniper = 3,
    /// Wave 3 Core Overlord boss.
    Boss = 4,
    /// Shield restoration pickup.
    ShieldPickup = 5,
    /// Rapid-fire overdrive core pickup.
    OverdrivePickup = 6,
    /// Player plasma bolt projectile.
    PlayerBolt = 7,
    /// Enemy crimson bolt projectile.
    EnemyBolt = 8,
    /// Ephemeral hit/explosion spark.
    Spark = 9,
}

impl EntityKind {
    const fn to_u8(self) -> u8 {
        self as u8
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Player),
            1 => Some(Self::Chaser),
            2 => Some(Self::Dasher),
            3 => Some(Self::Sniper),
            4 => Some(Self::Boss),
            5 => Some(Self::ShieldPickup),
            6 => Some(Self::OverdrivePickup),
            7 => Some(Self::PlayerBolt),
            8 => Some(Self::EnemyBolt),
            9 => Some(Self::Spark),
            _ => None,
        }
    }

    /// True if this entity is a hostile wave combatant.
    pub const fn is_enemy(self) -> bool {
        matches!(
            self,
            Self::Chaser | Self::Dasher | Self::Sniper | Self::Boss
        )
    }

    /// ASCII character used to display this entity on the terminal arena board.
    pub const fn ascii_char(self) -> char {
        match self {
            Self::Player => '@',
            Self::Chaser => 'c',
            Self::Dasher => 'd',
            Self::Sniper => 'n',
            Self::Boss => 'B',
            Self::ShieldPickup => 'S',
            Self::OverdrivePickup => '*',
            Self::PlayerBolt => '+',
            Self::EnemyBolt => 'o',
            Self::Spark => 'x',
        }
    }
}

/// Combat statistics stored in `SparseSet<FighterStats>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FighterStats {
    /// Current hit points.
    pub hp: u16,
    /// Maximum hit points.
    pub max_hp: u16,
    /// Contact / primary attack damage.
    pub attack: u16,
    /// Remaining weapon / ability cooldown ticks.
    pub cooldown: u16,
    /// Remaining invulnerability ticks after damage or dash.
    pub invuln: u16,
    /// Remaining burst/telegraph phase ticks (dasher charge or sniper telegraph).
    pub phase_ticks: u16,
    /// Aim/facing vector X in pixels (`-16..=16` scaled or unit `-1..=1`).
    pub aim_x: i16,
    /// Aim/facing vector Y in pixels.
    pub aim_y: i16,
}

/// Pickup metadata stored in `SparseSet<PickupData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickupData {
    /// Score granted when collected.
    pub score_value: u32,
    /// HP restored (for Shield pickups).
    pub heal_amount: u16,
    /// Shield points granted (for Shield pickups).
    pub shield_amount: u16,
    /// Overdrive duration ticks granted (for Overdrive pickups).
    pub overdrive_ticks: u16,
}

/// Projectile velocity & lifetime stored in `SparseSet<ProjectileData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectileData {
    /// Subpixel velocity X per tick.
    pub vx_subpx: i32,
    /// Subpixel velocity Y per tick.
    pub vy_subpx: i32,
    /// Damage dealt on impact.
    pub damage: u16,
    /// Remaining lifetime in ticks.
    pub ttl: u16,
}

/// Ephemeral hit spark stored in `SparseSet<SparkData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparkData {
    /// Remaining lifetime in ticks.
    pub ttl: u16,
}

/// Active laser telegraph beam emitted as `DrawCommand::Line` before firing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TelegraphData {
    /// Target world X in `Q24.8` subpixels.
    pub target_x_subpx: i32,
    /// Target world Y in `Q24.8` subpixels.
    pub target_y_subpx: i32,
    /// Remaining telegraph countdown ticks (`0` = inactive).
    pub ticks_left: u16,
}

/// Per-entity animation player paired with its finite state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityAnim {
    /// State machine routing triggers and `on_finish_state` auto-transitions.
    pub sm: AnimStateMachine,
    /// Zero-alloc clip playback cursor.
    pub player: AnimPlayer,
}

/// Shared clip IDs inside [`ArenaAnimBank`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipIds {
    /// Player idle clip.
    pub player_idle: ClipId,
    /// Player move clip.
    pub player_move: ClipId,
    /// Player dash clip (`OnceHold`).
    pub player_dash: ClipId,
    /// Player hurt clip (`OnceHold`).
    pub player_hurt: ClipId,
    /// Player victory clip.
    pub player_victory: ClipId,
    /// Chaser drone clip.
    pub chaser: ClipId,
    /// Dasher idle clip.
    pub dasher_idle: ClipId,
    /// Dasher burst clip (`OnceHold`).
    pub dasher_charge: ClipId,
    /// Sniper idle clip.
    pub sniper_idle: ClipId,
    /// Sniper fire clip (`OnceHold`).
    pub sniper_fire: ClipId,
    /// Boss idle clip.
    pub boss_idle: ClipId,
    /// Boss fire clip (`OnceHold`).
    pub boss_fire: ClipId,
    /// Boss hurt clip (`OnceHold`).
    pub boss_hurt: ClipId,
    /// Shield pickup clip.
    pub shield_pickup: ClipId,
    /// Overdrive pickup clip.
    pub overdrive_pickup: ClipId,
    /// Player bolt clip.
    pub player_bolt: ClipId,
    /// Enemy bolt clip.
    pub enemy_bolt: ClipId,
    /// Hit spark clip (`OnceHold`).
    pub spark: ClipId,
}

/// Immutable shared `game-anim-tick::AnimBank` for all arena entities.
#[derive(Debug, Clone)]
pub struct ArenaAnimBank {
    /// Underlying bounded clip bank.
    pub bank: AnimBank,
    /// Named clip indices.
    pub clips: ClipIds,
}

impl ArenaAnimBank {
    /// Build and validate the deterministic arena animation clip library.
    pub fn build() -> Result<Self, ArenaSimError> {
        let mut bank = AnimBank::with_capacity(32, 64)?;
        let no_box = AnimBox::new(0, 0, 0, 0);

        let player_idle = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::PLAYER_IDLE_0,
                    16,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::PLAYER_IDLE_1,
                    16,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let player_move = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::PLAYER_IDLE_0,
                    6,
                    0,
                    0,
                    false,
                    false,
                    anim_event::STEP,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::PLAYER_IDLE_1,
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

        let player_dash = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::PLAYER_DASH,
                10,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let player_hurt = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::PLAYER_HURT,
                    8,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::PLAYER_IDLE_0,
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

        let player_victory = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::PLAYER_VICTORY,
                    12,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::PLAYER_IDLE_0,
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

        let chaser = bank.add_clip(
            LoopMode::PingPong,
            &[
                AnimFrame::new(
                    sprite_tile::CHASER_0,
                    10,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::CHASER_1,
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

        let dasher_idle = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::DASHER_0,
                12,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let dasher_charge = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::DASHER_CHARGE,
                12,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let sniper_idle = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::SNIPER_0,
                16,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let sniper_fire = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::SNIPER_0,
                    3,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SNIPER_FIRE,
                    8,
                    0,
                    0,
                    false,
                    false,
                    anim_event::SNIPER_SHOOT,
                    no_box,
                )?,
            ],
        )?;

        let boss_idle = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    12,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    12,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        let boss_fire = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::BOSS_0,
                    3,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::BOSS_FIRE,
                    9,
                    0,
                    0,
                    false,
                    false,
                    anim_event::BOSS_BURST,
                    no_box,
                )?,
            ],
        )?;

        let boss_hurt = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::PLAYER_HURT,
                6,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let shield_pickup = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::SHIELD_PICKUP,
                    14,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SHIELD_PICKUP,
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

        let overdrive_pickup = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::OVERDRIVE_PICKUP,
                    10,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::OVERDRIVE_PICKUP,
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

        let player_bolt = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::PLAYER_BOLT,
                8,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let enemy_bolt = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::ENEMY_BOLT,
                8,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;

        let spark = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::SPARK_0,
                    6,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SPARK_1,
                    6,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;

        Ok(Self {
            bank,
            clips: ClipIds {
                player_idle,
                player_move,
                player_dash,
                player_hurt,
                player_victory,
                chaser,
                dasher_idle,
                dasher_charge,
                sniper_idle,
                sniper_fire,
                boss_idle,
                boss_fire,
                boss_hurt,
                shield_pickup,
                overdrive_pickup,
                player_bolt,
                enemy_bolt,
                spark,
            },
        })
    }

    fn build_state_machine(
        &self,
        kind: EntityKind,
        initial_state: StateId,
    ) -> Result<AnimStateMachine, ArenaSimError> {
        match kind {
            EntityKind::Player => {
                let states = [
                    AnimStateSpec::new(self.clips.player_idle, None),
                    AnimStateSpec::new(self.clips.player_move, None),
                    AnimStateSpec::new(self.clips.player_dash, Some(PLAYER_ST_IDLE)),
                    AnimStateSpec::new(self.clips.player_hurt, Some(PLAYER_ST_IDLE)),
                    AnimStateSpec::new(self.clips.player_victory, None),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    PLAYER_ST_IDLE,
                    TRIG_MOVE,
                    PLAYER_ST_MOVE,
                    self.clips.player_move,
                    false,
                )?;
                sm.add_transition(
                    &self.bank,
                    PLAYER_ST_MOVE,
                    TRIG_IDLE,
                    PLAYER_ST_IDLE,
                    self.clips.player_idle,
                    false,
                )?;
                for src in [PLAYER_ST_IDLE, PLAYER_ST_MOVE] {
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_DASH,
                        PLAYER_ST_DASH,
                        self.clips.player_dash,
                        true,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_HURT,
                        PLAYER_ST_HURT,
                        self.clips.player_hurt,
                        true,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_VICTORY,
                        PLAYER_ST_VICTORY,
                        self.clips.player_victory,
                        false,
                    )?;
                }
                Ok(sm)
            }
            EntityKind::Dasher => {
                let states = [
                    AnimStateSpec::new(self.clips.dasher_idle, None),
                    AnimStateSpec::new(self.clips.dasher_charge, Some(DASHER_ST_IDLE)),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    DASHER_ST_IDLE,
                    TRIG_DASH,
                    DASHER_ST_CHARGE,
                    self.clips.dasher_charge,
                    true,
                )?;
                Ok(sm)
            }
            EntityKind::Sniper => {
                let states = [
                    AnimStateSpec::new(self.clips.sniper_idle, None),
                    AnimStateSpec::new(self.clips.sniper_fire, Some(SNIPER_ST_IDLE)),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    SNIPER_ST_IDLE,
                    TRIG_FIRE,
                    SNIPER_ST_FIRE,
                    self.clips.sniper_fire,
                    true,
                )?;
                Ok(sm)
            }
            EntityKind::Boss => {
                let states = [
                    AnimStateSpec::new(self.clips.boss_idle, None),
                    AnimStateSpec::new(self.clips.boss_fire, Some(BOSS_ST_IDLE)),
                    AnimStateSpec::new(self.clips.boss_hurt, Some(BOSS_ST_IDLE)),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    BOSS_ST_IDLE,
                    TRIG_FIRE,
                    BOSS_ST_FIRE,
                    self.clips.boss_fire,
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
            EntityKind::Chaser => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.chaser, None)],
                0,
            )?),
            EntityKind::ShieldPickup => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.shield_pickup, None)],
                0,
            )?),
            EntityKind::OverdrivePickup => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.overdrive_pickup, None)],
                0,
            )?),
            EntityKind::PlayerBolt => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.player_bolt, None)],
                0,
            )?),
            EntityKind::EnemyBolt => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.enemy_bolt, None)],
                0,
            )?),
            EntityKind::Spark => Ok(AnimStateMachine::new(
                &self.bank,
                &[AnimStateSpec::new(self.clips.spark, None)],
                0,
            )?),
        }
    }

    fn spawn_anim(&self, kind: EntityKind) -> Result<EntityAnim, ArenaSimError> {
        let sm = self.build_state_machine(kind, 0)?;
        let player = sm.sync_player(&self.bank)?;
        Ok(EntityAnim { sm, player })
    }
}

/// Typed errors raised by the arena simulation, render-list emitter, or checkpoint codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArenaSimError {
    /// Invalid arena wave number (`1..=3`).
    InvalidWave(u8),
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
    /// `game-render-list` error.
    RenderList(RenderListError),
    /// `game-replay-checkpoint` error.
    Replay(ReplayError),
    /// `arcade-sfx` error.
    Sfx(SfxError),
    /// Checkpoint payload is truncated, malformed, or out of domain bounds (`CWE-20` / `CWE-345`).
    CorruptCheckpoint(&'static str),
    /// Caller checkpoint buffer is too small.
    CheckpointBufferTooSmall,
}

impl fmt::Display for ArenaSimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWave(w) => write!(f, "invalid wave {w} (expected 1..=3)"),
            Self::Entity(e) => write!(f, "entity error: {e}"),
            Self::Nav(e) => write!(f, "nav error: {e}"),
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Camera(e) => write!(f, "camera error: {e}"),
            Self::Anim(e) => write!(f, "anim error: {e}"),
            Self::RenderList(e) => write!(f, "render-list error: {e}"),
            Self::Replay(e) => write!(f, "replay/checkpoint error: {e}"),
            Self::Sfx(e) => write!(f, "sfx error: {e}"),
            Self::CorruptCheckpoint(msg) => write!(f, "corrupt checkpoint: {msg}"),
            Self::CheckpointBufferTooSmall => write!(f, "checkpoint buffer too small"),
        }
    }
}

impl std::error::Error for ArenaSimError {}

impl From<EntityError> for ArenaSimError {
    fn from(v: EntityError) -> Self {
        Self::Entity(v)
    }
}
impl From<NavError> for ArenaSimError {
    fn from(v: NavError) -> Self {
        Self::Nav(v)
    }
}
impl From<PhysicsError> for ArenaSimError {
    fn from(v: PhysicsError) -> Self {
        Self::Physics(v)
    }
}
impl From<CameraError> for ArenaSimError {
    fn from(v: CameraError) -> Self {
        Self::Camera(v)
    }
}
impl From<AnimError> for ArenaSimError {
    fn from(v: AnimError) -> Self {
        Self::Anim(v)
    }
}
impl From<RenderListError> for ArenaSimError {
    fn from(v: RenderListError) -> Self {
        Self::RenderList(v)
    }
}
impl From<ReplayError> for ArenaSimError {
    fn from(v: ReplayError) -> Self {
        Self::Replay(v)
    }
}
impl From<SfxError> for ArenaSimError {
    fn from(v: SfxError) -> Self {
        Self::Sfx(v)
    }
}

/// Pure-integer deterministic world state of `play-arena2d`.
#[derive(Debug, Clone)]
pub struct ArenaWorld {
    /// Active wave (`1..=3`).
    pub wave: u8,
    /// Current wave arena terrain grid (`24 x 16`).
    pub cells: [CellKind; ARENA_CELLS],
    /// Weighted `game-grid-nav` navigation grid.
    pub nav: NavGrid,
    /// Reusable zero-alloc `NavScratch`.
    pub nav_scratch: NavScratch,
    /// Precomputed Dijkstra distance field from player (`ARENA_CELLS`).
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
    pub combat: SparseSet<FighterStats>,
    /// Animation state machine + player sparse set.
    pub anims: SparseSet<EntityAnim>,
    /// Pickup metadata sparse set.
    pub pickups: SparseSet<PickupData>,
    /// Projectile sparse set.
    pub projectiles: SparseSet<ProjectileData>,
    /// Hit spark sparse set.
    pub sparks: SparseSet<SparkData>,
    /// Laser telegraph beam sparse set.
    pub telegraphs: SparseSet<TelegraphData>,
    /// Deterministic system scheduler.
    pub scheduler: TickScheduler,
    /// Player entity handle.
    pub player_id: EntityId,
    /// Current simulation tick counter (rolls back on Rewind).
    pub sim_tick: u64,
    /// Deterministic SplitMix64 PRNG state.
    pub rng_state: u64,
    /// Active shield points absorbing hits before HP.
    pub shield: u16,
    /// Remaining overdrive rapid-fire ticks.
    pub overdrive_ticks: u16,
    /// Remaining active dash ticks.
    pub dash_ticks: u16,
    /// Remaining dash cooldown ticks.
    pub dash_cooldown: u16,
    /// Cumulative arena score.
    pub score: u32,
    /// Enemies defeated across run.
    pub enemies_defeated: u32,
    /// Current session outcome.
    pub status: GameStatus,
    /// Previous frame button mask for edge-triggered actions.
    pub prev_buttons: u64,
}

impl ArenaWorld {
    /// Construct and initialize a new [`ArenaWorld`] on `wave` (`1..=3`) with `seed`.
    pub fn new(wave: u8, seed: u64, bank: &ArenaAnimBank) -> Result<Self, ArenaSimError> {
        let layout = load_wave_layout(wave).ok_or(ArenaSimError::InvalidWave(wave))?;
        let nav = NavGrid::new(ARENA_COLS, ARENA_ROWS, 1)?;
        let nav_scratch = NavScratch::for_grid(ARENA_COLS, ARENA_ROWS)?;
        let distance_field = vec![UNREACHABLE_DISTANCE; ARENA_CELLS];
        let collider = TileColliderGrid::new(ARENA_COLS, ARENA_ROWS, TILE_SUBPX)?;

        let viewport = ViewportRect::new(VIEWPORT_WIDTH_PX, VIEWPORT_HEIGHT_PX)?;
        let bounds = WorldBounds::from_pixels(
            0,
            0,
            i32::from(ARENA_COLS) * i32::from(TILE_PX),
            i32::from(ARENA_ROWS) * i32::from(TILE_PX),
        )?;
        let cam_cfg = CameraConfig::new(
            viewport,
            bounds,
            28 * SUBPX_PER_PX,
            20 * SUBPX_PER_PX,
            12 * SUBPX_PER_PX,
            12 * SUBPX_PER_PX,
            1,
            3,
            4,
            4096,
        )?;
        let camera = Camera2D::new(cam_cfg, seed)?;
        let parallax = ParallaxLayer::new(
            1,
            2,
            1,
            2,
            u32::from(ARENA_COLS) * u32::from(TILE_PX),
            u32::from(ARENA_ROWS) * u32::from(TILE_PX),
        )?;

        let mut scheduler = TickScheduler::with_capacity(16)?;
        scheduler.register_system(SYS_ANIM, 0, 0, 1, 0)?;
        scheduler.register_system(SYS_AI_FIELD, 1, 0, 3, 0)?;
        scheduler.register_system(SYS_ENEMY_ACT, 1, 1, 1, 0)?;
        scheduler.register_system(SYS_PROJECTILES, 2, 0, 1, 0)?;
        scheduler.register_system(SYS_SPARKS, 3, 0, 1, 0)?;

        let mut world = Self {
            wave,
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
            projectiles: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            sparks: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            telegraphs: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            scheduler,
            player_id: EntityId::new(0, INITIAL_GENERATION)?,
            sim_tick: 0,
            rng_state: seed ^ 0x9E37_79B9_7F4A_7C15,
            shield: 2,
            overdrive_ticks: 0,
            dash_ticks: 0,
            dash_cooldown: 0,
            score: 0,
            enemies_defeated: 0,
            status: GameStatus::Active,
            prev_buttons: 0,
        };

        world.populate_wave(&layout, bank, None)?;
        Ok(world)
    }

    fn populate_wave(
        &mut self,
        layout: &ArenaLayout,
        bank: &ArenaAnimBank,
        carry_player: Option<(u16, u16, u16, u32)>,
    ) -> Result<(), ArenaSimError> {
        self.wave = layout.wave;
        self.cells = layout.cells;
        sync_nav_from_cells(&self.cells, &mut self.nav)?;
        sync_collider_from_cells(&self.cells, &mut self.collider)?;

        self.entities.clear_reset();
        self.kinds.clear();
        self.bodies.clear();
        self.combat.clear();
        self.anims.clear();
        self.pickups.clear();
        self.projectiles.clear();
        self.sparks.clear();
        self.telegraphs.clear();
        self.dash_ticks = 0;
        self.dash_cooldown = 0;

        let (hp, max_hp, shield, score) = carry_player.unwrap_or((12, 12, 2, 0));
        self.shield = shield;
        self.score = score;

        let px = i32::from(layout.player_start.x) * TILE_SUBPX + 2 * SUBPX_PER_PX;
        let py = i32::from(layout.player_start.y) * TILE_SUBPX + 2 * SUBPX_PER_PX;
        let player_id = self.entities.spawn()?;
        self.kinds
            .insert_alive(&self.entities, player_id, EntityKind::Player)?;
        self.bodies.insert_alive(
            &self.entities,
            player_id,
            KinematicBody2D::new(px, py, 12 * SUBPX_PER_PX, 12 * SUBPX_PER_PX)?,
        )?;
        self.combat.insert_alive(
            &self.entities,
            player_id,
            FighterStats {
                hp,
                max_hp,
                attack: 1,
                cooldown: 0,
                invuln: 0,
                phase_ticks: 0,
                aim_x: 1,
                aim_y: 0,
            },
        )?;
        self.anims.insert_alive(
            &self.entities,
            player_id,
            bank.spawn_anim(EntityKind::Player)?,
        )?;
        self.player_id = player_id;

        for spawn in &layout.spawns {
            self.spawn_wave_entity(*spawn, bank)?;
        }

        self.camera
            .snap_to_target(px + 6 * SUBPX_PER_PX, py + 6 * SUBPX_PER_PX);
        let _ = self.nav.compute_distance_field_into(
            &[layout.player_start],
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut self.nav_scratch,
            &mut self.distance_field,
        )?;

        Ok(())
    }

    fn spawn_wave_entity(
        &mut self,
        spawn: crate::arenas::ArenaSpawn,
        bank: &ArenaAnimBank,
    ) -> Result<EntityId, ArenaSimError> {
        let id = self.entities.spawn()?;
        let base_x = i32::from(spawn.coord.x) * TILE_SUBPX;
        let base_y = i32::from(spawn.coord.y) * TILE_SUBPX;
        let kind = match spawn.kind {
            SpawnKind::Chaser => EntityKind::Chaser,
            SpawnKind::Dasher => EntityKind::Dasher,
            SpawnKind::Sniper => EntityKind::Sniper,
            SpawnKind::Boss => EntityKind::Boss,
            SpawnKind::ShieldPickup => EntityKind::ShieldPickup,
            SpawnKind::OverdrivePickup => EntityKind::OverdrivePickup,
        };
        self.kinds.insert_alive(&self.entities, id, kind)?;
        self.anims
            .insert_alive(&self.entities, id, bank.spawn_anim(kind)?)?;

        match spawn.kind {
            SpawnKind::Chaser => {
                let hp = if self.wave >= 2 { 4 } else { 3 };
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
                    FighterStats {
                        hp,
                        max_hp: hp,
                        attack: 1,
                        cooldown: 0,
                        invuln: 0,
                        phase_ticks: 0,
                        aim_x: -1,
                        aim_y: 0,
                    },
                )?;
            }
            SpawnKind::Dasher => {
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
                    FighterStats {
                        hp: 3,
                        max_hp: 3,
                        attack: 1,
                        cooldown: 36,
                        invuln: 0,
                        phase_ticks: 0,
                        aim_x: -1,
                        aim_y: 0,
                    },
                )?;
            }
            SpawnKind::Sniper => {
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
                    FighterStats {
                        hp: 4,
                        max_hp: 4,
                        attack: 2,
                        cooldown: 30,
                        invuln: 0,
                        phase_ticks: 0,
                        aim_x: -1,
                        aim_y: 0,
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
                    FighterStats {
                        hp: 16,
                        max_hp: 16,
                        attack: 2,
                        cooldown: 28,
                        invuln: 0,
                        phase_ticks: 0,
                        aim_x: -1,
                        aim_y: 0,
                    },
                )?;
            }
            SpawnKind::ShieldPickup => {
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
                        score_value: 75,
                        heal_amount: 3,
                        shield_amount: 2,
                        overdrive_ticks: 0,
                    },
                )?;
            }
            SpawnKind::OverdrivePickup => {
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
                        score_value: 100,
                        heal_amount: 0,
                        shield_amount: 0,
                        overdrive_ticks: 240,
                    },
                )?;
            }
        }
        Ok(id)
    }

    /// Return the player's current grid tile `(tx, ty)` clamped inside arena bounds.
    pub fn player_tile(&self) -> NavCoord {
        if let Some(body) = self.bodies.get(self.player_id) {
            body_center_tile(body)
        } else {
            NavCoord::new(1, 1)
        }
    }

    /// Return `(hp, max_hp)` of the player.
    pub fn player_hp(&self) -> (u16, u16) {
        if let Some(c) = self.combat.get(self.player_id) {
            (c.hp, c.max_hp)
        } else {
            (0, 12)
        }
    }

    /// Count living hostile enemies in the current wave.
    pub fn active_enemy_count(&self) -> usize {
        self.kinds.iter().filter(|&&(_, k)| k.is_enemy()).count()
    }

    /// Emit strictly pure-integer [`DrawCommand`]s into `list` and finalize the
    /// [`FinalizedFrame`] (`game-render-list` `GBL-057`), keeping simulation output
    /// completely decoupled from host rasterization.
    pub fn emit_render_list<'a>(
        &self,
        list: &'a mut RenderList,
        bank: &ArenaAnimBank,
    ) -> Result<FinalizedFrame<'a>, ArenaSimError> {
        list.begin_frame(self.sim_tick, VIEWPORT_WIDTH_PX, VIEWPORT_HEIGHT_PX)?;

        let clear_rgba = match self.wave {
            2 => 0x0A16_20FF,
            3 => 0x1A0B_1CFF,
            _ => 0x0B0E_1BFF,
        };
        list.submit_clear(LAYER_CLEAR, 0, clear_rgba)?;

        let bank_idx = match self.wave {
            2 => 1_u8,
            3 => 2_u8,
            _ => 0_u8,
        };

        // Parallax cyber-grid backdrop spans using `camera2d-viewport`.
        let (par_x, par_y) = self
            .camera
            .parallax_scroll_px(&self.parallax)
            .unwrap_or((0, 0));
        let off_x = par_x.rem_euclid(i64::from(TILE_PX)) as i32;
        let off_y = par_y.rem_euclid(i64::from(TILE_PX)) as i32;
        let cols_vis = (i32::from(VIEWPORT_WIDTH_PX) / i32::from(TILE_PX)) + 2;
        let rows_vis = (i32::from(VIEWPORT_HEIGHT_PX) / i32::from(TILE_PX)) + 2;
        for gy in 0..rows_vis {
            for gx in 0..cols_vis {
                list.submit(
                    LAYER_BG_PARALLAX,
                    0,
                    DrawCommand::TileSpan {
                        tileset_id: 0,
                        tile_index: tile_id::BG_GRID,
                        dst_x: gx * i32::from(TILE_PX) - off_x,
                        dst_y: gy * i32::from(TILE_PX) - off_y,
                        width: TILE_PX,
                        height: TILE_PX,
                        flip_flags: 0,
                        palette_bank: bank_idx,
                    },
                )?;
            }
        }

        // Visible arena floor, coolant, hazard, and pillar tiles.
        let vis_range = self.camera.visible_tile_range(
            TILE_PX,
            TILE_PX,
            u32::from(ARENA_COLS),
            u32::from(ARENA_ROWS),
            1,
        )?;
        for ty in vis_range.min_ty..vis_range.max_ty {
            for tx in vis_range.min_tx..vis_range.max_tx {
                let idx = (ty as usize) * usize::from(ARENA_COLS) + (tx as usize);
                if let Some(&cell) = self.cells.get(idx) {
                    let tcell = cell.to_tile_cell(self.wave);
                    let (sx, sy) = self
                        .camera
                        .world_to_screen_px((tx as i32) * TILE_SUBPX, (ty as i32) * TILE_SUBPX);
                    list.submit(
                        LAYER_FLOOR_TILES,
                        ty as i32,
                        DrawCommand::TileSpan {
                            tileset_id: 0,
                            tile_index: tcell.tile_id,
                            dst_x: sx,
                            dst_y: sy,
                            width: TILE_PX,
                            height: TILE_PX,
                            flip_flags: 0,
                            palette_bank: tcell.palette_bank,
                        },
                    )?;
                }
            }
        }

        // Sniper & Boss laser telegraph lines (`DrawCommand::Line`) + player aim reticle line.
        for &(eid, tele) in self.telegraphs.iter() {
            if tele.ticks_left == 0 {
                continue;
            }
            let Some(eb) = self.bodies.get(eid) else {
                continue;
            };
            let (x0, y0) = self
                .camera
                .world_to_screen_px(eb.x + eb.w / 2, eb.y + eb.h / 2);
            let (x1, y1) = self
                .camera
                .world_to_screen_px(tele.target_x_subpx, tele.target_y_subpx);
            let line_color = if tele.ticks_left <= 6 {
                0xFF28_40FF
            } else {
                0xFF9E_30FF
            };
            list.line(LAYER_TELEGRAPHS, y0, x0, y0, x1, y1, line_color)?;
        }

        if let (Some(pb), Some(pc)) = (
            self.bodies.get(self.player_id),
            self.combat.get(self.player_id),
        ) {
            let (px, py) = self
                .camera
                .world_to_screen_px(pb.x + pb.w / 2, pb.y + pb.h / 2);
            let (dx, dy) = normalize_aim_px(pc.aim_x, pc.aim_y, 18);
            let reticle_color = if self.overdrive_ticks > 0 {
                0xFFE0_40FF
            } else {
                0x48E8_FFFF
            };
            list.line(
                LAYER_TELEGRAPHS,
                py,
                px,
                py,
                px + dx,
                py + dy,
                reticle_color,
            )?;
        }

        // Entities emitted as Y-sorted `DrawCommand::Sprite` (`SortKey::y_sort`).
        for &(eid, kind) in self.kinds.iter() {
            let Some(body) = self.bodies.get(eid) else {
                continue;
            };
            let (mut sx, mut sy) = self.camera.world_to_screen_px(body.x, body.y);
            let (frame_index, flip_x, flip_y, ox, oy) = if let Some(anim) = self.anims.get(eid) {
                if let Ok(frame) = anim.player.current_frame(&bank.bank) {
                    (
                        frame.sprite_tile,
                        frame.flip_x,
                        frame.flip_y,
                        i32::from(frame.offset_x_px),
                        i32::from(frame.offset_y_px),
                    )
                } else {
                    (sprite_tile::PLAYER_IDLE_0, false, false, 0, 0)
                }
            } else {
                (sprite_tile::PLAYER_IDLE_0, false, false, 0, 0)
            };
            sx = sx.saturating_add(ox);
            sy = sy.saturating_add(oy);
            if sx < -32
                || sy < -32
                || sx > i32::from(VIEWPORT_WIDTH_PX) + 32
                || sy > i32::from(VIEWPORT_HEIGHT_PX) + 32
            {
                continue;
            }

            let flip_flags = u8::from(flip_x) | (u8::from(flip_y) << 1);
            let palette_bank = match kind {
                EntityKind::Player => 0,
                EntityKind::Chaser => 1,
                EntityKind::Dasher | EntityKind::Sniper => 2,
                EntityKind::Boss => 3,
                EntityKind::ShieldPickup
                | EntityKind::OverdrivePickup
                | EntityKind::PlayerBolt
                | EntityKind::EnemyBolt
                | EntityKind::Spark => 4,
            };
            let tint_rgba = if kind == EntityKind::Player && self.overdrive_ticks > 0 {
                0xFFE8_90FF
            } else if kind == EntityKind::Player && self.dash_ticks > 0 {
                0x90FF_FFFF
            } else {
                0xFFFF_FFFF
            };
            let y_sort = (body.y + body.h) / SUBPX_PER_PX;
            list.submit(
                LAYER_ENTITIES,
                y_sort,
                DrawCommand::Sprite {
                    sheet_id: 0,
                    frame_index,
                    dst_x: sx,
                    dst_y: sy,
                    width: TILE_PX,
                    height: TILE_PX,
                    flip_flags,
                    palette_bank,
                    tint_rgba,
                },
            )?;
        }

        // Scissored HUD bar (`PushClip` -> `FillRect` -> `PopClip`).
        list.push_clip(LAYER_HUD, 0, IntRect::new(0, 0, VIEWPORT_WIDTH_PX, 12))?;
        list.fill_rect(
            LAYER_HUD,
            0,
            IntRect::new(0, 0, VIEWPORT_WIDTH_PX, 12),
            0x0D10_1EFF,
        )?;

        let (hp, max_hp) = self.player_hp();
        let blocks = usize::from(max_hp.min(16));
        for i in 0..blocks {
            let color = if i < usize::from(hp) {
                0x3CE0_78FF
            } else {
                0x3820_28FF
            };
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(4 + (i as i32) * 6, 3, 4, 6),
                color,
            )?;
        }

        // Shield pips (cyan) after HP bar.
        for s in 0..usize::from(self.shield.min(6)) {
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(106 + (s as i32) * 6, 3, 4, 6),
                0x48E8_FFFF,
            )?;
        }

        // Overdrive meter bar (gold) in center-right HUD.
        if self.overdrive_ticks > 0 {
            let bar_w = ((u32::from(self.overdrive_ticks.min(240)) * 40) / 240).max(2) as u16;
            list.fill_rect(LAYER_HUD, 0, IntRect::new(160, 4, bar_w, 4), 0xFFD0_38FF)?;
        }

        // Wave indicator pips (right side).
        for w in 0..3_usize {
            let active = w < usize::from(self.wave);
            let color = if active { 0xE860_FFFF } else { 0x3428_44FF };
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(i32::from(VIEWPORT_WIDTH_PX) - 26 + (w as i32) * 7, 3, 5, 6),
                color,
            )?;
        }

        // Boss HP bar on Wave 3 if boss is alive.
        for &(eid, kind) in self.kinds.iter() {
            if kind == EntityKind::Boss {
                if let Some(bc) = self.combat.get(eid) {
                    let max_b = u32::from(bc.max_hp.max(1));
                    let fill_w = ((u32::from(bc.hp) * 64) / max_b) as u16;
                    list.fill_rect(LAYER_HUD, 0, IntRect::new(212, 3, 64, 6), 0x4014_20FF)?;
                    if fill_w > 0 {
                        list.fill_rect(LAYER_HUD, 0, IntRect::new(212, 3, fill_w, 6), 0xFF38_58FF)?;
                    }
                }
                break;
            }
        }

        list.pop_clip(LAYER_HUD, 0)?;

        Ok(list.finalize()?)
    }

    /// Advance the wave arena simulation by one fixed simulation tick.
    pub fn step_tick(
        &mut self,
        action: &ActionFrame,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        if self.status != GameStatus::Active {
            self.prev_buttons = action.held_buttons;
            return Ok(());
        }

        self.sim_tick = self.sim_tick.saturating_add(1);
        let rising = action.held_buttons & !self.prev_buttons;

        self.overdrive_ticks = self.overdrive_ticks.saturating_sub(1);
        self.dash_ticks = self.dash_ticks.saturating_sub(1);
        self.dash_cooldown = self.dash_cooldown.saturating_sub(1);

        // 1. Player movement & dash.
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

        if (rising & (1_u64 << BTN_DASH)) != 0 && self.dash_cooldown == 0 {
            self.dash_ticks = 8;
            self.dash_cooldown = 36;
            if let Some(pc) = self.combat.get_mut(self.player_id) {
                pc.invuln = pc.invuln.max(10);
            }
            if let Some(anim) = self.anims.get_mut(self.player_id) {
                let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_DASH)?;
            }
            self.camera.add_trauma(8_000);
            trigger_sfx_custom(sfx, sfx_dash())?;
        }

        let player_tile_before = self.player_tile();
        let on_coolant = self.cell_at(player_tile_before) == Some(CellKind::Coolant);
        let move_speed = if self.dash_ticks > 0 {
            1_152
        } else if on_coolant {
            320
        } else {
            640
        };
        let dash_input_x = if self.dash_ticks > 0 && move_x == 0 && move_y == 0 {
            self.combat
                .get(self.player_id)
                .map(|c| c.aim_x.signum() as i8)
                .unwrap_or(1)
        } else {
            move_x
        };
        let dash_input_y = if self.dash_ticks > 0 && move_x == 0 && move_y == 0 {
            self.combat
                .get(self.player_id)
                .map(|c| c.aim_y.signum() as i8)
                .unwrap_or(0)
        } else {
            move_y
        };

        let player_phys_cfg = KinematicConfig {
            gravity_subpx: 0,
            max_fall_speed_subpx: 0,
            max_move_speed_subpx: move_speed,
            accel_ground_subpx: 384,
            accel_air_subpx: 384,
            friction_ground_subpx: 320,
            jump_speed_subpx: 0,
            jump_cut_num: 1,
            jump_cut_den: 2,
            coyote_window_ticks: 0,
            jump_buffer_window_ticks: 0,
            wall_slide_max_fall_subpx: 0,
            max_substeps: 8,
            clamp_to_world: true,
        };

        let mut contacts = physics2d_kinematic::StepContacts::default();
        if let Some(pb) = self.bodies.get_mut(self.player_id) {
            contacts = self.collider.step_topdown_body(
                pb,
                &player_phys_cfg,
                KinematicInput {
                    move_x: dash_input_x,
                    move_y: dash_input_y,
                    jump_pressed: false,
                    jump_held: false,
                    drop_through: false,
                },
            )?;
        }

        // Update aim direction from explicit axis vector or movement facing.
        let explicit_aim = (action.held_buttons & (1_u64 << BTN_AIM_VECTOR)) != 0
            && (action.axes[AXIS_AIM_X] != 0 || action.axes[AXIS_AIM_Y] != 0);
        if let Some(pc) = self.combat.get_mut(self.player_id) {
            pc.cooldown = pc.cooldown.saturating_sub(1);
            pc.invuln = pc.invuln.saturating_sub(1);
            if explicit_aim {
                pc.aim_x = action.axes[AXIS_AIM_X].clamp(-640, 640);
                pc.aim_y = action.axes[AXIS_AIM_Y].clamp(-640, 640);
            } else if move_x != 0 || move_y != 0 {
                pc.aim_x = i16::from(move_x) * 16;
                pc.aim_y = i16::from(move_y) * 16;
            }
        }

        if contacts.touching_hazard && self.dash_ticks == 0 {
            self.damage_player(1, sfx, bank)?;
        }

        // 2. Player primary weapon firing + animation state transitions.
        let want_fire = (action.held_buttons & (1_u64 << BTN_FIRE)) != 0;
        let can_fire = self
            .combat
            .get(self.player_id)
            .map(|c| c.cooldown == 0)
            .unwrap_or(false);
        if want_fire && can_fire {
            self.fire_player_weapon(bank, sfx)?;
        }

        if self.dash_ticks == 0 {
            if let Some(anim) = self.anims.get_mut(self.player_id) {
                let trig = if move_x != 0 || move_y != 0 {
                    TRIG_MOVE
                } else {
                    TRIG_IDLE
                };
                let _ = anim.sm.trigger(&mut anim.player, &bank.bank, trig)?;
            }
        }

        // 3. Plan and run deterministic systems via `TickScheduler`.
        let mut due_ids = [0_u32; 8];
        let due_count = self.scheduler.plan_tick(self.sim_tick, &mut due_ids)?;
        for &sys_id in due_ids.iter().take(due_count) {
            match sys_id {
                SYS_ANIM => self.run_anim_system(bank, sfx)?,
                SYS_AI_FIELD => self.recompute_player_distance_field()?,
                SYS_ENEMY_ACT => self.run_enemy_system(bank, sfx)?,
                SYS_PROJECTILES => self.run_projectile_system(bank, sfx)?,
                SYS_SPARKS => self.run_spark_system()?,
                _ => {}
            }
        }

        // 4. Pickups and wave completion check.
        self.process_pickups(sfx)?;
        self.check_wave_progression(bank, sfx)?;

        // 5. Update `camera2d-viewport` tracking player + aim lookahead.
        if let (Some(pb), Some(pc)) = (
            self.bodies.get(self.player_id),
            self.combat.get(self.player_id),
        ) {
            let target_x = pb.x + pb.w / 2;
            let target_y = pb.y + pb.h / 2;
            let lx = pc.aim_x.signum() as i8;
            let ly = pc.aim_y.signum() as i8;
            self.camera.step(target_x, target_y, lx, ly);
        }

        // 6. Prune despawned components cleanly across all `SparseSet`s.
        self.prune_all_sparse_sets();
        self.prev_buttons = action.held_buttons;
        Ok(())
    }

    fn fire_player_weapon(
        &mut self,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return Ok(());
        };
        let Some(pc) = self.combat.get(self.player_id).copied() else {
            return Ok(());
        };
        let cooldown = if self.overdrive_ticks > 0 { 6 } else { 10 };
        if let Some(pc_mut) = self.combat.get_mut(self.player_id) {
            pc_mut.cooldown = cooldown;
        }

        let (vx, vy) = scale_vector_subpx(i32::from(pc.aim_x), i32::from(pc.aim_y), 1_280);
        let cx = pb.x + pb.w / 2 - 3 * SUBPX_PER_PX;
        let cy = pb.y + pb.h / 2 - 3 * SUBPX_PER_PX;

        if self.overdrive_ticks > 0 {
            let (px, py) = (-vy / 5, vx / 5);
            self.spawn_projectile(
                EntityKind::PlayerBolt,
                cx + px,
                cy + py,
                vx,
                vy,
                1,
                48,
                bank,
            )?;
            self.spawn_projectile(
                EntityKind::PlayerBolt,
                cx - px,
                cy - py,
                vx,
                vy,
                1,
                48,
                bank,
            )?;
        } else {
            self.spawn_projectile(EntityKind::PlayerBolt, cx, cy, vx, vy, 1, 52, bank)?;
        }

        self.camera.add_trauma(3_000);
        trigger_sfx_custom(sfx, sfx_laser_shot())?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_projectile(
        &mut self,
        kind: EntityKind,
        x_subpx: i32,
        y_subpx: i32,
        vx_subpx: i32,
        vy_subpx: i32,
        damage: u16,
        ttl: u16,
        bank: &ArenaAnimBank,
    ) -> Result<(), ArenaSimError> {
        if self.entities.available_count() == 0 {
            return Ok(());
        }
        let id = self.entities.spawn()?;
        self.kinds.insert_alive(&self.entities, id, kind)?;
        self.bodies.insert_alive(
            &self.entities,
            id,
            KinematicBody2D::new(x_subpx, y_subpx, 6 * SUBPX_PER_PX, 6 * SUBPX_PER_PX)?,
        )?;
        self.projectiles.insert_alive(
            &self.entities,
            id,
            ProjectileData {
                vx_subpx,
                vy_subpx,
                damage,
                ttl,
            },
        )?;
        self.anims
            .insert_alive(&self.entities, id, bank.spawn_anim(kind)?)?;
        Ok(())
    }

    fn run_anim_system(
        &mut self,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        let mut events_buf = [AnimEvent {
            clip_id: 0,
            frame_index: 0,
            event_tag: 0,
            tick_offset: 0,
        }; 16];

        let mut pending_sniper_shots: Vec<EntityId> = Vec::new();
        let mut pending_boss_bursts: Vec<EntityId> = Vec::new();

        for (id, anim) in self.anims.iter_mut() {
            let summary = anim.sm.step_with_auto_transition(
                &mut anim.player,
                &bank.bank,
                1,
                &mut events_buf,
            )?;
            for ev in events_buf.iter().take(summary.events_emitted) {
                match ev.event_tag {
                    anim_event::SNIPER_SHOOT => pending_sniper_shots.push(*id),
                    anim_event::BOSS_BURST => pending_boss_bursts.push(*id),
                    _ => {}
                }
            }
        }

        for sid in pending_sniper_shots {
            self.fire_sniper_shot(sid, bank, sfx)?;
        }
        for bid in pending_boss_bursts {
            self.fire_boss_burst(bid, bank, sfx)?;
        }
        Ok(())
    }

    fn recompute_player_distance_field(&mut self) -> Result<(), ArenaSimError> {
        let pt = self.player_tile();
        if self.nav.is_passable(pt)? {
            let _ = self.nav.compute_distance_field_into(
                &[pt],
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
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return Ok(());
        };
        let player_cx = pb.x + pb.w / 2;
        let player_cy = pb.y + pb.h / 2;
        let player_tile = body_center_tile(&pb);

        let enemy_ids: Vec<(EntityId, EntityKind)> = self
            .kinds
            .iter()
            .filter_map(|&(id, k)| if k.is_enemy() { Some((id, k)) } else { None })
            .collect();

        for (eid, kind) in enemy_ids {
            let Some(eb) = self.bodies.get(eid).copied() else {
                continue;
            };
            let etile = body_center_tile(&eb);
            let manhattan_tiles = etile.x.abs_diff(player_tile.x) + etile.y.abs_diff(player_tile.y);

            let mut move_x = 0_i8;
            let mut move_y = 0_i8;
            let mut speed_subpx = 224_i32;
            let mut trigger_anim: Option<TriggerId> = None;
            let mut contact_damage = 0_u16;
            let mut set_telegraph: Option<TelegraphData> = None;
            let mut clear_telegraph = false;

            if let Some(ec) = self.combat.get_mut(eid) {
                ec.cooldown = ec.cooldown.saturating_sub(1);

                match kind {
                    EntityKind::Chaser => {
                        if let Some(next_t) = self.nav.next_step_from_distance_field(
                            &self.distance_field,
                            etile,
                            Topology::Cardinal4,
                        )? {
                            let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                            move_x = dx;
                            move_y = dy;
                        }
                        if aabb_intersects([eb.x, eb.y, eb.w, eb.h], [pb.x, pb.y, pb.w, pb.h]) {
                            contact_damage = ec.attack;
                        }
                    }
                    EntityKind::Dasher => {
                        if ec.phase_ticks > 0 {
                            ec.phase_ticks -= 1;
                            speed_subpx = 640;
                            move_x = ec.aim_x.signum() as i8;
                            move_y = ec.aim_y.signum() as i8;
                        } else if manhattan_tiles <= 7 && ec.cooldown == 0 {
                            ec.aim_x = (player_cx - (eb.x + eb.w / 2)).signum() as i16;
                            ec.aim_y = (player_cy - (eb.y + eb.h / 2)).signum() as i16;
                            ec.phase_ticks = 12;
                            ec.cooldown = 52;
                            trigger_anim = Some(TRIG_DASH);
                        } else if let Some(next_t) = self.nav.next_step_from_distance_field(
                            &self.distance_field,
                            etile,
                            Topology::Cardinal4,
                        )? {
                            let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                            move_x = dx;
                            move_y = dy;
                        }
                        if aabb_intersects([eb.x, eb.y, eb.w, eb.h], [pb.x, pb.y, pb.w, pb.h]) {
                            contact_damage = ec.attack;
                        }
                    }
                    EntityKind::Sniper => {
                        if ec.phase_ticks > 0 {
                            ec.phase_ticks -= 1;
                            if ec.phase_ticks == 0 {
                                clear_telegraph = true;
                                trigger_anim = Some(TRIG_FIRE);
                            } else {
                                set_telegraph = Some(TelegraphData {
                                    target_x_subpx: player_cx,
                                    target_y_subpx: player_cy,
                                    ticks_left: ec.phase_ticks,
                                });
                            }
                        } else if ec.cooldown == 0 && manhattan_tiles <= 14 {
                            ec.aim_x = ((player_cx - (eb.x + eb.w / 2)) / SUBPX_PER_PX)
                                .clamp(-384, 384) as i16;
                            ec.aim_y = ((player_cy - (eb.y + eb.h / 2)) / SUBPX_PER_PX)
                                .clamp(-384, 384) as i16;
                            ec.phase_ticks = 16;
                            ec.cooldown = 68;
                            set_telegraph = Some(TelegraphData {
                                target_x_subpx: player_cx,
                                target_y_subpx: player_cy,
                                ticks_left: 16,
                            });
                        } else if manhattan_tiles > 8 {
                            if let Some(next_t) = self.nav.next_step_from_distance_field(
                                &self.distance_field,
                                etile,
                                Topology::Cardinal4,
                            )? {
                                let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                                move_x = dx;
                                move_y = dy;
                                speed_subpx = 160;
                            }
                        }
                    }
                    EntityKind::Boss => {
                        if ec.phase_ticks > 0 {
                            ec.phase_ticks -= 1;
                            if ec.phase_ticks == 0 {
                                clear_telegraph = true;
                                trigger_anim = Some(TRIG_FIRE);
                            } else {
                                set_telegraph = Some(TelegraphData {
                                    target_x_subpx: player_cx,
                                    target_y_subpx: player_cy,
                                    ticks_left: ec.phase_ticks,
                                });
                            }
                        } else {
                            if let Some(next_t) = self.nav.next_step_from_distance_field(
                                &self.distance_field,
                                etile,
                                Topology::Cardinal4,
                            )? {
                                let (dx, dy, _) = steer_toward_tile(&eb, next_t);
                                move_x = dx;
                                move_y = dy;
                                speed_subpx = 192;
                            }
                            if ec.cooldown == 0 {
                                ec.aim_x = ((player_cx - (eb.x + eb.w / 2)) / SUBPX_PER_PX)
                                    .clamp(-384, 384)
                                    as i16;
                                ec.aim_y = ((player_cy - (eb.y + eb.h / 2)) / SUBPX_PER_PX)
                                    .clamp(-384, 384)
                                    as i16;
                                ec.phase_ticks = 14;
                                ec.cooldown = 46;
                                set_telegraph = Some(TelegraphData {
                                    target_x_subpx: player_cx,
                                    target_y_subpx: player_cy,
                                    ticks_left: 14,
                                });
                            }
                        }
                        if aabb_intersects([eb.x, eb.y, eb.w, eb.h], [pb.x, pb.y, pb.w, pb.h]) {
                            contact_damage = ec.attack;
                        }
                    }
                    _ => {}
                }
            }

            if let Some(td) = set_telegraph {
                let _ = self.telegraphs.insert_alive(&self.entities, eid, td);
            } else if clear_telegraph {
                let _ = self.telegraphs.remove(eid);
            }

            if move_x != 0 || move_y != 0 {
                let phys_cfg = KinematicConfig {
                    gravity_subpx: 0,
                    max_fall_speed_subpx: 0,
                    max_move_speed_subpx: speed_subpx,
                    accel_ground_subpx: speed_subpx,
                    accel_air_subpx: speed_subpx,
                    friction_ground_subpx: speed_subpx,
                    jump_speed_subpx: 0,
                    jump_cut_num: 1,
                    jump_cut_den: 2,
                    coyote_window_ticks: 0,
                    jump_buffer_window_ticks: 0,
                    wall_slide_max_fall_subpx: 0,
                    max_substeps: 4,
                    clamp_to_world: true,
                };
                if let Some(body_mut) = self.bodies.get_mut(eid) {
                    let _ = self.collider.step_topdown_body(
                        body_mut,
                        &phys_cfg,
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

            if let Some(trig) = trigger_anim {
                if let Some(anim) = self.anims.get_mut(eid) {
                    let _ = anim.sm.trigger(&mut anim.player, &bank.bank, trig)?;
                }
            }

            if contact_damage > 0 {
                self.damage_player(contact_damage, sfx, bank)?;
            }
        }

        Ok(())
    }

    fn fire_sniper_shot(
        &mut self,
        sniper_id: EntityId,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        let Some(sb) = self.bodies.get(sniper_id).copied() else {
            return Ok(());
        };
        let Some(sc) = self.combat.get(sniper_id).copied() else {
            return Ok(());
        };
        let (vx, vy) = scale_vector_subpx(i32::from(sc.aim_x), i32::from(sc.aim_y), 768);
        self.spawn_projectile(
            EntityKind::EnemyBolt,
            sb.x + sb.w / 2 - 3 * SUBPX_PER_PX,
            sb.y + sb.h / 2 - 3 * SUBPX_PER_PX,
            vx,
            vy,
            sc.attack,
            90,
            bank,
        )?;
        trigger_sfx_custom(sfx, sfx_enemy_bolt())?;
        Ok(())
    }

    fn fire_boss_burst(
        &mut self,
        boss_id: EntityId,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        let Some(bb) = self.bodies.get(boss_id).copied() else {
            return Ok(());
        };
        let Some(bc) = self.combat.get(boss_id).copied() else {
            return Ok(());
        };
        let cx = bb.x + bb.w / 2 - 3 * SUBPX_PER_PX;
        let cy = bb.y + bb.h / 2 - 3 * SUBPX_PER_PX;
        // Aimed triplet + cardinal ring!
        let (vx, vy) = scale_vector_subpx(i32::from(bc.aim_x), i32::from(bc.aim_y), 640);
        let (px, py) = (-vy / 4, vx / 4);
        for (dx, dy) in [(vx, vy), (vx + px, vy + py), (vx - px, vy - py)] {
            self.spawn_projectile(EntityKind::EnemyBolt, cx, cy, dx, dy, bc.attack, 80, bank)?;
        }
        self.camera.add_trauma(10_000);
        trigger_sfx_custom(sfx, sfx_enemy_bolt())?;
        Ok(())
    }

    fn run_projectile_system(
        &mut self,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return Ok(());
        };
        let proj_ids: Vec<(EntityId, EntityKind)> = self
            .projectiles
            .iter()
            .filter_map(|&(id, _)| self.kinds.get(id).copied().map(|k| (id, k)))
            .collect();

        let enemy_list: Vec<(EntityId, EntityKind, KinematicBody2D)> = self
            .kinds
            .iter()
            .filter_map(|&(id, k)| {
                if k.is_enemy() {
                    self.bodies.get(id).copied().map(|b| (id, k, b))
                } else {
                    None
                }
            })
            .collect();

        let mut player_hit_dmg = 0_u16;

        for (pid, pkind) in proj_ids {
            let Some(mut data) = self.projectiles.get(pid).copied() else {
                continue;
            };
            if data.ttl == 0 {
                let _ = self.entities.despawn(pid);
                continue;
            }
            data.ttl -= 1;

            let Some(mut body) = self.bodies.get(pid).copied() else {
                let _ = self.entities.despawn(pid);
                continue;
            };
            body.x = body.x.saturating_add(data.vx_subpx);
            body.y = body.y.saturating_add(data.vy_subpx);

            if self.collider.body_overlaps_solid(&body).unwrap_or(true) {
                self.spawn_spark(body.x, body.y, bank)?;
                let _ = self.entities.despawn(pid);
                continue;
            }

            if pkind == EntityKind::PlayerBolt {
                let mut hit_eid: Option<(EntityId, EntityKind, i32, i32)> = None;
                for &(eid, ekind, eb) in &enemy_list {
                    if !self.entities.is_alive(eid) {
                        continue;
                    }
                    if aabb_intersects([body.x, body.y, body.w, body.h], [eb.x, eb.y, eb.w, eb.h]) {
                        hit_eid = Some((eid, ekind, eb.x, eb.y));
                        break;
                    }
                }
                if let Some((eid, ekind, ex, ey)) = hit_eid {
                    let _ = self.entities.despawn(pid);
                    self.spawn_spark(ex, ey, bank)?;
                    let mut defeated = false;
                    if let Some(ec) = self.combat.get_mut(eid) {
                        ec.hp = ec.hp.saturating_sub(data.damage);
                        defeated = ec.hp == 0;
                    }
                    if ekind == EntityKind::Boss && !defeated {
                        if let Some(anim) = self.anims.get_mut(eid) {
                            let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_HURT)?;
                        }
                    }
                    self.camera.add_trauma(6_000);
                    trigger_sfx_custom(sfx, sfx_hit_enemy())?;
                    if defeated {
                        let pts = match ekind {
                            EntityKind::Chaser => 100,
                            EntityKind::Dasher => 150,
                            EntityKind::Sniper => 200,
                            EntityKind::Boss => {
                                self.camera.add_trauma(32_000);
                                800
                            }
                            _ => 50,
                        };
                        self.score = self.score.saturating_add(pts);
                        self.enemies_defeated = self.enemies_defeated.saturating_add(1);
                        let _ = self.entities.despawn(eid);
                    }
                    continue;
                }
            } else if pkind == EntityKind::EnemyBolt
                && aabb_intersects([body.x, body.y, body.w, body.h], [pb.x, pb.y, pb.w, pb.h])
            {
                player_hit_dmg = player_hit_dmg.saturating_add(data.damage);
                self.spawn_spark(body.x, body.y, bank)?;
                let _ = self.entities.despawn(pid);
                continue;
            }

            let _ = self.bodies.insert(pid, body);
            let _ = self.projectiles.insert(pid, data);
        }

        if player_hit_dmg > 0 {
            self.damage_player(player_hit_dmg, sfx, bank)?;
        }
        Ok(())
    }

    fn run_spark_system(&mut self) -> Result<(), ArenaSimError> {
        let ids: Vec<EntityId> = self.sparks.iter().map(|&(id, _)| id).collect();
        for sid in ids {
            let Some(mut s) = self.sparks.get(sid).copied() else {
                continue;
            };
            if s.ttl == 0 {
                let _ = self.entities.despawn(sid);
                continue;
            }
            s.ttl -= 1;
            let _ = self.sparks.insert(sid, s);
        }
        Ok(())
    }

    fn spawn_spark(
        &mut self,
        x_subpx: i32,
        y_subpx: i32,
        bank: &ArenaAnimBank,
    ) -> Result<(), ArenaSimError> {
        if self.entities.available_count() == 0 {
            return Ok(());
        }
        let id = self.entities.spawn()?;
        self.kinds
            .insert_alive(&self.entities, id, EntityKind::Spark)?;
        self.bodies.insert_alive(
            &self.entities,
            id,
            KinematicBody2D::new(x_subpx, y_subpx, 8 * SUBPX_PER_PX, 8 * SUBPX_PER_PX)?,
        )?;
        self.sparks
            .insert_alive(&self.entities, id, SparkData { ttl: 12 })?;
        self.anims
            .insert_alive(&self.entities, id, bank.spawn_anim(EntityKind::Spark)?)?;
        Ok(())
    }

    fn damage_player(
        &mut self,
        amount: u16,
        sfx: &mut SfxBank<4>,
        bank: &ArenaAnimBank,
    ) -> Result<(), ArenaSimError> {
        let Some(pc) = self.combat.get_mut(self.player_id) else {
            return Ok(());
        };
        if pc.invuln > 0 || amount == 0 {
            return Ok(());
        }
        let absorbed = self.shield.min(amount);
        self.shield -= absorbed;
        let rem = amount - absorbed;
        pc.hp = pc.hp.saturating_sub(rem);
        pc.invuln = 22;
        let dead = pc.hp == 0;
        if let Some(anim) = self.anims.get_mut(self.player_id) {
            let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_HURT)?;
        }
        self.camera.add_trauma(20_000);
        trigger_sfx_custom(sfx, sfx_player_hurt())?;
        if let Some(pb) = self.bodies.get(self.player_id).copied() {
            self.spawn_spark(pb.x, pb.y, bank)?;
        }
        if dead {
            self.status = GameStatus::Defeat;
        }
        Ok(())
    }

    fn process_pickups(&mut self, sfx: &mut SfxBank<4>) -> Result<(), ArenaSimError> {
        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return Ok(());
        };
        let ids: Vec<EntityId> = self.pickups.iter().map(|&(id, _)| id).collect();
        for pid in ids {
            let Some(eb) = self.bodies.get(pid).copied() else {
                continue;
            };
            if !aabb_intersects([pb.x, pb.y, pb.w, pb.h], [eb.x, eb.y, eb.w, eb.h]) {
                continue;
            }
            if let Some(p) = self.pickups.get(pid).copied() {
                self.score = self.score.saturating_add(p.score_value);
                if p.heal_amount > 0 {
                    if let Some(pc) = self.combat.get_mut(self.player_id) {
                        pc.hp = pc.hp.saturating_add(p.heal_amount).min(pc.max_hp);
                    }
                }
                if p.shield_amount > 0 {
                    self.shield = self.shield.saturating_add(p.shield_amount).min(6);
                }
                if p.overdrive_ticks > 0 {
                    self.overdrive_ticks = self
                        .overdrive_ticks
                        .saturating_add(p.overdrive_ticks)
                        .min(480);
                }
            }
            let _ = self.entities.despawn(pid);
            trigger_sfx_preset(sfx, SfxPreset::CoinInsert)?;
        }
        Ok(())
    }

    fn check_wave_progression(
        &mut self,
        bank: &ArenaAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), ArenaSimError> {
        if self.active_enemy_count() > 0 {
            return Ok(());
        }
        if self.wave < 3 {
            let next_wave = self.wave + 1;
            let (hp, max_hp) = self.player_hp();
            let carry_hp = hp.saturating_add(2).min(max_hp);
            let carry_shield = self.shield.max(2);
            let next_score = self.score.saturating_add(300);
            let layout =
                load_wave_layout(next_wave).ok_or(ArenaSimError::InvalidWave(next_wave))?;
            self.populate_wave(
                &layout,
                bank,
                Some((carry_hp, max_hp, carry_shield, next_score)),
            )?;
            trigger_sfx_custom(sfx, sfx_wave_clear())?;
        } else {
            self.score = self.score.saturating_add(1_000);
            self.status = GameStatus::Victory;
            if let Some(anim) = self.anims.get_mut(self.player_id) {
                let _ = anim
                    .sm
                    .trigger(&mut anim.player, &bank.bank, TRIG_VICTORY)?;
            }
            trigger_sfx_custom(sfx, sfx_victory())?;
        }
        Ok(())
    }

    fn prune_all_sparse_sets(&mut self) {
        let _ = self.kinds.prune_stale(&self.entities);
        let _ = self.bodies.prune_stale(&self.entities);
        let _ = self.combat.prune_stale(&self.entities);
        let _ = self.anims.prune_stale(&self.entities);
        let _ = self.pickups.prune_stale(&self.entities);
        let _ = self.projectiles.prune_stale(&self.entities);
        let _ = self.sparks.prune_stale(&self.entities);
        let _ = self.telegraphs.prune_stale(&self.entities);
    }

    /// Read terrain [`CellKind`] at `coord`.
    pub fn cell_at(&self, coord: NavCoord) -> Option<CellKind> {
        if coord.x >= ARENA_COLS || coord.y >= ARENA_ROWS {
            return None;
        }
        let idx = usize::from(coord.y) * usize::from(ARENA_COLS) + usize::from(coord.x);
        self.cells.get(idx).copied()
    }

    /// Autonomous deterministic A* kiting autopilot deciding the next [`InputState`].
    ///
    /// - Exercises a deterministic SHA-256 checkpoint rewind once at `session_tick == 75`.
    /// - Uses `game-grid-nav` (`NavAlgorithm::AStar`) to kite enemies around pillars,
    ///   collect Shield/Overdrive pickups, dodge incoming bolts, dash, and clear all 3 waves.
    pub fn decide_demo_input(
        &mut self,
        session_tick: u64,
        demo_rewind_tested: &mut bool,
    ) -> InputState {
        let mut buttons = 0_u64;
        let mut axes = [0_i16; 16];

        if !*demo_rewind_tested && session_tick == 75 {
            *demo_rewind_tested = true;
            buttons |= 1_u64 << BTN_REWIND;
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: buttons,
                axes,
            };
        }

        if self.status != GameStatus::Active {
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes,
            };
        }

        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes,
            };
        };
        let p_cx = pb.x + pb.w / 2;
        let p_cy = pb.y + pb.h / 2;
        let player_t = body_center_tile(&pb);
        let (hp, _max_hp) = self.player_hp();

        let mut nearest_enemy: Option<(NavCoord, i32, i32, i32)> = None;
        let mut nearest_pickup: Option<(NavCoord, i32)> = None;
        let mut danger_bolt: Option<(i32, i32, i32)> = None;

        for &(id, kind) in self.kinds.iter() {
            let Some(eb) = self.bodies.get(id) else {
                continue;
            };
            let e_cx = eb.x + eb.w / 2;
            let e_cy = eb.y + eb.h / 2;
            let dist_subpx = (p_cx - e_cx).abs() + (p_cy - e_cy).abs();
            if kind.is_enemy() {
                let replace = match nearest_enemy {
                    None => true,
                    Some((_, d, _, _)) => dist_subpx < d,
                };
                if replace {
                    nearest_enemy = Some((body_center_tile(eb), dist_subpx, e_cx, e_cy));
                }
            } else if matches!(kind, EntityKind::ShieldPickup | EntityKind::OverdrivePickup) {
                let want = kind == EntityKind::OverdrivePickup || hp <= 8 || self.shield == 0;
                if want {
                    let replace = match nearest_pickup {
                        None => true,
                        Some((_, d)) => dist_subpx < d,
                    };
                    if replace {
                        nearest_pickup = Some((body_center_tile(eb), dist_subpx));
                    }
                }
            } else if kind == EntityKind::EnemyBolt && dist_subpx < 56 * SUBPX_PER_PX {
                let replace = match danger_bolt {
                    None => true,
                    Some((d, _, _)) => dist_subpx < d,
                };
                if replace {
                    danger_bolt = Some((dist_subpx, e_cx, e_cy));
                }
            }
        }

        // Aim and fire at the nearest enemy.
        if let Some((_, dist_subpx, ex, ey)) = nearest_enemy {
            let dx_px = ((ex - p_cx) / SUBPX_PER_PX).clamp(-384, 384) as i16;
            let dy_px = ((ey - p_cy) / SUBPX_PER_PX).clamp(-384, 384) as i16;
            axes[AXIS_AIM_X] = dx_px;
            axes[AXIS_AIM_Y] = dy_px;
            buttons |= 1_u64 << BTN_AIM_VECTOR;
            buttons |= 1_u64 << BTN_FIRE;

            if (dist_subpx < 48 * SUBPX_PER_PX || danger_bolt.is_some()) && self.dash_cooldown == 0
            {
                buttons |= 1_u64 << BTN_DASH;
            }
        }

        // Choose kiting target tile via A*.
        let target_tile = if let Some((_, bx, by)) = danger_bolt {
            // Sidestep perpendicular to incoming bolt.
            let perp_x = if (by - p_cy).abs() > (bx - p_cx).abs() {
                if player_t.x < ARENA_COLS / 2 {
                    player_t.x.saturating_add(3)
                } else {
                    player_t.x.saturating_sub(3)
                }
            } else {
                player_t.x
            };
            let perp_y = if (bx - p_cx).abs() >= (by - p_cy).abs() {
                if player_t.y < ARENA_ROWS / 2 {
                    player_t.y.saturating_add(3)
                } else {
                    player_t.y.saturating_sub(3)
                }
            } else {
                player_t.y
            };
            self.nearest_passable_tile(NavCoord::new(
                perp_x.clamp(1, ARENA_COLS - 2),
                perp_y.clamp(1, ARENA_ROWS - 2),
            ))
        } else if let Some((pt, _)) = nearest_pickup {
            pt
        } else if let Some((et, dist_subpx, _, _)) = nearest_enemy {
            if dist_subpx < 64 * SUBPX_PER_PX {
                // Kite away toward the opposite quadrant!
                let gx = if et.x < ARENA_COLS / 2 {
                    ARENA_COLS - 4
                } else {
                    3
                };
                let gy = if et.y < ARENA_ROWS / 2 {
                    ARENA_ROWS - 4
                } else {
                    3
                };
                self.nearest_passable_tile(NavCoord::new(gx, gy))
            } else {
                et
            }
        } else {
            NavCoord::new(ARENA_COLS / 2, ARENA_ROWS / 2)
        };

        let mut path_buf = [NavCoord::new(0, 0); ARENA_CELLS];
        let next_tile = match self.nav.find_path_into(
            player_t,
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

        let (sx, sy, _) = steer_toward_tile(&pb, next_tile);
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
            axes,
        }
    }

    fn nearest_passable_tile(&self, desired: NavCoord) -> NavCoord {
        if self.nav.is_passable(desired).unwrap_or(false) {
            return desired;
        }
        for dy in -2_i16..=2 {
            for dx in -2_i16..=2 {
                let nx = (desired.x as i16 + dx).clamp(1, (ARENA_COLS - 2) as i16) as u16;
                let ny = (desired.y as i16 + dy).clamp(1, (ARENA_ROWS - 2) as i16) as u16;
                let c = NavCoord::new(nx, ny);
                if self.nav.is_passable(c).unwrap_or(false) {
                    return c;
                }
            }
        }
        self.player_tile()
    }

    /// Encode full simulation state into `out` using strict little-endian `AR21` format.
    pub fn encode_checkpoint_into(&self, out: &mut [u8]) -> Result<usize, ArenaSimError> {
        let mut w = ByteWriter::new(out);
        w.write_bytes(&CHECKPOINT_MAGIC)?;
        w.write_u8(self.wave)?;
        w.write_u8(self.status as u8)?;
        w.write_u16(self.shield)?;
        w.write_u16(self.overdrive_ticks)?;
        w.write_u16(self.dash_ticks)?;
        w.write_u16(self.dash_cooldown)?;
        w.write_u32(self.score)?;
        w.write_u32(self.enemies_defeated)?;
        w.write_u64(self.sim_tick)?;
        w.write_u64(self.rng_state)?;
        w.write_u64(self.prev_buttons)?;
        w.write_u64(self.player_id.to_u64())?;

        let (cx, cy) = self.camera.center_subpx();
        w.write_i32(cx)?;
        w.write_i32(cy)?;
        w.write_u16(self.camera.trauma())?;

        for &c in &self.cells {
            w.write_u8(c.to_u8())?;
        }

        w.write_u16(MAX_WORLD_ENTITIES as u16)?;
        for slot in 0..(MAX_WORLD_ENTITIES as u32) {
            let gen = self.entities.generation_of(slot)?;
            let alive = self.entities.is_alive(EntityId::new(slot, gen)?);
            w.write_u8(u8::from(alive))?;
            w.write_u32(gen)?;
        }

        w.write_u16(self.kinds.len() as u16)?;
        for &(id, kind) in self.kinds.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u8(kind.to_u8())?;
        }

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

        w.write_u16(self.combat.len() as u16)?;
        for (id, c) in self.combat.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u16(c.hp)?;
            w.write_u16(c.max_hp)?;
            w.write_u16(c.attack)?;
            w.write_u16(c.cooldown)?;
            w.write_u16(c.invuln)?;
            w.write_u16(c.phase_ticks)?;
            w.write_i16(c.aim_x)?;
            w.write_i16(c.aim_y)?;
        }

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

        w.write_u16(self.pickups.len() as u16)?;
        for (id, p) in self.pickups.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u32(p.score_value)?;
            w.write_u16(p.heal_amount)?;
            w.write_u16(p.shield_amount)?;
            w.write_u16(p.overdrive_ticks)?;
        }

        w.write_u16(self.projectiles.len() as u16)?;
        for (id, p) in self.projectiles.iter() {
            w.write_u64(id.to_u64())?;
            w.write_i32(p.vx_subpx)?;
            w.write_i32(p.vy_subpx)?;
            w.write_u16(p.damage)?;
            w.write_u16(p.ttl)?;
        }

        w.write_u16(self.sparks.len() as u16)?;
        for (id, s) in self.sparks.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u16(s.ttl)?;
        }

        w.write_u16(self.telegraphs.len() as u16)?;
        for (id, t) in self.telegraphs.iter() {
            w.write_u64(id.to_u64())?;
            w.write_i32(t.target_x_subpx)?;
            w.write_i32(t.target_y_subpx)?;
            w.write_u16(t.ticks_left)?;
        }

        Ok(w.cursor)
    }

    /// Decode and validate a checkpoint payload (`AR21`) into a fresh [`ArenaWorld`].
    pub fn decode_checkpoint(bytes: &[u8], bank: &ArenaAnimBank) -> Result<Self, ArenaSimError> {
        let mut r = ByteReader::new(bytes);
        let magic = r.read_exact::<4>()?;
        if magic != CHECKPOINT_MAGIC {
            return Err(ArenaSimError::CorruptCheckpoint("invalid magic"));
        }
        let wave = r.read_u8()?;
        if !(1..=3).contains(&wave) {
            return Err(ArenaSimError::CorruptCheckpoint("invalid wave"));
        }
        let status = GameStatus::from_u8(r.read_u8()?)
            .ok_or(ArenaSimError::CorruptCheckpoint("invalid status"))?;
        let shield = r.read_u16()?;
        let overdrive_ticks = r.read_u16()?;
        let dash_ticks = r.read_u16()?;
        let dash_cooldown = r.read_u16()?;
        let score = r.read_u32()?;
        let enemies_defeated = r.read_u32()?;
        let sim_tick = r.read_u64()?;
        let rng_state = r.read_u64()?;
        let prev_buttons = r.read_u64()?;
        let player_id = EntityId::from_u64(r.read_u64()?)
            .map_err(|_| ArenaSimError::CorruptCheckpoint("invalid player_id"))?;

        let cam_x = r.read_i32()?;
        let cam_y = r.read_i32()?;
        let cam_trauma = r.read_u16()?;

        let mut cells = [CellKind::Wall; ARENA_CELLS];
        for dst in &mut cells {
            *dst = CellKind::from_u8(r.read_u8()?)
                .ok_or(ArenaSimError::CorruptCheckpoint("invalid terrain cell"))?;
        }

        let slot_cap = usize::from(r.read_u16()?);
        if slot_cap != MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint("slot capacity mismatch"));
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
                return Err(ArenaSimError::CorruptCheckpoint("generation out of bounds"));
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
                    return Err(ArenaSimError::CorruptCheckpoint("allocator slot order"));
                }
                let target_alive_gen = if slot_alive[s] {
                    slot_gen[s]
                } else {
                    if slot_gen[s] < 2 {
                        return Err(ArenaSimError::CorruptCheckpoint(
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

        if !entities.is_alive(player_id) {
            return Err(ArenaSimError::CorruptCheckpoint("player_id not alive"));
        }

        let mut world = Self::new(wave, rng_state, bank)?;
        world.cells = cells;
        sync_nav_from_cells(&world.cells, &mut world.nav)?;
        sync_collider_from_cells(&world.cells, &mut world.collider)?;
        world.entities = entities;
        world.kinds.clear();
        world.bodies.clear();
        world.combat.clear();
        world.anims.clear();
        world.pickups.clear();
        world.projectiles.clear();
        world.sparks.clear();
        world.telegraphs.clear();

        world.status = status;
        world.shield = shield;
        world.overdrive_ticks = overdrive_ticks;
        world.dash_ticks = dash_ticks;
        world.dash_cooldown = dash_cooldown;
        world.score = score;
        world.enemies_defeated = enemies_defeated;
        world.sim_tick = sim_tick;
        world.rng_state = rng_state;
        world.prev_buttons = prev_buttons;
        world.player_id = player_id;

        world.camera.snap_to_target(cam_x, cam_y);
        world.camera.add_trauma(cam_trauma);

        let kind_len = usize::from(r.read_u16()?);
        if kind_len > MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint("kinds count too large"));
        }
        for _ in 0..kind_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad kind entity"))?;
            let kind = EntityKind::from_u8(r.read_u8()?)
                .ok_or(ArenaSimError::CorruptCheckpoint("bad entity kind"))?;
            world.kinds.insert_alive(&world.entities, id, kind)?;
        }

        let body_len = usize::from(r.read_u16()?);
        if body_len > MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint("bodies count too large"));
        }
        for _ in 0..body_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad body entity"))?;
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
            return Err(ArenaSimError::CorruptCheckpoint("combat count too large"));
        }
        for _ in 0..combat_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad combat entity"))?;
            let stats = FighterStats {
                hp: r.read_u16()?,
                max_hp: r.read_u16()?,
                attack: r.read_u16()?,
                cooldown: r.read_u16()?,
                invuln: r.read_u16()?,
                phase_ticks: r.read_u16()?,
                aim_x: r.read_i16()?,
                aim_y: r.read_i16()?,
            };
            world.combat.insert_alive(&world.entities, id, stats)?;
        }

        let anim_len = usize::from(r.read_u16()?);
        if anim_len > MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint("anims count too large"));
        }
        for _ in 0..anim_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad anim entity"))?;
            let kind = world
                .kinds
                .get(id)
                .copied()
                .ok_or(ArenaSimError::CorruptCheckpoint("anim without kind"))?;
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
            return Err(ArenaSimError::CorruptCheckpoint("pickups count too large"));
        }
        for _ in 0..pickup_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad pickup entity"))?;
            let p = PickupData {
                score_value: r.read_u32()?,
                heal_amount: r.read_u16()?,
                shield_amount: r.read_u16()?,
                overdrive_ticks: r.read_u16()?,
            };
            world.pickups.insert_alive(&world.entities, id, p)?;
        }

        let proj_len = usize::from(r.read_u16()?);
        if proj_len > MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint(
                "projectiles count too large",
            ));
        }
        for _ in 0..proj_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad projectile entity"))?;
            let p = ProjectileData {
                vx_subpx: r.read_i32()?,
                vy_subpx: r.read_i32()?,
                damage: r.read_u16()?,
                ttl: r.read_u16()?,
            };
            world.projectiles.insert_alive(&world.entities, id, p)?;
        }

        let spark_len = usize::from(r.read_u16()?);
        if spark_len > MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint("sparks count too large"));
        }
        for _ in 0..spark_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad spark entity"))?;
            let s = SparkData { ttl: r.read_u16()? };
            world.sparks.insert_alive(&world.entities, id, s)?;
        }

        let tele_len = usize::from(r.read_u16()?);
        if tele_len > MAX_WORLD_ENTITIES {
            return Err(ArenaSimError::CorruptCheckpoint(
                "telegraphs count too large",
            ));
        }
        for _ in 0..tele_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| ArenaSimError::CorruptCheckpoint("bad telegraph entity"))?;
            let t = TelegraphData {
                target_x_subpx: r.read_i32()?,
                target_y_subpx: r.read_i32()?,
                ticks_left: r.read_u16()?,
            };
            world.telegraphs.insert_alive(&world.entities, id, t)?;
        }

        if !r.is_eof() {
            return Err(ArenaSimError::CorruptCheckpoint("trailing bytes"));
        }

        world.recompute_player_distance_field()?;
        Ok(world)
    }

    /// Compute the FIPS 180-4 SHA-256 digest of the deterministic simulation state.
    pub fn state_sha256(&self) -> Result<[u8; 32], ArenaSimError> {
        let mut scratch = vec![0_u8; MAX_ARENA_CHECKPOINT_BYTES];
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
        .clamp(0, i32::from(ARENA_COLS) - 1) as u16;
    let ty = cy
        .div_euclid(TILE_SUBPX)
        .clamp(0, i32::from(ARENA_ROWS) - 1) as u16;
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

fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

fn scale_vector_subpx(dx: i32, dy: i32, speed: i32) -> (i32, i32) {
    let dx64 = i64::from(dx);
    let dy64 = i64::from(dy);
    let d2 = (dx64 * dx64 + dy64 * dy64) as u64;
    let len = isqrt_u64(d2) as i64;
    if len == 0 {
        return (speed, 0);
    }
    let vx = ((dx64 * i64::from(speed)) / len) as i32;
    let vy = ((dy64 * i64::from(speed)) / len) as i32;
    (vx, vy)
}

fn normalize_aim_px(aim_x: i16, aim_y: i16, radius_px: i32) -> (i32, i32) {
    let (vx, vy) = scale_vector_subpx(i32::from(aim_x), i32::from(aim_y), radius_px);
    (vx, vy)
}

fn aabb_intersects(a: [i32; 4], b: [i32; 4]) -> bool {
    i64::from(a[0]) < i64::from(b[0]) + i64::from(b[2])
        && i64::from(a[0]) + i64::from(a[2]) > i64::from(b[0])
        && i64::from(a[1]) < i64::from(b[1]) + i64::from(b[3])
        && i64::from(a[1]) + i64::from(a[3]) > i64::from(b[1])
}

fn trigger_sfx_preset(sfx: &mut SfxBank<4>, preset: SfxPreset) -> Result<(), ArenaSimError> {
    let _ = sfx.trigger_bank_preset(preset)?;
    Ok(())
}

fn trigger_sfx_custom(sfx: &mut SfxBank<4>, patch: SfxPatch) -> Result<(), ArenaSimError> {
    let _ = sfx.trigger_bank_patch(patch)?;
    Ok(())
}

fn sfx_laser_shot() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Square {
            duty_q16: DUTY_25_PERCENT,
        },
        start_freq_hz: 880,
        end_freq_hz: 320,
        freq_sweep_samples: 1400,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 880,
        envelope: AdsrEnvelope {
            attack_samples: 40,
            decay_samples: 700,
            sustain_level_q16: 16_384,
            release_samples: 500,
        },
        sustain_samples: 200,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_dash() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::LfsrNoise { short_mode: true },
        start_freq_hz: 520,
        end_freq_hz: 940,
        freq_sweep_samples: 1600,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 520,
        envelope: AdsrEnvelope {
            attack_samples: 40,
            decay_samples: 800,
            sustain_level_q16: 18_000,
            release_samples: 600,
        },
        sustain_samples: 300,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_hit_enemy() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Square {
            duty_q16: DUTY_50_PERCENT,
        },
        start_freq_hz: 360,
        end_freq_hz: 140,
        freq_sweep_samples: 1800,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 360,
        envelope: AdsrEnvelope {
            attack_samples: 50,
            decay_samples: 900,
            sustain_level_q16: 18_000,
            release_samples: 600,
        },
        sustain_samples: 300,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_player_hurt() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Sawtooth,
        start_freq_hz: 180,
        end_freq_hz: 75,
        freq_sweep_samples: 3200,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 180,
        envelope: AdsrEnvelope {
            attack_samples: 50,
            decay_samples: 1400,
            sustain_level_q16: 22_000,
            release_samples: 1000,
        },
        sustain_samples: 700,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_enemy_bolt() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 720,
        end_freq_hz: 300,
        freq_sweep_samples: 1800,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 720,
        envelope: AdsrEnvelope {
            attack_samples: 40,
            decay_samples: 700,
            sustain_level_q16: 18_000,
            release_samples: 500,
        },
        sustain_samples: 300,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_wave_clear() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 440,
        end_freq_hz: 880,
        freq_sweep_samples: 3600,
        arpeggio_step_samples: 900,
        arpeggio_freq_hz: 660,
        envelope: AdsrEnvelope {
            attack_samples: 80,
            decay_samples: 1600,
            sustain_level_q16: 28_000,
            release_samples: 1000,
        },
        sustain_samples: 1200,
        gain_q16: UNITY_GAIN_Q16,
    }
}

/// Trigger deterministic rewind chime on [`SfxBank`].
pub fn trigger_rewind_sfx(sfx: &mut SfxBank<4>) -> Result<(), ArenaSimError> {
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

    fn write_bytes(&mut self, data: &[u8]) -> Result<(), ArenaSimError> {
        let end = self
            .cursor
            .checked_add(data.len())
            .ok_or(ArenaSimError::CheckpointBufferTooSmall)?;
        let dst = self
            .buf
            .get_mut(self.cursor..end)
            .ok_or(ArenaSimError::CheckpointBufferTooSmall)?;
        dst.copy_from_slice(data);
        self.cursor = end;
        Ok(())
    }

    fn write_u8(&mut self, v: u8) -> Result<(), ArenaSimError> {
        self.write_bytes(&[v])
    }

    fn write_i8(&mut self, v: i8) -> Result<(), ArenaSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u16(&mut self, v: u16) -> Result<(), ArenaSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_i16(&mut self, v: i16) -> Result<(), ArenaSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u32(&mut self, v: u32) -> Result<(), ArenaSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_i32(&mut self, v: i32) -> Result<(), ArenaSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u64(&mut self, v: u64) -> Result<(), ArenaSimError> {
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

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], ArenaSimError> {
        let end = self
            .cursor
            .checked_add(N)
            .ok_or(ArenaSimError::CorruptCheckpoint("truncated"))?;
        let slice = self
            .buf
            .get(self.cursor..end)
            .ok_or(ArenaSimError::CorruptCheckpoint("truncated"))?;
        let mut out = [0_u8; N];
        out.copy_from_slice(slice);
        self.cursor = end;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, ArenaSimError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_bool(&mut self) -> Result<bool, ArenaSimError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ArenaSimError::CorruptCheckpoint("invalid bool byte")),
        }
    }

    fn read_i8(&mut self) -> Result<i8, ArenaSimError> {
        Ok(i8::from_le_bytes(self.read_exact::<1>()?))
    }

    fn read_u16(&mut self) -> Result<u16, ArenaSimError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_i16(&mut self) -> Result<i16, ArenaSimError> {
        Ok(i16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, ArenaSimError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_i32(&mut self) -> Result<i32, ArenaSimError> {
        Ok(i32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_u64(&mut self) -> Result<u64, ArenaSimError> {
        Ok(u64::from_le_bytes(self.read_exact::<8>()?))
    }
}

/// Format a human-readable wave arena title.
pub const fn active_wave_title(wave: u8) -> &'static str {
    wave_name(wave)
}
