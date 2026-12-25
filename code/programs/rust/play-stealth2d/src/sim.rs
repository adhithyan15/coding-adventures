//! # Pure-Integer 2D Stealth Dungeon Heist Simulation & Render-List Emitter (`play-stealth2d`)
//!
//! Composes all validated Phase 3/4 2D engine bricks with **100% integer /
//! `Q24.8` fixed-point math** (zero floats), `#![forbid(unsafe_code)]`, and
//! zero panics:
//!
//! 1. **`lighting2d-visibility`** — Real-time symmetric shadowcasting player FOV
//!    (`VisibilityState::{Unexplored, Explored, Visible}`), guard LOS vision cones,
//!    smoke-bomb `CellOpacity::Opaque` occlusion, and multi-source dynamic torchlight.
//! 2. **`particles2d-pool`** — Pre-allocated `ParticlePool` emitting deterministic
//!    torch embers, smoke-bomb puffs, dash puffs, loot sparkles, and alert sparks.
//! 3. **`game-asset-pack` (`GAP1`)** — Stages loaded exclusively via verified
//!    `decode()` + `get_by_path()`.
//! 4. **`game-render-list` (`GRL1`)** — Simulation emits strictly pure-integer
//!    [`DrawCommand`]s into [`RenderList`] -> [`FinalizedFrame`].
//! 5. **`game-grid-nav`** — Weighted A* guard patrol, alert investigation, and
//!    stealth autopilot routing.
//! 6. **`game-entity-handles`**, **`physics2d-kinematic`**, **`camera2d-viewport`**,
//!    **`game-anim-tick`**, and **`game-replay-checkpoint`** (`ST21` checkpoints).

use crate::stages::{
    load_stage_from_pack, stage_name, sync_collider_from_cells, sync_nav_from_cells,
    sync_visibility_opacities, tile_id, CellKind, SpawnKind, StageAssetError, StageLayout,
    STAGE_CELLS, STAGE_COLS, STAGE_ROWS, TILE_PX, TILE_SUBPX,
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
use game_asset_pack::AssetPack;
use game_entity_handles::{
    EntityAllocator, EntityError, EntityId, SparseSet, TickScheduler, INITIAL_GENERATION,
};
use game_grid_nav::{NavAlgorithm, NavCoord, NavError, NavGrid, NavOutcome, NavScratch, Topology};
use game_input_frame::{ActionFrame, InputState, PlayerId};
use game_render_list::{
    DrawCommand, FinalizedFrame, IntRect, RenderError as RenderListError, RenderList,
};
use game_replay_checkpoint::{hash_bytes_sha256, ReplayError};
use lighting2d_visibility::{
    LightCombineMode, LightSource, VisibilityError, VisibilityGrid, VisibilityState,
    MAX_LIGHT_SOURCES,
};
use particles2d_pool::{EmitterSpec, OverflowPolicy, ParticleError, ParticlePool, Q8_ONE};
use physics2d_kinematic::{
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, StepContacts, TileColliderGrid,
};
use std::fmt;

use crate::stages::sprite_tile;

/// Logical software framebuffer width in pixels (`320`).
pub const VIEWPORT_WIDTH_PX: u16 = 320;

/// Logical software framebuffer height in pixels (`180`).
pub const VIEWPORT_HEIGHT_PX: u16 = 180;

/// Hard entity capacity per stage (`96 <= MAX_ENTITIES`, `CWE-400`).
pub const MAX_WORLD_ENTITIES: usize = 96;

/// Maximum A* node expansions per query (`2_048`, `CWE-835`).
pub const MAX_NAV_EXPANSIONS: u32 = 2_048;

/// Maximum active smoke-bomb clouds in a stage (`4`, `CWE-400`).
pub const MAX_SMOKE_CLOUDS: usize = 4;

/// Maximum opaque tiles contributed by active smoke clouds (`4 * 5 = 20`).
const MAX_SMOKE_TILES: usize = MAX_SMOKE_CLOUDS * 5;

/// Pre-allocated particle pool capacity (`512 <= 4096`).
pub const STEALTH_PARTICLE_CAPACITY: usize = 512;

/// Maximum serialized checkpoint payload size in bytes (`28 KiB`).
pub const MAX_STEALTH_CHECKPOINT_BYTES: usize = 28_672;

/// Checkpoint capture cadence in simulation ticks (`10`).
pub const CHECKPOINT_INTERVAL_TICKS: u64 = 10;

/// Bounded command capacity allocated for every [`RenderList`] (`4_096 <= 16_384`, `CWE-400`).
pub const MAX_RENDER_LIST_COMMANDS: usize = 4_096;

/// Bounded scissor clip stack depth for [`RenderList`] (`8 <= 32`, `CWE-400`).
pub const MAX_RENDER_LIST_CLIP_DEPTH: usize = 8;

/// Player symmetric shadowcasting FOV radius in tiles (`8`).
pub const PLAYER_FOV_RADIUS: u16 = 8;

/// Patrol guard vision radius in tiles (`6`).
pub const GUARD_FOV_RADIUS: u16 = 6;

/// Lantern sentinel vision radius in tiles (`7`).
pub const SENTINEL_FOV_RADIUS: u16 = 7;

/// RenderList layer indices in canonical ascending painter order.
pub const LAYER_CLEAR: i16 = -20;
/// Parallax dungeon stonework backdrop layer.
pub const LAYER_BG_PARALLAX: i16 = -10;
/// Stage terrain floor, cistern, laser emitter, torch, and wall tiles layer.
pub const LAYER_FLOOR_TILES: i16 = 0;
/// Dynamic tile lighting & fog-of-war tint overlay layer.
pub const LAYER_LIGHTING_FOG: i16 = 5;
/// Laser tripwires, guard alert sightlines, and peek indicator layer.
pub const LAYER_TELEGRAPHS: i16 = 10;
/// Y-sorted entity sprite layer (`SortKey::y_sort = bottom_y_px`).
pub const LAYER_ENTITIES: i16 = 20;
/// `particles2d-pool` embers, smoke puffs, sparkles, and alarm sparks layer.
pub const LAYER_PARTICLES: i16 = 30;
/// Scissored top HUD overlay layer (`PushClip` / `FillRect` / `PopClip`).
pub const LAYER_HUD: i16 = 100;

/// Maximum generation bump allowed per slot on checkpoint restore (`CWE-835`).
const MAX_RESTORE_GEN_PER_SLOT: u32 = 4_096;

/// Checkpoint binary magic prefix (`b"ST21"`).
const CHECKPOINT_MAGIC: [u8; 4] = *b"ST21";

/// Button slot 0: move Up.
pub const BTN_UP: u8 = 0;
/// Button slot 1: move Down.
pub const BTN_DOWN: u8 = 1;
/// Button slot 2: move Left.
pub const BTN_LEFT: u8 = 2;
/// Button slot 3: move Right.
pub const BTN_RIGHT: u8 = 3;
/// Button slot 4: deploy Smoke Bomb.
pub const BTN_SMOKE: u8 = 4;
/// Button slot 5: Shadow Dash.
pub const BTN_DASH: u8 = 5;
/// Button slot 6: deterministic SHA-256 Rewind (`U` / `R`).
pub const BTN_REWIND: u8 = 6;
/// Button slot 7: explicit peek/look vector in `axes[0..2]`.
pub const BTN_AIM_VECTOR: u8 = 7;
/// Button slot 8: Quit session.
pub const BTN_QUIT: u8 = 8;

/// Axis slot 0: peek vector X delta in pixels (signed).
pub const AXIS_AIM_X: usize = 0;
/// Axis slot 1: peek vector Y delta in pixels (signed).
pub const AXIS_AIM_Y: usize = 1;

/// Animation event tags emitted by `game-anim-tick`.
pub mod anim_event {
    /// Quiet footstep cue.
    pub const STEP: u16 = 1;
    /// Guard alert bark cue.
    pub const GUARD_ALERT: u16 = 2;
}

const THIEF_ST_IDLE: StateId = 0;
const THIEF_ST_MOVE: StateId = 1;
const THIEF_ST_DASH: StateId = 2;
const THIEF_ST_HURT: StateId = 3;
const THIEF_ST_VICTORY: StateId = 4;

const GUARD_ST_PATROL: StateId = 0;
const GUARD_ST_SUSPICIOUS: StateId = 1;
const GUARD_ST_ALERT: StateId = 2;

const TRIG_IDLE: TriggerId = 1;
const TRIG_MOVE: TriggerId = 2;
const TRIG_DASH: TriggerId = 3;
const TRIG_HURT: TriggerId = 4;
const TRIG_VICTORY: TriggerId = 5;
const TRIG_SUSPICIOUS: TriggerId = 6;
const TRIG_ALERT: TriggerId = 7;

const SYS_ANIM: u32 = 1;
const SYS_GUARDS: u32 = 2;
const SYS_SMOKE_PARTICLES: u32 = 3;

/// Overall heist session outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GameStatus {
    /// Heist infiltration is in progress.
    Active = 0,
    /// All three heist stages cleared and extracted.
    Victory = 1,
    /// Thief HP reached zero.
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
    /// Player master thief.
    Player = 0,
    /// Patrol guard.
    GuardPatrol = 1,
    /// Lantern-carrying sentinel guard.
    LanternSentinel = 2,
    /// Collectible loot gem.
    LootGem = 3,
    /// Smoke bomb supply pickup.
    SmokeSupply = 4,
}

impl EntityKind {
    /// Returns `true` if the entity is a hostile guard.
    pub const fn is_guard(self) -> bool {
        matches!(self, Self::GuardPatrol | Self::LanternSentinel)
    }

    /// ASCII character used by `paint-vm-ascii` viewport rendering.
    pub const fn ascii_char(self) -> char {
        match self {
            Self::Player => '@',
            Self::GuardPatrol => 'G',
            Self::LanternSentinel => 'S',
            Self::LootGem => '$',
            Self::SmokeSupply => 'B',
        }
    }

    const fn to_u8(self) -> u8 {
        self as u8
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Player),
            1 => Some(Self::GuardPatrol),
            2 => Some(Self::LanternSentinel),
            3 => Some(Self::LootGem),
            4 => Some(Self::SmokeSupply),
            _ => None,
        }
    }
}

/// Guard awareness state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GuardAlertState {
    /// Walking normal patrol route.
    Patrol = 0,
    /// Investigating suspicious glimpse or smoke disturbance via A*.
    Suspicious = 1,
    /// Actively chasing thief last-known coordinate via A*.
    Alert = 2,
}

impl GuardAlertState {
    const fn to_u8(self) -> u8 {
        self as u8
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Patrol),
            1 => Some(Self::Suspicious),
            2 => Some(Self::Alert),
            _ => None,
        }
    }
}

/// Per-guard patrol, vision, and awareness component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardData {
    /// Starting patrol coordinate.
    pub home: NavCoord,
    /// Far patrol waypoint coordinate.
    pub patrol_target: NavCoord,
    /// Whether currently patrolling toward `patrol_target` (`true`) or `home` (`false`).
    pub heading_to_target: bool,
    /// Guard facing direction X (`-1`, `0`, or `1`).
    pub facing_dx: i8,
    /// Guard facing direction Y (`-1`, `0`, or `1`).
    pub facing_dy: i8,
    /// Alertness state.
    pub state: GuardAlertState,
    /// Awareness accumulation (`0..=100`).
    pub awareness: u16,
    /// Last-known investigation target coordinate.
    pub target_coord: NavCoord,
    /// Ticks remaining in `Suspicious` or `Alert` state.
    pub state_timer: u16,
    /// FOV vision radius in tiles.
    pub vision_radius: u16,
    /// Contact attack cooldown in ticks.
    pub cooldown: u16,
}

/// Pickup metadata stored in `SparseSet<PickupData>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickupData {
    /// Score awarded on collection.
    pub score_value: u32,
    /// `true` for mandatory Loot Gem, `false` for Smoke Bomb Supply.
    pub is_loot_gem: bool,
    /// Smoke bomb charges granted.
    pub smoke_grant: u16,
}

/// Active smoke-bomb cloud occluding `lighting2d-visibility` FOV and light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmokeCloud {
    /// Center tile of the smoke cloud.
    pub center: NavCoord,
    /// Remaining duration in simulation ticks.
    pub ttl_ticks: u16,
}

/// Combined animation state machine and player stored per animated entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityAnim {
    /// Finite state machine controlling clip transitions.
    pub sm: AnimStateMachine,
    /// Deterministic clip frame cursor.
    pub player: AnimPlayer,
}

/// Typed errors raised by [`StealthWorld`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StealthSimError {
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
    /// `lighting2d-visibility` error.
    Visibility(VisibilityError),
    /// `particles2d-pool` error.
    Particle(ParticleError),
    /// `arcade-sfx` error.
    Sfx(SfxError),
    /// `GAP1` stage or asset pack error.
    StageAsset(StageAssetError),
    /// Requested stage outside `1..=3`.
    InvalidStage(u8),
    /// Caller buffer too small for `ST21` checkpoint encoding.
    CheckpointBufferTooSmall,
    /// Corrupt or malformed `ST21` checkpoint bytes.
    CorruptCheckpoint(&'static str),
}

impl fmt::Display for StealthSimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Entity(e) => write!(f, "entity error: {e:?}"),
            Self::Nav(e) => write!(f, "nav error: {e}"),
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Camera(e) => write!(f, "camera error: {e}"),
            Self::Anim(e) => write!(f, "anim error: {e:?}"),
            Self::RenderList(e) => write!(f, "render-list error: {e}"),
            Self::Replay(e) => write!(f, "replay error: {e}"),
            Self::Visibility(e) => write!(f, "visibility error: {e}"),
            Self::Particle(e) => write!(f, "particle error: {e}"),
            Self::Sfx(e) => write!(f, "sfx error: {e}"),
            Self::StageAsset(e) => write!(f, "stage asset error: {e}"),
            Self::InvalidStage(s) => write!(f, "invalid stage {s} (expected 1..=3)"),
            Self::CheckpointBufferTooSmall => write!(f, "checkpoint buffer too small"),
            Self::CorruptCheckpoint(msg) => write!(f, "corrupt ST21 checkpoint: {msg}"),
        }
    }
}

impl std::error::Error for StealthSimError {}

impl From<EntityError> for StealthSimError {
    fn from(v: EntityError) -> Self {
        Self::Entity(v)
    }
}
impl From<NavError> for StealthSimError {
    fn from(v: NavError) -> Self {
        Self::Nav(v)
    }
}
impl From<PhysicsError> for StealthSimError {
    fn from(v: PhysicsError) -> Self {
        Self::Physics(v)
    }
}
impl From<CameraError> for StealthSimError {
    fn from(v: CameraError) -> Self {
        Self::Camera(v)
    }
}
impl From<AnimError> for StealthSimError {
    fn from(v: AnimError) -> Self {
        Self::Anim(v)
    }
}
impl From<RenderListError> for StealthSimError {
    fn from(v: RenderListError) -> Self {
        Self::RenderList(v)
    }
}
impl From<ReplayError> for StealthSimError {
    fn from(v: ReplayError) -> Self {
        Self::Replay(v)
    }
}
impl From<VisibilityError> for StealthSimError {
    fn from(v: VisibilityError) -> Self {
        Self::Visibility(v)
    }
}
impl From<ParticleError> for StealthSimError {
    fn from(v: ParticleError) -> Self {
        Self::Particle(v)
    }
}
impl From<SfxError> for StealthSimError {
    fn from(v: SfxError) -> Self {
        Self::Sfx(v)
    }
}
impl From<StageAssetError> for StealthSimError {
    fn from(v: StageAssetError) -> Self {
        Self::StageAsset(v)
    }
}

/// Named animation clip indices in [`StealthAnimBank`].
#[derive(Debug, Clone, Copy)]
pub struct ClipIds {
    /// Thief idle loop.
    pub thief_idle: ClipId,
    /// Thief sneak move loop.
    pub thief_move: ClipId,
    /// Thief shadow dash.
    pub thief_dash: ClipId,
    /// Thief hurt flash.
    pub thief_hurt: ClipId,
    /// Thief victory loop.
    pub thief_victory: ClipId,
    /// Patrol guard walk loop.
    pub guard_patrol: ClipId,
    /// Suspicious guard loop.
    pub guard_suspicious: ClipId,
    /// Alert guard loop.
    pub guard_alert: ClipId,
    /// Lantern sentinel walk loop.
    pub sentinel_patrol: ClipId,
    /// Lantern sentinel alert loop.
    pub sentinel_alert: ClipId,
    /// Loot gem sparkle loop.
    pub loot_gem: ClipId,
    /// Smoke supply idle loop.
    pub smoke_supply: ClipId,
}

/// Shared immutable `game-anim-tick::AnimBank` for all stealth entities.
#[derive(Debug, Clone)]
pub struct StealthAnimBank {
    /// Underlying bounded clip bank.
    pub bank: AnimBank,
    /// Named clip indices.
    pub clips: ClipIds,
}

impl StealthAnimBank {
    /// Build and validate the deterministic stealth animation clip library.
    pub fn build() -> Result<Self, StealthSimError> {
        let mut bank = AnimBank::with_capacity(24, 48)?;
        let no_box = AnimBox::new(0, 0, 0, 0);

        let thief_idle = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::THIEF_IDLE_0,
                    18,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::THIEF_IDLE_1,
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
        let thief_move = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::THIEF_IDLE_0,
                    7,
                    0,
                    0,
                    false,
                    false,
                    anim_event::STEP,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::THIEF_IDLE_1,
                    7,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
            ],
        )?;
        let thief_dash = bank.add_clip(
            LoopMode::OnceHold,
            &[AnimFrame::new(
                sprite_tile::THIEF_DASH,
                10,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;
        let thief_hurt = bank.add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(
                    sprite_tile::THIEF_HURT,
                    8,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::THIEF_IDLE_0,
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
        let thief_victory = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::THIEF_VICTORY,
                    12,
                    0,
                    -1,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::THIEF_IDLE_0,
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

        let guard_patrol = bank.add_clip(
            LoopMode::PingPong,
            &[
                AnimFrame::new(
                    sprite_tile::GUARD_0,
                    12,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::GUARD_1,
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
        let guard_suspicious = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::GUARD_SUSPICIOUS,
                10,
                0,
                0,
                false,
                false,
                NO_EVENT_TAG,
                no_box,
            )?],
        )?;
        let guard_alert = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::GUARD_ALERT,
                8,
                0,
                -1,
                false,
                false,
                anim_event::GUARD_ALERT,
                no_box,
            )?],
        )?;

        let sentinel_patrol = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::SENTINEL_0,
                    14,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SENTINEL_0,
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
        let sentinel_alert = bank.add_clip(
            LoopMode::Loop,
            &[AnimFrame::new(
                sprite_tile::SENTINEL_ALERT,
                8,
                0,
                -1,
                false,
                false,
                anim_event::GUARD_ALERT,
                no_box,
            )?],
        )?;

        let loot_gem = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::LOOT_GEM_0,
                    12,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::LOOT_GEM_1,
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
        let smoke_supply = bank.add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(
                    sprite_tile::SMOKE_SUPPLY,
                    16,
                    0,
                    0,
                    false,
                    false,
                    NO_EVENT_TAG,
                    no_box,
                )?,
                AnimFrame::new(
                    sprite_tile::SMOKE_SUPPLY,
                    16,
                    0,
                    -1,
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
                thief_idle,
                thief_move,
                thief_dash,
                thief_hurt,
                thief_victory,
                guard_patrol,
                guard_suspicious,
                guard_alert,
                sentinel_patrol,
                sentinel_alert,
                loot_gem,
                smoke_supply,
            },
        })
    }

    fn build_state_machine(
        &self,
        kind: EntityKind,
        initial_state: StateId,
    ) -> Result<AnimStateMachine, StealthSimError> {
        match kind {
            EntityKind::Player => {
                let states = [
                    AnimStateSpec::new(self.clips.thief_idle, None),
                    AnimStateSpec::new(self.clips.thief_move, None),
                    AnimStateSpec::new(self.clips.thief_dash, Some(THIEF_ST_IDLE)),
                    AnimStateSpec::new(self.clips.thief_hurt, Some(THIEF_ST_IDLE)),
                    AnimStateSpec::new(self.clips.thief_victory, None),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                sm.add_transition(
                    &self.bank,
                    THIEF_ST_IDLE,
                    TRIG_MOVE,
                    THIEF_ST_MOVE,
                    self.clips.thief_move,
                    false,
                )?;
                sm.add_transition(
                    &self.bank,
                    THIEF_ST_MOVE,
                    TRIG_IDLE,
                    THIEF_ST_IDLE,
                    self.clips.thief_idle,
                    false,
                )?;
                for src in [THIEF_ST_IDLE, THIEF_ST_MOVE] {
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_DASH,
                        THIEF_ST_DASH,
                        self.clips.thief_dash,
                        true,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_HURT,
                        THIEF_ST_HURT,
                        self.clips.thief_hurt,
                        true,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_VICTORY,
                        THIEF_ST_VICTORY,
                        self.clips.thief_victory,
                        true,
                    )?;
                }
                Ok(sm)
            }
            EntityKind::GuardPatrol => {
                let states = [
                    AnimStateSpec::new(self.clips.guard_patrol, None),
                    AnimStateSpec::new(self.clips.guard_suspicious, None),
                    AnimStateSpec::new(self.clips.guard_alert, None),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                for src in [GUARD_ST_PATROL, GUARD_ST_SUSPICIOUS, GUARD_ST_ALERT] {
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_IDLE,
                        GUARD_ST_PATROL,
                        self.clips.guard_patrol,
                        false,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_SUSPICIOUS,
                        GUARD_ST_SUSPICIOUS,
                        self.clips.guard_suspicious,
                        false,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_ALERT,
                        GUARD_ST_ALERT,
                        self.clips.guard_alert,
                        false,
                    )?;
                }
                Ok(sm)
            }
            EntityKind::LanternSentinel => {
                let states = [
                    AnimStateSpec::new(self.clips.sentinel_patrol, None),
                    AnimStateSpec::new(self.clips.sentinel_patrol, None),
                    AnimStateSpec::new(self.clips.sentinel_alert, None),
                ];
                let mut sm = AnimStateMachine::new(&self.bank, &states, initial_state)?;
                for src in [GUARD_ST_PATROL, GUARD_ST_SUSPICIOUS, GUARD_ST_ALERT] {
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_IDLE,
                        GUARD_ST_PATROL,
                        self.clips.sentinel_patrol,
                        false,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_SUSPICIOUS,
                        GUARD_ST_SUSPICIOUS,
                        self.clips.sentinel_patrol,
                        false,
                    )?;
                    sm.add_transition(
                        &self.bank,
                        src,
                        TRIG_ALERT,
                        GUARD_ST_ALERT,
                        self.clips.sentinel_alert,
                        false,
                    )?;
                }
                Ok(sm)
            }
            EntityKind::LootGem => {
                let states = [AnimStateSpec::new(self.clips.loot_gem, None)];
                Ok(AnimStateMachine::new(&self.bank, &states, initial_state)?)
            }
            EntityKind::SmokeSupply => {
                let states = [AnimStateSpec::new(self.clips.smoke_supply, None)];
                Ok(AnimStateMachine::new(&self.bank, &states, initial_state)?)
            }
        }
    }

    fn spawn_anim(&self, kind: EntityKind) -> Result<EntityAnim, StealthSimError> {
        let sm = self.build_state_machine(kind, 0)?;
        let player = sm.sync_player(&self.bank)?;
        Ok(EntityAnim { sm, player })
    }
}

/// Complete deterministic stealth dungeon heist simulation state.
pub struct StealthWorld {
    /// Current stage (`1..=3`).
    pub stage: u8,
    /// Overall game status (`Active`, `Victory`, `Defeat`).
    pub status: GameStatus,
    /// Current simulation tick counter.
    pub sim_tick: u64,
    /// Deterministic local PRNG state.
    pub rng_state: u64,
    /// Player thief HP `(current, max)`.
    pub hp: u16,
    /// Maximum thief HP (`6`).
    pub max_hp: u16,
    /// Remaining smoke bomb charges.
    pub smoke_bombs: u16,
    /// Total loot gems collected across the run.
    pub loot_collected: u32,
    /// Remaining loot gems in the current stage (`0` unlocks `exit_coord`).
    pub loot_remaining: u16,
    /// Total alerts triggered across the run.
    pub alerts_triggered: u32,
    /// Cumulative score.
    pub score: u32,
    /// Remaining dash boost ticks.
    pub dash_ticks: u16,
    /// Remaining dash cooldown ticks.
    pub dash_cooldown: u16,
    /// Remaining smoke deploy cooldown ticks.
    pub smoke_cooldown: u16,
    /// Remaining hurt invulnerability ticks.
    pub invuln_ticks: u16,
    /// Thief peek/facing X in pixels.
    pub aim_x: i16,
    /// Thief peek/facing Y in pixels.
    pub aim_y: i16,
    /// Previous frame held buttons for edge detection.
    pub prev_buttons: u64,
    /// Row-major `24 x 16` terrain grid.
    pub cells: [CellKind; STAGE_CELLS],
    /// Extraction gate coordinate for the current stage.
    pub exit_coord: NavCoord,
    /// Cached torch coordinates in the current stage.
    pub torch_coords: Vec<NavCoord>,
    /// Cached laser conduit coordinates in the current stage.
    pub laser_coords: Vec<NavCoord>,
    /// Active smoke-bomb clouds occluding FOV & lighting.
    pub smoke_clouds: Vec<SmokeCloud>,
    /// Generational entity handle allocator (`game-entity-handles`).
    pub entities: EntityAllocator,
    /// Canonical player thief handle.
    pub player_id: EntityId,
    /// Per-entity archetype (`SparseSet`).
    pub kinds: SparseSet<EntityKind>,
    /// Per-entity swept-AABB body (`SparseSet`).
    pub bodies: SparseSet<KinematicBody2D>,
    /// Per-guard patrol/vision/alert data (`SparseSet`).
    pub guards: SparseSet<GuardData>,
    /// Per-entity animation player (`SparseSet`).
    pub anims: SparseSet<EntityAnim>,
    /// Per-pickup metadata (`SparseSet`).
    pub pickups: SparseSet<PickupData>,
    /// `lighting2d-visibility` grid for player symmetric shadowcasting FOV, fog-of-war, & lighting.
    pub player_fov: VisibilityGrid,
    /// `lighting2d-visibility` pre-allocated scratch grid for guard vision cone LOS checks.
    pub guard_los: VisibilityGrid,
    /// `particles2d-pool` pre-allocated particle pool (embers, smoke puffs, sparkles, alert sparks).
    pub particles: ParticlePool,
    /// `game-grid-nav` navigation grid for guard A* pathing.
    pub nav: NavGrid,
    /// `game-grid-nav` scratch grid for weighted stealth autopilot A*.
    pub autopilot_nav: NavGrid,
    /// Pre-allocated A* scratch buffer.
    pub nav_scratch: NavScratch,
    /// `physics2d-kinematic` tile collider grid.
    pub collider: TileColliderGrid,
    /// `camera2d-viewport` pixel-snapped camera.
    pub camera: Camera2D,
    /// `1/2` rate parallax layer.
    pub parallax: ParallaxLayer,
    /// Deterministic system tick scheduler (`game-entity-handles`).
    pub scheduler: TickScheduler,
}

impl StealthWorld {
    /// Construct a new [`StealthWorld`] starting on `stage` (`1..=3`), loading stage data
    /// exclusively from a verified `GAP1` [`AssetPack`].
    pub fn new(
        stage: u8,
        seed: u64,
        pack: &AssetPack,
        bank: &StealthAnimBank,
    ) -> Result<Self, StealthSimError> {
        if !(1..=3).contains(&stage) {
            return Err(StealthSimError::InvalidStage(stage));
        }
        let layout = load_stage_from_pack(pack, stage)?;

        let viewport = ViewportRect::new(VIEWPORT_WIDTH_PX, VIEWPORT_HEIGHT_PX)?;
        let bounds = WorldBounds::from_pixels(
            0,
            0,
            i32::from(STAGE_COLS) * i32::from(TILE_PX),
            i32::from(STAGE_ROWS) * i32::from(TILE_PX),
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
        let mut camera = Camera2D::new(cam_cfg, seed)?;
        camera.snap_to_target(
            i32::from(layout.player_start.x) * TILE_SUBPX + 8 * SUBPX_PER_PX,
            i32::from(layout.player_start.y) * TILE_SUBPX + 8 * SUBPX_PER_PX,
        );
        let parallax = ParallaxLayer::new(
            1,
            2,
            1,
            2,
            u32::from(STAGE_COLS) * u32::from(TILE_PX),
            u32::from(STAGE_ROWS) * u32::from(TILE_PX),
        )?;

        let mut scheduler = TickScheduler::with_capacity(16)?;
        scheduler.register_system(SYS_ANIM, 0, 0, 1, 0)?;
        scheduler.register_system(SYS_GUARDS, 1, 0, 1, 0)?;
        scheduler.register_system(SYS_SMOKE_PARTICLES, 2, 0, 1, 0)?;

        let mut world = Self {
            stage,
            status: GameStatus::Active,
            sim_tick: 0,
            rng_state: seed,
            hp: 6,
            max_hp: 6,
            smoke_bombs: 3,
            loot_collected: 0,
            loot_remaining: 0,
            alerts_triggered: 0,
            score: 0,
            dash_ticks: 0,
            dash_cooldown: 0,
            smoke_cooldown: 0,
            invuln_ticks: 0,
            aim_x: 16,
            aim_y: 0,
            prev_buttons: 0,
            cells: [CellKind::Floor; STAGE_CELLS],
            exit_coord: layout.exit_coord,
            torch_coords: Vec::with_capacity(16),
            laser_coords: Vec::with_capacity(8),
            smoke_clouds: Vec::with_capacity(MAX_SMOKE_CLOUDS),
            entities: EntityAllocator::new(MAX_WORLD_ENTITIES)?,
            player_id: EntityId::new(0, INITIAL_GENERATION)?,
            kinds: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            bodies: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            guards: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            anims: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            pickups: SparseSet::with_capacity(MAX_WORLD_ENTITIES)?,
            player_fov: VisibilityGrid::new(STAGE_COLS, STAGE_ROWS)?,
            guard_los: VisibilityGrid::new(STAGE_COLS, STAGE_ROWS)?,
            particles: ParticlePool::new(
                STEALTH_PARTICLE_CAPACITY,
                OverflowPolicy::OverwriteOldest,
            )?,
            nav: NavGrid::new(STAGE_COLS, STAGE_ROWS, 1)?,
            autopilot_nav: NavGrid::new(STAGE_COLS, STAGE_ROWS, 1)?,
            nav_scratch: NavScratch::for_grid(STAGE_COLS, STAGE_ROWS)?,
            collider: TileColliderGrid::new(STAGE_COLS, STAGE_ROWS, TILE_SUBPX)?,
            camera,
            parallax,
            scheduler,
        };

        world.populate_stage(&layout, bank, None)?;
        Ok(world)
    }

    fn populate_stage(
        &mut self,
        layout: &StageLayout,
        bank: &StealthAnimBank,
        carry: Option<(u16, u16, u32, u32, u32)>,
    ) -> Result<(), StealthSimError> {
        self.stage = layout.stage;
        self.status = GameStatus::Active;
        self.cells = layout.cells;
        self.exit_coord = layout.exit_coord;
        self.torch_coords.clear();
        self.laser_coords.clear();
        self.smoke_clouds.clear();
        self.particles.clear();

        for (idx, &cell) in self.cells.iter().enumerate() {
            let coord = NavCoord::new(
                (idx % usize::from(STAGE_COLS)) as u16,
                (idx / usize::from(STAGE_COLS)) as u16,
            );
            if cell == CellKind::Torch {
                self.torch_coords.push(coord);
            } else if cell == CellKind::Laser {
                self.laser_coords.push(coord);
            }
        }

        sync_nav_from_cells(&self.cells, &mut self.nav)?;
        sync_nav_from_cells(&self.cells, &mut self.autopilot_nav)?;
        sync_collider_from_cells(&self.cells, self.lasers_active(), &mut self.collider)?;

        self.entities = EntityAllocator::new(MAX_WORLD_ENTITIES)?;
        self.kinds.clear();
        self.bodies.clear();
        self.guards.clear();
        self.anims.clear();
        self.pickups.clear();

        self.dash_ticks = 0;
        self.dash_cooldown = 0;
        self.smoke_cooldown = 0;
        self.invuln_ticks = 0;
        self.aim_x = 16;
        self.aim_y = 0;
        self.loot_remaining = 0;

        if let Some((hp, smoke_bombs, loot_collected, alerts, score)) = carry {
            self.hp = hp;
            self.smoke_bombs = smoke_bombs;
            self.loot_collected = loot_collected;
            self.alerts_triggered = alerts;
            self.score = score;
        }

        let pid = self.entities.spawn()?;
        self.player_id = pid;
        self.kinds
            .insert_alive(&self.entities, pid, EntityKind::Player)?;
        let px = i32::from(layout.player_start.x) * TILE_SUBPX + 2 * SUBPX_PER_PX;
        let py = i32::from(layout.player_start.y) * TILE_SUBPX + 2 * SUBPX_PER_PX;
        self.bodies.insert_alive(
            &self.entities,
            pid,
            KinematicBody2D::new(px, py, 12 * SUBPX_PER_PX, 12 * SUBPX_PER_PX)?,
        )?;
        self.anims
            .insert_alive(&self.entities, pid, bank.spawn_anim(EntityKind::Player)?)?;

        for sp in &layout.spawns {
            let id = self.entities.spawn()?;
            let bx = i32::from(sp.coord.x) * TILE_SUBPX + 2 * SUBPX_PER_PX;
            let by = i32::from(sp.coord.y) * TILE_SUBPX + 2 * SUBPX_PER_PX;
            match sp.kind {
                SpawnKind::GuardPatrol | SpawnKind::LanternSentinel => {
                    let kind = if sp.kind == SpawnKind::GuardPatrol {
                        EntityKind::GuardPatrol
                    } else {
                        EntityKind::LanternSentinel
                    };
                    let vision_radius = if sp.kind == SpawnKind::GuardPatrol {
                        GUARD_FOV_RADIUS
                    } else {
                        SENTINEL_FOV_RADIUS
                    };
                    self.kinds.insert_alive(&self.entities, id, kind)?;
                    self.bodies.insert_alive(
                        &self.entities,
                        id,
                        KinematicBody2D::new(bx, by, 12 * SUBPX_PER_PX, 12 * SUBPX_PER_PX)?,
                    )?;
                    let fdx =
                        (i32::from(sp.patrol_target.x) - i32::from(sp.coord.x)).signum() as i8;
                    let fdy =
                        (i32::from(sp.patrol_target.y) - i32::from(sp.coord.y)).signum() as i8;
                    self.guards.insert_alive(
                        &self.entities,
                        id,
                        GuardData {
                            home: sp.coord,
                            patrol_target: sp.patrol_target,
                            heading_to_target: true,
                            facing_dx: if fdx == 0 && fdy == 0 { 1 } else { fdx },
                            facing_dy: fdy,
                            state: GuardAlertState::Patrol,
                            awareness: 0,
                            target_coord: sp.patrol_target,
                            state_timer: 0,
                            vision_radius,
                            cooldown: 0,
                        },
                    )?;
                    self.anims
                        .insert_alive(&self.entities, id, bank.spawn_anim(kind)?)?;
                }
                SpawnKind::LootGem => {
                    self.loot_remaining = self.loot_remaining.saturating_add(1);
                    self.kinds
                        .insert_alive(&self.entities, id, EntityKind::LootGem)?;
                    self.bodies.insert_alive(
                        &self.entities,
                        id,
                        KinematicBody2D::new(bx, by, 12 * SUBPX_PER_PX, 12 * SUBPX_PER_PX)?,
                    )?;
                    self.pickups.insert_alive(
                        &self.entities,
                        id,
                        PickupData {
                            score_value: 250,
                            is_loot_gem: true,
                            smoke_grant: 0,
                        },
                    )?;
                    self.anims.insert_alive(
                        &self.entities,
                        id,
                        bank.spawn_anim(EntityKind::LootGem)?,
                    )?;
                }
                SpawnKind::SmokeSupply => {
                    self.kinds
                        .insert_alive(&self.entities, id, EntityKind::SmokeSupply)?;
                    self.bodies.insert_alive(
                        &self.entities,
                        id,
                        KinematicBody2D::new(bx, by, 12 * SUBPX_PER_PX, 12 * SUBPX_PER_PX)?,
                    )?;
                    self.pickups.insert_alive(
                        &self.entities,
                        id,
                        PickupData {
                            score_value: 75,
                            is_loot_gem: false,
                            smoke_grant: 1,
                        },
                    )?;
                    self.anims.insert_alive(
                        &self.entities,
                        id,
                        bank.spawn_anim(EntityKind::SmokeSupply)?,
                    )?;
                }
            }
        }

        self.player_fov.reset_fog();
        self.refresh_visibility_and_lighting()?;
        self.camera
            .snap_to_target(px + 6 * SUBPX_PER_PX, py + 6 * SUBPX_PER_PX);
        Ok(())
    }

    /// Returns `true` when laser tripwires are currently energized (on 50 ticks, off 40 ticks).
    pub const fn lasers_active(&self) -> bool {
        (self.sim_tick % 90) < 50
    }

    /// Return the player's current grid tile `(tx, ty)` clamped inside stage bounds.
    pub fn player_tile(&self) -> NavCoord {
        if let Some(body) = self.bodies.get(self.player_id) {
            body_center_tile(body)
        } else {
            NavCoord::new(1, 1)
        }
    }

    /// Return `(hp, max_hp)` of the thief.
    pub const fn player_hp(&self) -> (u16, u16) {
        (self.hp, self.max_hp)
    }

    /// Read terrain [`CellKind`] at `coord`.
    pub fn cell_at(&self, coord: NavCoord) -> Option<CellKind> {
        if coord.x >= STAGE_COLS || coord.y >= STAGE_ROWS {
            return None;
        }
        let idx = usize::from(coord.y) * usize::from(STAGE_COLS) + usize::from(coord.x);
        self.cells.get(idx).copied()
    }

    /// Collect all grid tiles currently covered by active smoke clouds into `out`.
    fn collect_smoke_tiles(&self, out: &mut [NavCoord; MAX_SMOKE_TILES]) -> usize {
        let mut count = 0_usize;
        for cloud in &self.smoke_clouds {
            if cloud.ttl_ticks == 0 {
                continue;
            }
            let offsets = [(0_i16, 0_i16), (1, 0), (-1, 0), (0, 1), (0, -1)];
            for (dx, dy) in offsets {
                if count >= MAX_SMOKE_TILES {
                    break;
                }
                let nx = cloud.center.x as i16 + dx;
                let ny = cloud.center.y as i16 + dy;
                if nx < 0 || ny < 0 || nx >= STAGE_COLS as i16 || ny >= STAGE_ROWS as i16 {
                    continue;
                }
                let c = NavCoord::new(nx as u16, ny as u16);
                if self.cell_at(c) != Some(CellKind::Wall) {
                    out[count] = c;
                    count += 1;
                }
            }
        }
        count
    }

    /// Check whether `coord` is covered by an active smoke cloud.
    pub fn is_tile_smoked(&self, coord: NavCoord) -> bool {
        for cloud in &self.smoke_clouds {
            if cloud.ttl_ticks > 0
                && coord.x.abs_diff(cloud.center.x) + coord.y.abs_diff(cloud.center.y) <= 1
            {
                return true;
            }
        }
        false
    }

    /// Recompute `lighting2d-visibility` FOV (fog-of-war) and multi-source dynamic torchlight.
    pub fn refresh_visibility_and_lighting(&mut self) -> Result<(), StealthSimError> {
        let mut smoke_tiles = [NavCoord::new(0, 0); MAX_SMOKE_TILES];
        let smoke_count = self.collect_smoke_tiles(&mut smoke_tiles);
        sync_visibility_opacities(
            &self.cells,
            &smoke_tiles[..smoke_count],
            &mut self.player_fov,
        )?;
        sync_visibility_opacities(
            &self.cells,
            &smoke_tiles[..smoke_count],
            &mut self.guard_los,
        )?;

        let mut lights = [LightSource::new(0, 0, 0, 0, 0); MAX_LIGHT_SOURCES];
        let mut light_len = 0_usize;

        // 1. Flickering stage wall torches (`CellKind::Torch`).
        for (idx, &tc) in self.torch_coords.iter().enumerate() {
            if light_len >= MAX_LIGHT_SOURCES {
                break;
            }
            let flicker = (((self.sim_tick.wrapping_add((idx as u64) * 7)) % 5) as u8) * 9;
            lights[light_len] = LightSource::new(
                i32::from(tc.x),
                i32::from(tc.y),
                6,
                205_u8.saturating_add(flicker),
                32,
            );
            light_len += 1;
        }

        // 2. Carried sentinel lanterns & alert pulses.
        for &(eid, kind) in self.kinds.iter() {
            if !kind.is_guard() || light_len >= MAX_LIGHT_SOURCES {
                continue;
            }
            let Some(gb) = self.bodies.get(eid) else {
                continue;
            };
            let gt = body_center_tile(gb);
            let is_alert = self
                .guards
                .get(eid)
                .map(|g| g.state == GuardAlertState::Alert)
                .unwrap_or(false);
            if kind == EntityKind::LanternSentinel {
                lights[light_len] = LightSource::new(i32::from(gt.x), i32::from(gt.y), 5, 220, 38);
                light_len += 1;
            } else if is_alert && (self.sim_tick / 4).is_multiple_of(2) {
                lights[light_len] = LightSource::new(i32::from(gt.x), i32::from(gt.y), 4, 185, 42);
                light_len += 1;
            }
        }

        // 3. Open Extraction Gate beacon.
        if self.loot_remaining == 0 && light_len < MAX_LIGHT_SOURCES {
            lights[light_len] = LightSource::new(
                i32::from(self.exit_coord.x),
                i32::from(self.exit_coord.y),
                4,
                195,
                40,
            );
            light_len += 1;
        }

        // 4. Thief subtle night-vision aura.
        let pt = self.player_tile();
        if light_len < MAX_LIGHT_SOURCES {
            lights[light_len] = LightSource::new(i32::from(pt.x), i32::from(pt.y), 2, 72, 28);
            light_len += 1;
        }

        self.player_fov
            .compute_lighting(&lights[..light_len], LightCombineMode::SaturatingAdd)?;
        self.player_fov
            .compute_fov(i32::from(pt.x), i32::from(pt.y), PLAYER_FOV_RADIUS)?;
        Ok(())
    }

    /// Advance the simulation by 1 deterministic fixed tick (`60 Hz` canonical step).
    pub fn step_tick(
        &mut self,
        action: &ActionFrame,
        bank: &StealthAnimBank,
        sfx: &mut SfxBank<4>,
        pack: &AssetPack,
    ) -> Result<(), StealthSimError> {
        if self.status != GameStatus::Active {
            self.sim_tick = self.sim_tick.saturating_add(1);
            let _ = self.particles.step(-4, 2)?;
            self.camera.step(0, 0, 0, 0);
            return Ok(());
        }

        self.sim_tick = self.sim_tick.saturating_add(1);
        let rising = action.held_buttons & !self.prev_buttons;

        self.dash_ticks = self.dash_ticks.saturating_sub(1);
        self.dash_cooldown = self.dash_cooldown.saturating_sub(1);
        self.smoke_cooldown = self.smoke_cooldown.saturating_sub(1);
        self.invuln_ticks = self.invuln_ticks.saturating_sub(1);

        // Synchronize laser hazard solidity in physics collider.
        sync_collider_from_cells(&self.cells, self.lasers_active(), &mut self.collider)?;

        // 1. Thief movement, dash, and smoke-bomb deployment.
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
            self.dash_cooldown = 32;
            self.invuln_ticks = self.invuln_ticks.max(10);
            if let Some(anim) = self.anims.get_mut(self.player_id) {
                let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_DASH)?;
            }
            if let Some(pb) = self.bodies.get(self.player_id).copied() {
                self.emit_dash_puffs(pb.x + pb.w / 2, pb.y + pb.h / 2)?;
            }
            self.camera.add_trauma(6_000);
            trigger_sfx_custom(sfx, sfx_dash())?;
        }

        if (rising & (1_u64 << BTN_SMOKE)) != 0 && self.smoke_bombs > 0 && self.smoke_cooldown == 0
        {
            self.deploy_smoke_bomb(sfx)?;
        }

        let player_tile_before = self.player_tile();
        let on_cistern = self.cell_at(player_tile_before) == Some(CellKind::Cistern);
        let move_speed = if self.dash_ticks > 0 {
            1_152
        } else if on_cistern {
            360
        } else {
            640
        };
        let dash_input_x = if self.dash_ticks > 0 && move_x == 0 && move_y == 0 {
            self.aim_x.signum() as i8
        } else {
            move_x
        };
        let dash_input_y = if self.dash_ticks > 0 && move_x == 0 && move_y == 0 {
            self.aim_y.signum() as i8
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

        let mut contacts = StepContacts::default();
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

        let explicit_aim = (action.held_buttons & (1_u64 << BTN_AIM_VECTOR)) != 0
            && (action.axes[AXIS_AIM_X] != 0 || action.axes[AXIS_AIM_Y] != 0);
        if explicit_aim {
            self.aim_x = action.axes[AXIS_AIM_X].clamp(-640, 640);
            self.aim_y = action.axes[AXIS_AIM_Y].clamp(-640, 640);
        } else if move_x != 0 || move_y != 0 {
            self.aim_x = i16::from(move_x) * 16;
            self.aim_y = i16::from(move_y) * 16;
        }

        if contacts.touching_hazard && self.dash_ticks == 0 && self.invuln_ticks == 0 {
            if let Some(pb) = self.bodies.get(self.player_id).copied() {
                self.emit_alert_sparks(pb.x + pb.w / 2, pb.y + pb.h / 2)?;
            }
            self.damage_player(1, sfx, bank)?;
        }

        if self.dash_ticks == 0 && self.invuln_ticks == 0 {
            if let Some(anim) = self.anims.get_mut(self.player_id) {
                let trig = if move_x != 0 || move_y != 0 {
                    TRIG_MOVE
                } else {
                    TRIG_IDLE
                };
                let _ = anim.sm.trigger(&mut anim.player, &bank.bank, trig)?;
            }
        }

        // 2. Refresh FOV & torchlight before guard vision checks so smoke occlusion is immediate!
        self.refresh_visibility_and_lighting()?;

        // 3. Plan and execute deterministic scheduled systems (`TickScheduler`).
        let mut due_ids = [0_u32; 8];
        let due_count = self.scheduler.plan_tick(self.sim_tick, &mut due_ids)?;
        for &sys_id in due_ids.iter().take(due_count) {
            match sys_id {
                SYS_ANIM => self.run_anim_system(bank)?,
                SYS_GUARDS => self.run_guard_system(bank, sfx)?,
                SYS_SMOKE_PARTICLES => self.run_smoke_and_particle_system()?,
                _ => {}
            }
        }

        // 4. Loot pickups & extraction gate progression.
        self.process_pickups(sfx)?;
        self.check_stage_progression(bank, sfx, pack)?;

        // 5. Update `camera2d-viewport`.
        if let Some(pb) = self.bodies.get(self.player_id) {
            let target_x = pb.x + pb.w / 2;
            let target_y = pb.y + pb.h / 2;
            let lx = self.aim_x.signum() as i8;
            let ly = self.aim_y.signum() as i8;
            self.camera.step(target_x, target_y, lx, ly);
        }

        self.prune_all_sparse_sets();
        self.prev_buttons = action.held_buttons;
        Ok(())
    }

    fn deploy_smoke_bomb(&mut self, sfx: &mut SfxBank<4>) -> Result<(), StealthSimError> {
        let center = self.player_tile();
        self.smoke_bombs = self.smoke_bombs.saturating_sub(1);
        self.smoke_cooldown = 24;
        if self.smoke_clouds.len() >= MAX_SMOKE_CLOUDS {
            self.smoke_clouds.remove(0);
        }
        self.smoke_clouds.push(SmokeCloud {
            center,
            ttl_ticks: 70,
        });

        if let Some(pb) = self.bodies.get(self.player_id).copied() {
            let spec = EmitterSpec {
                origin_x_q8: pb.x + pb.w / 2,
                origin_y_q8: pb.y + pb.h / 2,
                count: 32,
                speed_min_q8: Q8_ONE / 3,
                speed_max_q8: Q8_ONE + Q8_ONE / 2,
                gravity_y_q8: -4,
                drag_shift: 2,
                ttl_min: 24,
                ttl_max: 42,
                size_px: 3,
                color_start_rgba: 0xC4D0_DCE8,
                color_end_rgba: 0x4050_6400,
                kind: 2,
                spread_mask: 0xFF,
            };
            let seed = self.next_rng() ^ (self.sim_tick.wrapping_mul(0x9E37_79B9));
            let _ = self.particles.emit_burst(&spec, seed)?;
        }

        self.camera.add_trauma(5_000);
        trigger_sfx_custom(sfx, sfx_smoke_bomb())?;
        Ok(())
    }

    fn emit_dash_puffs(&mut self, x_q8: i32, y_q8: i32) -> Result<(), StealthSimError> {
        let spec = EmitterSpec {
            origin_x_q8: x_q8,
            origin_y_q8: y_q8,
            count: 8,
            speed_min_q8: Q8_ONE / 4,
            speed_max_q8: Q8_ONE,
            gravity_y_q8: 0,
            drag_shift: 2,
            ttl_min: 8,
            ttl_max: 14,
            size_px: 2,
            color_start_rgba: 0x68C8_F0FF,
            color_end_rgba: 0x2048_7000,
            kind: 3,
            spread_mask: 0xFF,
        };
        let seed = self.next_rng();
        let _ = self.particles.emit_burst(&spec, seed)?;
        Ok(())
    }

    fn emit_loot_sparkles(&mut self, x_q8: i32, y_q8: i32) -> Result<(), StealthSimError> {
        let spec = EmitterSpec {
            origin_x_q8: x_q8,
            origin_y_q8: y_q8,
            count: 16,
            speed_min_q8: Q8_ONE / 2,
            speed_max_q8: Q8_ONE * 2,
            gravity_y_q8: -6,
            drag_shift: 2,
            ttl_min: 12,
            ttl_max: 24,
            size_px: 2,
            color_start_rgba: 0xFFF0_64FF,
            color_end_rgba: 0x48FF_A800,
            kind: 4,
            spread_mask: 0xFF,
        };
        let seed = self.next_rng();
        let _ = self.particles.emit_burst(&spec, seed)?;
        Ok(())
    }

    fn emit_alert_sparks(&mut self, x_q8: i32, y_q8: i32) -> Result<(), StealthSimError> {
        let spec = EmitterSpec {
            origin_x_q8: x_q8,
            origin_y_q8: y_q8,
            count: 14,
            speed_min_q8: Q8_ONE / 2,
            speed_max_q8: Q8_ONE * 2,
            gravity_y_q8: -8,
            drag_shift: 2,
            ttl_min: 10,
            ttl_max: 20,
            size_px: 2,
            color_start_rgba: 0xFF38_48FF,
            color_end_rgba: 0xFFD0_2800,
            kind: 5,
            spread_mask: 0xFF,
        };
        let seed = self.next_rng();
        let _ = self.particles.emit_burst(&spec, seed)?;
        Ok(())
    }

    fn run_smoke_and_particle_system(&mut self) -> Result<(), StealthSimError> {
        // Decay active smoke clouds and emit gentle drifting wisps.
        for (idx, cloud) in self.smoke_clouds.iter_mut().enumerate() {
            cloud.ttl_ticks = cloud.ttl_ticks.saturating_sub(1);
            if cloud.ttl_ticks > 0 && self.sim_tick.wrapping_add(idx as u64).is_multiple_of(8) {
                let spec = EmitterSpec {
                    origin_x_q8: i32::from(cloud.center.x) * TILE_SUBPX + 8 * SUBPX_PER_PX,
                    origin_y_q8: i32::from(cloud.center.y) * TILE_SUBPX + 8 * SUBPX_PER_PX,
                    count: 3,
                    speed_min_q8: Q8_ONE / 4,
                    speed_max_q8: Q8_ONE / 2,
                    gravity_y_q8: -3,
                    drag_shift: 2,
                    ttl_min: 12,
                    ttl_max: 22,
                    size_px: 3,
                    color_start_rgba: 0xA8B8_C8B0,
                    color_end_rgba: 0x4050_6000,
                    kind: 2,
                    spread_mask: 0xFF,
                };
                let _ = self
                    .particles
                    .emit_burst(&spec, self.sim_tick.wrapping_add(idx as u64 * 31))?;
            }
        }
        self.smoke_clouds.retain(|c| c.ttl_ticks > 0);

        // Emit deterministic warm embers from visible wall torches.
        for (idx, &tc) in self.torch_coords.iter().enumerate() {
            if self
                .sim_tick
                .wrapping_add((idx as u64).wrapping_mul(2))
                .is_multiple_of(6)
            {
                let spec = EmitterSpec {
                    origin_x_q8: i32::from(tc.x) * TILE_SUBPX + 8 * SUBPX_PER_PX,
                    origin_y_q8: i32::from(tc.y) * TILE_SUBPX + 6 * SUBPX_PER_PX,
                    count: 2,
                    speed_min_q8: Q8_ONE / 6,
                    speed_max_q8: Q8_ONE / 2,
                    gravity_y_q8: -8,
                    drag_shift: 2,
                    ttl_min: 12,
                    ttl_max: 20,
                    size_px: 1,
                    color_start_rgba: 0xFFD8_48FF,
                    color_end_rgba: 0xFF40_1000,
                    kind: 1,
                    spread_mask: 0xFF,
                };
                let _ = self.particles.emit_burst(
                    &spec,
                    self.sim_tick.wrapping_mul(17).wrapping_add(idx as u64),
                )?;
            }
        }

        let _ = self.particles.step(-4, 2)?;
        Ok(())
    }

    fn run_anim_system(&mut self, bank: &StealthAnimBank) -> Result<(), StealthSimError> {
        let mut events_buf = [AnimEvent {
            clip_id: 0,
            frame_index: 0,
            event_tag: 0,
            tick_offset: 0,
        }; 16];
        for (_id, anim) in self.anims.iter_mut() {
            let _ = anim.sm.step_with_auto_transition(
                &mut anim.player,
                &bank.bank,
                1,
                &mut events_buf,
            )?;
        }
        Ok(())
    }

    fn run_guard_system(
        &mut self,
        bank: &StealthAnimBank,
        sfx: &mut SfxBank<4>,
    ) -> Result<(), StealthSimError> {
        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return Ok(());
        };
        let player_tile = body_center_tile(&pb);
        let player_in_shadow = self.cell_at(player_tile) == Some(CellKind::Shadow);
        let player_light = self
            .player_fov
            .light_level(i32::from(player_tile.x), i32::from(player_tile.y))
            .unwrap_or(0);
        let player_smoked = self.is_tile_smoked(player_tile);

        let guard_ids: Vec<(EntityId, EntityKind)> = self
            .kinds
            .iter()
            .filter_map(|&(id, k)| if k.is_guard() { Some((id, k)) } else { None })
            .collect();

        let mut caught_player = false;
        let mut new_alert_fx: Vec<(i32, i32)> = Vec::new();
        let mut path_buf = [NavCoord::new(0, 0); STAGE_CELLS];

        for (gid, _kind) in guard_ids {
            let Some(gb) = self.bodies.get(gid).copied() else {
                continue;
            };
            let gt = body_center_tile(&gb);
            let Some(mut gd) = self.guards.get(gid).copied() else {
                continue;
            };
            gd.cooldown = gd.cooldown.saturating_sub(1);

            // Check symmetric shadowcasting LOS from guard position (`lighting2d-visibility`).
            self.guard_los.reset_fog();
            self.guard_los
                .compute_fov(i32::from(gt.x), i32::from(gt.y), gd.vision_radius)?;

            let los_visible = self
                .guard_los
                .visibility(i32::from(player_tile.x), i32::from(player_tile.y))
                .unwrap_or(VisibilityState::Unexplored)
                == VisibilityState::Visible;

            let dx_tiles = i32::from(player_tile.x) - i32::from(gt.x);
            let dy_tiles = i32::from(player_tile.y) - i32::from(gt.y);
            let dist_manhattan = dx_tiles.abs() + dy_tiles.abs();
            let dot = dx_tiles * i32::from(gd.facing_dx) + dy_tiles * i32::from(gd.facing_dy);
            let in_cone = dot > 0 || dist_manhattan <= 1;

            let max_detect_dist = if player_smoked {
                0
            } else if player_in_shadow && player_light < 96 {
                2
            } else {
                i32::from(gd.vision_radius)
            };

            let sees_player = los_visible && in_cone && dist_manhattan <= max_detect_dist;

            let mut anim_trig: Option<TriggerId> = None;
            if sees_player {
                let gain = if player_light >= 128 { 34 } else { 20 };
                gd.awareness = gd.awareness.saturating_add(gain).min(100);
                gd.target_coord = player_tile;
                if gd.awareness >= 100 {
                    if gd.state != GuardAlertState::Alert {
                        self.alerts_triggered = self.alerts_triggered.saturating_add(1);
                        new_alert_fx.push((gb.x + gb.w / 2, gb.y));
                        anim_trig = Some(TRIG_ALERT);
                    }
                    gd.state = GuardAlertState::Alert;
                    gd.state_timer = 110;
                } else if gd.state == GuardAlertState::Patrol {
                    gd.state = GuardAlertState::Suspicious;
                    gd.state_timer = 60;
                    anim_trig = Some(TRIG_SUSPICIOUS);
                }
            } else {
                gd.awareness = gd.awareness.saturating_sub(4);
                if gd.state_timer > 0 {
                    gd.state_timer -= 1;
                } else if gd.state != GuardAlertState::Patrol {
                    gd.state = GuardAlertState::Patrol;
                    anim_trig = Some(TRIG_IDLE);
                }
            }

            let nav_goal = match gd.state {
                GuardAlertState::Patrol => {
                    let wp = if gd.heading_to_target {
                        gd.patrol_target
                    } else {
                        gd.home
                    };
                    if gt == wp {
                        gd.heading_to_target = !gd.heading_to_target;
                        if gd.heading_to_target {
                            gd.patrol_target
                        } else {
                            gd.home
                        }
                    } else {
                        wp
                    }
                }
                GuardAlertState::Suspicious | GuardAlertState::Alert => gd.target_coord,
            };

            let next_tile = if gt == nav_goal {
                gt
            } else {
                match self.nav.find_path_into(
                    gt,
                    nav_goal,
                    NavAlgorithm::AStar,
                    Topology::Cardinal4,
                    MAX_NAV_EXPANSIONS,
                    &mut self.nav_scratch,
                    &mut path_buf,
                )? {
                    NavOutcome::Found { path_len, .. } if path_len > 1 => path_buf[1],
                    _ => gt,
                }
            };

            let (move_x, move_y, _) = steer_toward_tile(&gb, next_tile);
            if move_x != 0 || move_y != 0 {
                if move_x.abs() >= move_y.abs() {
                    gd.facing_dx = move_x;
                    gd.facing_dy = 0;
                } else {
                    gd.facing_dx = 0;
                    gd.facing_dy = move_y;
                }

                let guard_speed = match gd.state {
                    GuardAlertState::Patrol => 224,
                    GuardAlertState::Suspicious => 288,
                    GuardAlertState::Alert => 384,
                };
                let phys_cfg = KinematicConfig {
                    gravity_subpx: 0,
                    max_fall_speed_subpx: 0,
                    max_move_speed_subpx: guard_speed,
                    accel_ground_subpx: guard_speed,
                    accel_air_subpx: guard_speed,
                    friction_ground_subpx: guard_speed,
                    jump_speed_subpx: 0,
                    jump_cut_num: 1,
                    jump_cut_den: 2,
                    coyote_window_ticks: 0,
                    jump_buffer_window_ticks: 0,
                    wall_slide_max_fall_subpx: 0,
                    max_substeps: 4,
                    clamp_to_world: true,
                };
                if let Some(gb_mut) = self.bodies.get_mut(gid) {
                    let _ = self.collider.step_topdown_body(
                        gb_mut,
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

            if aabb_intersects([gb.x, gb.y, gb.w, gb.h], [pb.x, pb.y, pb.w, pb.h])
                && gd.cooldown == 0
                && !player_smoked
                && self.invuln_ticks == 0
            {
                caught_player = true;
                gd.cooldown = 36;
            }

            let _ = self.guards.insert(gid, gd);
            if let Some(trig) = anim_trig {
                if let Some(anim) = self.anims.get_mut(gid) {
                    let _ = anim.sm.trigger(&mut anim.player, &bank.bank, trig)?;
                }
            }
        }

        if !new_alert_fx.is_empty() {
            trigger_sfx_custom(sfx, sfx_alert())?;
            for (ax, ay) in new_alert_fx {
                self.emit_alert_sparks(ax, ay)?;
            }
        }
        if caught_player {
            self.damage_player(1, sfx, bank)?;
        }

        Ok(())
    }

    fn damage_player(
        &mut self,
        amount: u16,
        sfx: &mut SfxBank<4>,
        bank: &StealthAnimBank,
    ) -> Result<(), StealthSimError> {
        if self.invuln_ticks > 0 || amount == 0 {
            return Ok(());
        }
        self.hp = self.hp.saturating_sub(amount);
        self.invuln_ticks = 30;
        if let Some(anim) = self.anims.get_mut(self.player_id) {
            let _ = anim.sm.trigger(&mut anim.player, &bank.bank, TRIG_HURT)?;
        }
        self.camera.add_trauma(18_000);
        trigger_sfx_custom(sfx, sfx_player_hurt())?;
        if self.hp == 0 {
            self.status = GameStatus::Defeat;
        }
        Ok(())
    }

    fn process_pickups(&mut self, sfx: &mut SfxBank<4>) -> Result<(), StealthSimError> {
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
                if p.is_loot_gem {
                    self.loot_collected = self.loot_collected.saturating_add(1);
                    self.loot_remaining = self.loot_remaining.saturating_sub(1);
                    self.emit_loot_sparkles(eb.x + eb.w / 2, eb.y + eb.h / 2)?;
                    trigger_sfx_preset(sfx, SfxPreset::CoinInsert)?;
                } else {
                    self.smoke_bombs = self.smoke_bombs.saturating_add(p.smoke_grant).min(6);
                    trigger_sfx_custom(sfx, sfx_smoke_supply())?;
                }
            }
            let _ = self.entities.despawn(pid);
        }
        Ok(())
    }

    fn check_stage_progression(
        &mut self,
        bank: &StealthAnimBank,
        sfx: &mut SfxBank<4>,
        pack: &AssetPack,
    ) -> Result<(), StealthSimError> {
        if self.loot_remaining > 0 {
            return Ok(());
        }
        let pt = self.player_tile();
        if pt != self.exit_coord {
            return Ok(());
        }
        if self.stage < 3 {
            let next_stage = self.stage + 1;
            let carry_hp = self.hp.saturating_add(1).min(self.max_hp);
            let carry_smoke = self.smoke_bombs.max(2);
            let next_score = self.score.saturating_add(400);
            let layout = load_stage_from_pack(pack, next_stage)?;
            self.populate_stage(
                &layout,
                bank,
                Some((
                    carry_hp,
                    carry_smoke,
                    self.loot_collected,
                    self.alerts_triggered,
                    next_score,
                )),
            )?;
            trigger_sfx_custom(sfx, sfx_stage_clear())?;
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
        let _ = self.guards.prune_stale(&self.entities);
        let _ = self.anims.prune_stale(&self.entities);
        let _ = self.pickups.prune_stale(&self.entities);
    }

    fn next_rng(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Emit strictly pure-integer [`DrawCommand`]s into `list` and finalize the
    /// [`FinalizedFrame`] (`game-render-list`), encoding `lighting2d-visibility` FOV/fog-of-war,
    /// dynamic multi-source torchlight, and `particles2d-pool` bursts.
    pub fn emit_render_list<'a>(
        &self,
        list: &'a mut RenderList,
        bank: &StealthAnimBank,
    ) -> Result<FinalizedFrame<'a>, StealthSimError> {
        list.begin_frame(self.sim_tick, VIEWPORT_WIDTH_PX, VIEWPORT_HEIGHT_PX)?;

        let clear_rgba = match self.stage {
            2 => 0x060E_16FF,
            3 => 0x1008_16FF,
            _ => 0x0709_12FF,
        };
        list.submit_clear(LAYER_CLEAR, 0, clear_rgba)?;

        let bank_idx = match self.stage {
            2 => 1_u8,
            3 => 2_u8,
            _ => 0_u8,
        };

        // 1. Parallax background grid via `camera2d-viewport`.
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

        // 2. Visible terrain tiles + `lighting2d-visibility` fog-of-war & lighting shading.
        let exit_open = self.loot_remaining == 0;
        let vis_range = self.camera.visible_tile_range(
            TILE_PX,
            TILE_PX,
            u32::from(STAGE_COLS),
            u32::from(STAGE_ROWS),
            1,
        )?;
        for ty in vis_range.min_ty..vis_range.max_ty {
            for tx in vis_range.min_tx..vis_range.max_tx {
                let idx = (ty as usize) * usize::from(STAGE_COLS) + (tx as usize);
                let Some(&cell) = self.cells.get(idx) else {
                    continue;
                };
                let (sx, sy) = self
                    .camera
                    .world_to_screen_px((tx as i32) * TILE_SUBPX, (ty as i32) * TILE_SUBPX);
                let vis = self
                    .player_fov
                    .visibility(tx as i32, ty as i32)
                    .unwrap_or(VisibilityState::Unexplored);

                match vis {
                    VisibilityState::Unexplored => {
                        list.fill_rect(
                            LAYER_LIGHTING_FOG,
                            ty as i32,
                            IntRect::new(sx, sy, TILE_PX, TILE_PX),
                            0x0507_0FFF,
                        )?;
                    }
                    VisibilityState::Explored => {
                        let tcell = cell.to_tile_cell(self.stage, exit_open);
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
                        list.fill_rect(
                            LAYER_LIGHTING_FOG,
                            ty as i32,
                            IntRect::new(sx, sy, TILE_PX, TILE_PX),
                            0x070B_16B4,
                        )?;
                    }
                    VisibilityState::Visible => {
                        let tcell = cell.to_tile_cell(self.stage, exit_open);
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
                        let light = self
                            .player_fov
                            .light_level(tx as i32, ty as i32)
                            .unwrap_or(0);
                        if light < 140 {
                            let shadow_alpha = (((140_u16 - u16::from(light)) * 165) / 140) as u32;
                            let shadow_rgba = 0x0608_1400 | shadow_alpha;
                            list.fill_rect(
                                LAYER_LIGHTING_FOG,
                                ty as i32,
                                IntRect::new(sx, sy, TILE_PX, TILE_PX),
                                shadow_rgba,
                            )?;
                        } else if light > 170 {
                            let warm_alpha = (u32::from(light - 170) / 3).min(36);
                            let warm_rgba = 0xFFA4_3200 | warm_alpha;
                            list.fill_rect(
                                LAYER_LIGHTING_FOG,
                                ty as i32,
                                IntRect::new(sx, sy, TILE_PX, TILE_PX),
                                warm_rgba,
                            )?;
                        }
                    }
                }
            }
        }

        // 3. Active laser beams, guard vision sightlines, and thief peek line (`DrawCommand::Line`).
        if self.lasers_active() {
            for &lc in &self.laser_coords {
                let vis = self
                    .player_fov
                    .visibility(i32::from(lc.x), i32::from(lc.y))
                    .unwrap_or(VisibilityState::Unexplored);
                if vis != VisibilityState::Visible {
                    continue;
                }
                let (sx, sy) = self.camera.world_to_screen_px(
                    i32::from(lc.x) * TILE_SUBPX + 8 * SUBPX_PER_PX,
                    i32::from(lc.y) * TILE_SUBPX + 8 * SUBPX_PER_PX,
                );
                list.line(LAYER_TELEGRAPHS, sy, sx - 6, sy, sx + 6, sy, 0xFF28_48FF)?;
            }
        }

        for &(eid, kind) in self.kinds.iter() {
            if !kind.is_guard() {
                continue;
            }
            let Some(gb) = self.bodies.get(eid) else {
                continue;
            };
            let gt = body_center_tile(gb);
            if self
                .player_fov
                .visibility(i32::from(gt.x), i32::from(gt.y))
                .unwrap_or(VisibilityState::Unexplored)
                != VisibilityState::Visible
            {
                continue;
            }
            if let Some(gd) = self.guards.get(eid) {
                let (gx, gy) = self
                    .camera
                    .world_to_screen_px(gb.x + gb.w / 2, gb.y + gb.h / 2);
                let ray_px = i32::from(gd.vision_radius) * 5;
                let line_col = match gd.state {
                    GuardAlertState::Alert => 0xFF30_44FF,
                    GuardAlertState::Suspicious => 0xFFD0_40FF,
                    GuardAlertState::Patrol => 0x90B0_D8FF,
                };
                list.line(
                    LAYER_TELEGRAPHS,
                    gy,
                    gx,
                    gy,
                    gx + i32::from(gd.facing_dx) * ray_px,
                    gy + i32::from(gd.facing_dy) * ray_px,
                    line_col,
                )?;
            }
        }

        if let Some(pb) = self.bodies.get(self.player_id) {
            let (px, py) = self
                .camera
                .world_to_screen_px(pb.x + pb.w / 2, pb.y + pb.h / 2);
            let (dx, dy) = normalize_aim_px(self.aim_x, self.aim_y, 14);
            let reticle_color = if self.dash_ticks > 0 {
                0x68E8_FFFF
            } else {
                0x90C8_E8FF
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

        // 4. Smoke-cloud visual puffs (for tiles visible in player FOV).
        let mut smoke_tiles = [NavCoord::new(0, 0); MAX_SMOKE_TILES];
        let smoke_count = self.collect_smoke_tiles(&mut smoke_tiles);
        for &sc in &smoke_tiles[..smoke_count] {
            let (sx, sy) = self
                .camera
                .world_to_screen_px(i32::from(sc.x) * TILE_SUBPX, i32::from(sc.y) * TILE_SUBPX);
            list.submit(
                LAYER_ENTITIES,
                sy + 16,
                DrawCommand::Sprite {
                    sheet_id: 0,
                    frame_index: sprite_tile::SMOKE_PUFF,
                    dst_x: sx,
                    dst_y: sy,
                    width: TILE_PX,
                    height: TILE_PX,
                    flip_flags: 0,
                    palette_bank: 4,
                    tint_rgba: 0xD0DC_E8CC,
                },
            )?;
        }

        // 5. Y-sorted entities filtered by `lighting2d-visibility` FOV.
        for &(eid, kind) in self.kinds.iter() {
            let Some(body) = self.bodies.get(eid) else {
                continue;
            };
            let tile = body_center_tile(body);
            let vis = self
                .player_fov
                .visibility(i32::from(tile.x), i32::from(tile.y))
                .unwrap_or(VisibilityState::Unexplored);
            if kind != EntityKind::Player && vis != VisibilityState::Visible {
                continue;
            }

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
                    (sprite_tile::THIEF_IDLE_0, false, false, 0, 0)
                }
            } else {
                (sprite_tile::THIEF_IDLE_0, false, false, 0, 0)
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
                EntityKind::GuardPatrol => 1,
                EntityKind::LanternSentinel => 2,
                EntityKind::LootGem => 3,
                EntityKind::SmokeSupply => 4,
            };
            let light = self
                .player_fov
                .light_level(i32::from(tile.x), i32::from(tile.y))
                .unwrap_or(128);
            let tint_rgba = if kind == EntityKind::Player && self.dash_ticks > 0 {
                0x80F0_FFFF
            } else if light < 96 {
                0x90A0_C0FF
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

        // 6. `particles2d-pool` live particles emitted as `DrawCommand::FillRect`.
        let mut particle_err: Option<StealthSimError> = None;
        self.particles.visit_live(|p, color_rgba| {
            if particle_err.is_some() {
                return;
            }
            let tx = (p.pos_x_q8.div_euclid(TILE_SUBPX)).clamp(0, i32::from(STAGE_COLS) - 1);
            let ty = (p.pos_y_q8.div_euclid(TILE_SUBPX)).clamp(0, i32::from(STAGE_ROWS) - 1);
            if self
                .player_fov
                .visibility(tx, ty)
                .unwrap_or(VisibilityState::Unexplored)
                != VisibilityState::Visible
            {
                return;
            }
            let (sx, sy) = self.camera.world_to_screen_px(p.pos_x_q8, p.pos_y_q8);
            let size = u16::from(p.size_px.max(1));
            if let Err(e) = list.fill_rect(
                LAYER_PARTICLES,
                sy,
                IntRect::new(sx, sy, size, size),
                color_rgba,
            ) {
                particle_err = Some(StealthSimError::RenderList(e));
            }
        });
        if let Some(err) = particle_err {
            return Err(err);
        }

        // 7. Scissored top HUD bar (`PushClip` -> `FillRect` -> `PopClip`).
        list.push_clip(LAYER_HUD, 0, IntRect::new(0, 0, VIEWPORT_WIDTH_PX, 12))?;
        list.fill_rect(
            LAYER_HUD,
            0,
            IntRect::new(0, 0, VIEWPORT_WIDTH_PX, 12),
            0x090C_18FF,
        )?;

        for i in 0..usize::from(self.max_hp.min(8)) {
            let color = if i < usize::from(self.hp) {
                0x3CE0_78FF
            } else {
                0x3820_28FF
            };
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(4 + (i as i32) * 7, 3, 5, 6),
                color,
            )?;
        }

        for s in 0..usize::from(self.smoke_bombs.min(6)) {
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(68 + (s as i32) * 7, 3, 5, 6),
                0x60C8_F0FF,
            )?;
        }

        let gems_left = usize::from(self.loot_remaining.min(6));
        for g in 0..gems_left {
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(124 + (g as i32) * 7, 3, 5, 6),
                0xFFD8_48FF,
            )?;
        }

        // Player light exposure gauge.
        let pt = self.player_tile();
        let light_lvl = self
            .player_fov
            .light_level(i32::from(pt.x), i32::from(pt.y))
            .unwrap_or(0);
        let light_w = ((u32::from(light_lvl) * 44) / 255).max(2) as u16;
        let light_col = if light_lvl >= 140 {
            0xFF90_38FF
        } else {
            0x4878_C8FF
        };
        list.fill_rect(LAYER_HUD, 0, IntRect::new(182, 4, light_w, 4), light_col)?;

        // Stage indicator pips (1..=3).
        for st in 0..3_usize {
            let col = if st < usize::from(self.stage) {
                0x50E8_90FF
            } else {
                0x2830_44FF
            };
            list.fill_rect(
                LAYER_HUD,
                0,
                IntRect::new(286 + (st as i32) * 9, 3, 6, 6),
                col,
            )?;
        }

        list.pop_clip(LAYER_HUD, 0)?;

        Ok(list.finalize()?)
    }

    /// Autonomous deterministic stealth autopilot deciding the next [`InputState`].
    ///
    /// - Uses `lighting2d-visibility` FOV/light levels and `game-grid-nav` weighted A*
    ///   (`autopilot_nav`) to avoid guard danger zones and active laser tripwires.
    /// - Exercises a smoke bomb deployment at `session_tick == 25` (and when threatened).
    /// - Exercises a deterministic SHA-256 checkpoint rewind once at `session_tick == 75`.
    /// - Collects all Loot Gems and reaches the Extraction Gate across all 3 stages!
    pub fn decide_demo_input(
        &mut self,
        session_tick: u64,
        demo_smoke_tested: &mut bool,
        demo_rewind_tested: &mut bool,
    ) -> InputState {
        let mut buttons = 0_u64;
        let axes = [0_i16; 16];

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

        if !*demo_smoke_tested
            && session_tick == 25
            && self.smoke_bombs > 0
            && self.smoke_cooldown == 0
        {
            *demo_smoke_tested = true;
            buttons |= 1_u64 << BTN_SMOKE;
        }

        let Some(pb) = self.bodies.get(self.player_id).copied() else {
            return InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes,
            };
        };
        let player_t = body_center_tile(&pb);

        // Rebuild dynamic stealth weights in `autopilot_nav` from base terrain + guard zones.
        let _ = sync_nav_from_cells(&self.cells, &mut self.autopilot_nav);
        let lasers_on = self.lasers_active();
        if lasers_on {
            for &lc in &self.laser_coords {
                let _ = self.autopilot_nav.set_cost(lc, 16);
            }
        }

        let mut nearest_guard_dist = u16::MAX;
        for &(eid, kind) in self.kinds.iter() {
            if !kind.is_guard() {
                continue;
            }
            let Some(gb) = self.bodies.get(eid) else {
                continue;
            };
            let gt = body_center_tile(gb);
            let d = gt.x.abs_diff(player_t.x) + gt.y.abs_diff(player_t.y);
            if d < nearest_guard_dist {
                nearest_guard_dist = d;
            }
            for dy in -2_i16..=2 {
                for dx in -2_i16..=2 {
                    let nx = gt.x as i16 + dx;
                    let ny = gt.y as i16 + dy;
                    if nx >= 0 && ny >= 0 && nx < STAGE_COLS as i16 && ny < STAGE_ROWS as i16 {
                        let c = NavCoord::new(nx as u16, ny as u16);
                        if self.autopilot_nav.is_passable(c).unwrap_or(false) && c != player_t {
                            let weight = if dx.abs() + dy.abs() <= 1 { 40 } else { 18 };
                            let _ = self.autopilot_nav.set_cost(c, weight);
                        }
                    }
                }
            }
        }

        if nearest_guard_dist <= 3
            && !self.is_tile_smoked(player_t)
            && self.smoke_bombs > 0
            && self.smoke_cooldown == 0
        {
            buttons |= 1_u64 << BTN_SMOKE;
        }
        if nearest_guard_dist <= 2 && self.dash_cooldown == 0 {
            buttons |= 1_u64 << BTN_DASH;
        }

        // Choose nearest LootGem, or SmokeSupply if out of smoke, or ExitGate once unlocked.
        let mut best_target = self.exit_coord;
        if self.loot_remaining > 0 {
            let mut best_dist = u16::MAX;
            for &(pid, pdata) in self.pickups.iter() {
                if !pdata.is_loot_gem && self.smoke_bombs > 0 {
                    continue;
                }
                if let Some(eb) = self.bodies.get(pid) {
                    let pt = body_center_tile(eb);
                    let d = pt.x.abs_diff(player_t.x) + pt.y.abs_diff(player_t.y);
                    let effective = if pdata.is_loot_gem { d } else { d + 3 };
                    if effective < best_dist {
                        best_dist = effective;
                        best_target = pt;
                    }
                }
            }
        }

        let mut path_buf = [NavCoord::new(0, 0); STAGE_CELLS];
        let next_tile = match self.autopilot_nav.find_path_into(
            player_t,
            best_target,
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut self.nav_scratch,
            &mut path_buf,
        ) {
            Ok(NavOutcome::Found { path_len, .. }) if path_len > 1 => path_buf[1],
            _ => best_target,
        };

        // Dash cleanly across active laser if next step is energized.
        if lasers_on && self.cell_at(next_tile) == Some(CellKind::Laser) && self.dash_cooldown == 0
        {
            buttons |= 1_u64 << BTN_DASH;
        }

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

    /// Encode full simulation state into `out` using strict little-endian `ST21` format.
    pub fn encode_checkpoint_into(&self, out: &mut [u8]) -> Result<usize, StealthSimError> {
        let mut w = ByteWriter::new(out);
        w.write_bytes(&CHECKPOINT_MAGIC)?;
        w.write_u8(self.stage)?;
        w.write_u8(self.status as u8)?;
        w.write_u64(self.sim_tick)?;
        w.write_u64(self.rng_state)?;
        w.write_u16(self.hp)?;
        w.write_u16(self.max_hp)?;
        w.write_u16(self.smoke_bombs)?;
        w.write_u32(self.loot_collected)?;
        w.write_u16(self.loot_remaining)?;
        w.write_u32(self.alerts_triggered)?;
        w.write_u32(self.score)?;
        w.write_u16(self.dash_ticks)?;
        w.write_u16(self.dash_cooldown)?;
        w.write_u16(self.smoke_cooldown)?;
        w.write_u16(self.invuln_ticks)?;
        w.write_i16(self.aim_x)?;
        w.write_i16(self.aim_y)?;
        w.write_u64(self.prev_buttons)?;
        w.write_u64(self.player_id.to_u64())?;
        w.write_u16(self.exit_coord.x)?;
        w.write_u16(self.exit_coord.y)?;

        let (cx, cy) = self.camera.center_subpx();
        w.write_i32(cx)?;
        w.write_i32(cy)?;
        w.write_u16(self.camera.trauma())?;

        for &c in &self.cells {
            w.write_u8(c.to_u8())?;
        }

        w.write_u16(self.smoke_clouds.len() as u16)?;
        for sc in &self.smoke_clouds {
            w.write_u16(sc.center.x)?;
            w.write_u16(sc.center.y)?;
            w.write_u16(sc.ttl_ticks)?;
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

        w.write_u16(self.guards.len() as u16)?;
        for (id, g) in self.guards.iter() {
            w.write_u64(id.to_u64())?;
            w.write_u16(g.home.x)?;
            w.write_u16(g.home.y)?;
            w.write_u16(g.patrol_target.x)?;
            w.write_u16(g.patrol_target.y)?;
            w.write_u8(u8::from(g.heading_to_target))?;
            w.write_i8(g.facing_dx)?;
            w.write_i8(g.facing_dy)?;
            w.write_u8(g.state.to_u8())?;
            w.write_u16(g.awareness)?;
            w.write_u16(g.target_coord.x)?;
            w.write_u16(g.target_coord.y)?;
            w.write_u16(g.state_timer)?;
            w.write_u16(g.vision_radius)?;
            w.write_u16(g.cooldown)?;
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
            w.write_u8(u8::from(p.is_loot_gem))?;
            w.write_u16(p.smoke_grant)?;
        }

        Ok(w.cursor)
    }

    /// Decode and validate a checkpoint payload (`ST21`) into a fresh [`StealthWorld`].
    pub fn decode_checkpoint(
        bytes: &[u8],
        pack: &AssetPack,
        bank: &StealthAnimBank,
    ) -> Result<Self, StealthSimError> {
        let mut r = ByteReader::new(bytes);
        let magic = r.read_exact::<4>()?;
        if magic != CHECKPOINT_MAGIC {
            return Err(StealthSimError::CorruptCheckpoint("invalid magic"));
        }
        let stage = r.read_u8()?;
        if !(1..=3).contains(&stage) {
            return Err(StealthSimError::CorruptCheckpoint("invalid stage"));
        }
        let status = GameStatus::from_u8(r.read_u8()?)
            .ok_or(StealthSimError::CorruptCheckpoint("invalid status"))?;
        let sim_tick = r.read_u64()?;
        let rng_state = r.read_u64()?;
        let hp = r.read_u16()?;
        let max_hp = r.read_u16()?;
        let smoke_bombs = r.read_u16()?;
        let loot_collected = r.read_u32()?;
        let loot_remaining = r.read_u16()?;
        let alerts_triggered = r.read_u32()?;
        let score = r.read_u32()?;
        let dash_ticks = r.read_u16()?;
        let dash_cooldown = r.read_u16()?;
        let smoke_cooldown = r.read_u16()?;
        let invuln_ticks = r.read_u16()?;
        let aim_x = r.read_i16()?;
        let aim_y = r.read_i16()?;
        let prev_buttons = r.read_u64()?;
        let player_id = EntityId::from_u64(r.read_u64()?)
            .map_err(|_| StealthSimError::CorruptCheckpoint("invalid player_id"))?;
        let exit_x = r.read_u16()?;
        let exit_y = r.read_u16()?;
        if exit_x >= STAGE_COLS || exit_y >= STAGE_ROWS {
            return Err(StealthSimError::CorruptCheckpoint(
                "exit_coord out of bounds",
            ));
        }

        let cam_x = r.read_i32()?;
        let cam_y = r.read_i32()?;
        let cam_trauma = r.read_u16()?;

        let mut cells = [CellKind::Floor; STAGE_CELLS];
        for dst in &mut cells {
            *dst = CellKind::from_u8(r.read_u8()?)
                .ok_or(StealthSimError::CorruptCheckpoint("invalid terrain cell"))?;
        }

        let smoke_len = usize::from(r.read_u16()?);
        if smoke_len > MAX_SMOKE_CLOUDS {
            return Err(StealthSimError::CorruptCheckpoint(
                "smoke cloud count out of bounds",
            ));
        }
        let mut smoke_clouds = Vec::with_capacity(smoke_len);
        for _ in 0..smoke_len {
            let sx = r.read_u16()?;
            let sy = r.read_u16()?;
            let ttl = r.read_u16()?;
            if sx >= STAGE_COLS || sy >= STAGE_ROWS {
                return Err(StealthSimError::CorruptCheckpoint(
                    "smoke center out of bounds",
                ));
            }
            smoke_clouds.push(SmokeCloud {
                center: NavCoord::new(sx, sy),
                ttl_ticks: ttl,
            });
        }

        let slot_cap = usize::from(r.read_u16()?);
        if slot_cap != MAX_WORLD_ENTITIES {
            return Err(StealthSimError::CorruptCheckpoint("slot capacity mismatch"));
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
                return Err(StealthSimError::CorruptCheckpoint(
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
                    return Err(StealthSimError::CorruptCheckpoint("allocator slot order"));
                }
                let target_alive_gen = if slot_alive[s] {
                    slot_gen[s]
                } else {
                    if slot_gen[s] < 2 {
                        return Err(StealthSimError::CorruptCheckpoint(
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
            return Err(StealthSimError::CorruptCheckpoint("player_id not alive"));
        }

        let mut world = Self::new(stage, rng_state, pack, bank)?;
        world.cells = cells;
        world.torch_coords.clear();
        world.laser_coords.clear();
        for (idx, &cell) in world.cells.iter().enumerate() {
            let c = NavCoord::new(
                (idx % usize::from(STAGE_COLS)) as u16,
                (idx / usize::from(STAGE_COLS)) as u16,
            );
            if cell == CellKind::Torch {
                world.torch_coords.push(c);
            } else if cell == CellKind::Laser {
                world.laser_coords.push(c);
            }
        }

        world.status = status;
        world.sim_tick = sim_tick;
        world.rng_state = rng_state;
        world.hp = hp;
        world.max_hp = max_hp;
        world.smoke_bombs = smoke_bombs;
        world.loot_collected = loot_collected;
        world.loot_remaining = loot_remaining;
        world.alerts_triggered = alerts_triggered;
        world.score = score;
        world.dash_ticks = dash_ticks;
        world.dash_cooldown = dash_cooldown;
        world.smoke_cooldown = smoke_cooldown;
        world.invuln_ticks = invuln_ticks;
        world.aim_x = aim_x;
        world.aim_y = aim_y;
        world.prev_buttons = prev_buttons;
        world.player_id = player_id;
        world.exit_coord = NavCoord::new(exit_x, exit_y);
        world.smoke_clouds = smoke_clouds;

        sync_nav_from_cells(&world.cells, &mut world.nav)?;
        sync_nav_from_cells(&world.cells, &mut world.autopilot_nav)?;
        sync_collider_from_cells(&world.cells, world.lasers_active(), &mut world.collider)?;

        world.entities = entities;
        world.kinds.clear();
        world.bodies.clear();
        world.guards.clear();
        world.anims.clear();
        world.pickups.clear();
        world.particles.clear();

        world.camera.snap_to_target(cam_x, cam_y);
        world.camera.add_trauma(cam_trauma);

        let kind_len = usize::from(r.read_u16()?);
        if kind_len > MAX_WORLD_ENTITIES {
            return Err(StealthSimError::CorruptCheckpoint("kinds count too large"));
        }
        for _ in 0..kind_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| StealthSimError::CorruptCheckpoint("bad kind entity"))?;
            let kind = EntityKind::from_u8(r.read_u8()?)
                .ok_or(StealthSimError::CorruptCheckpoint("bad entity kind"))?;
            world.kinds.insert_alive(&world.entities, id, kind)?;
        }

        let body_len = usize::from(r.read_u16()?);
        if body_len > MAX_WORLD_ENTITIES {
            return Err(StealthSimError::CorruptCheckpoint("bodies count too large"));
        }
        for _ in 0..body_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| StealthSimError::CorruptCheckpoint("bad body entity"))?;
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

        let guard_len = usize::from(r.read_u16()?);
        if guard_len > MAX_WORLD_ENTITIES {
            return Err(StealthSimError::CorruptCheckpoint("guards count too large"));
        }
        for _ in 0..guard_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| StealthSimError::CorruptCheckpoint("bad guard entity"))?;
            let hx = r.read_u16()?;
            let hy = r.read_u16()?;
            let px = r.read_u16()?;
            let py = r.read_u16()?;
            let heading = r.read_bool()?;
            let fdx = r.read_i8()?;
            let fdy = r.read_i8()?;
            let state = GuardAlertState::from_u8(r.read_u8()?)
                .ok_or(StealthSimError::CorruptCheckpoint("bad guard state"))?;
            let awareness = r.read_u16()?;
            let tx = r.read_u16()?;
            let ty = r.read_u16()?;
            let state_timer = r.read_u16()?;
            let vision_radius = r.read_u16()?;
            let cooldown = r.read_u16()?;
            if hx >= STAGE_COLS
                || hy >= STAGE_ROWS
                || px >= STAGE_COLS
                || py >= STAGE_ROWS
                || tx >= STAGE_COLS
                || ty >= STAGE_ROWS
            {
                return Err(StealthSimError::CorruptCheckpoint(
                    "guard coord out of bounds",
                ));
            }
            world.guards.insert_alive(
                &world.entities,
                id,
                GuardData {
                    home: NavCoord::new(hx, hy),
                    patrol_target: NavCoord::new(px, py),
                    heading_to_target: heading,
                    facing_dx: fdx,
                    facing_dy: fdy,
                    state,
                    awareness,
                    target_coord: NavCoord::new(tx, ty),
                    state_timer,
                    vision_radius,
                    cooldown,
                },
            )?;
        }

        let anim_len = usize::from(r.read_u16()?);
        if anim_len > MAX_WORLD_ENTITIES {
            return Err(StealthSimError::CorruptCheckpoint("anims count too large"));
        }
        for _ in 0..anim_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| StealthSimError::CorruptCheckpoint("bad anim entity"))?;
            let kind = world
                .kinds
                .get(id)
                .copied()
                .ok_or(StealthSimError::CorruptCheckpoint("anim without kind"))?;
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
            return Err(StealthSimError::CorruptCheckpoint(
                "pickups count too large",
            ));
        }
        for _ in 0..pickup_len {
            let id = EntityId::from_u64(r.read_u64()?)
                .map_err(|_| StealthSimError::CorruptCheckpoint("bad pickup entity"))?;
            let score_value = r.read_u32()?;
            let is_loot_gem = r.read_bool()?;
            let smoke_grant = r.read_u16()?;
            world.pickups.insert_alive(
                &world.entities,
                id,
                PickupData {
                    score_value,
                    is_loot_gem,
                    smoke_grant,
                },
            )?;
        }

        if !r.is_eof() {
            return Err(StealthSimError::CorruptCheckpoint("trailing bytes"));
        }

        world.refresh_visibility_and_lighting()?;

        Ok(world)
    }

    /// Compute the FIPS 180-4 SHA-256 digest of the deterministic simulation state.
    pub fn state_sha256(&self) -> Result<[u8; 32], StealthSimError> {
        let mut scratch = vec![0_u8; MAX_STEALTH_CHECKPOINT_BYTES];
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
        .clamp(0, i32::from(STAGE_COLS) - 1) as u16;
    let ty = cy
        .div_euclid(TILE_SUBPX)
        .clamp(0, i32::from(STAGE_ROWS) - 1) as u16;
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

fn normalize_aim_px(aim_x: i16, aim_y: i16, radius_px: i32) -> (i32, i32) {
    let dx64 = i64::from(aim_x);
    let dy64 = i64::from(aim_y);
    let d2 = (dx64 * dx64 + dy64 * dy64) as u64;
    let len = isqrt_u64(d2) as i64;
    if len == 0 {
        return (radius_px, 0);
    }
    (
        ((dx64 * i64::from(radius_px)) / len) as i32,
        ((dy64 * i64::from(radius_px)) / len) as i32,
    )
}

fn aabb_intersects(a: [i32; 4], b: [i32; 4]) -> bool {
    i64::from(a[0]) < i64::from(b[0]) + i64::from(b[2])
        && i64::from(a[0]) + i64::from(a[2]) > i64::from(b[0])
        && i64::from(a[1]) < i64::from(b[1]) + i64::from(b[3])
        && i64::from(a[1]) + i64::from(a[3]) > i64::from(b[1])
}

fn trigger_sfx_preset(sfx: &mut SfxBank<4>, preset: SfxPreset) -> Result<(), StealthSimError> {
    let _ = sfx.trigger_bank_preset(preset)?;
    Ok(())
}

fn trigger_sfx_custom(sfx: &mut SfxBank<4>, patch: SfxPatch) -> Result<(), StealthSimError> {
    let _ = sfx.trigger_bank_patch(patch)?;
    Ok(())
}

fn sfx_smoke_bomb() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::LfsrNoise { short_mode: false },
        start_freq_hz: 680,
        end_freq_hz: 160,
        freq_sweep_samples: 2400,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 680,
        envelope: AdsrEnvelope {
            attack_samples: 40,
            decay_samples: 1200,
            sustain_level_q16: 18_000,
            release_samples: 900,
        },
        sustain_samples: 400,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_dash() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::LfsrNoise { short_mode: true },
        start_freq_hz: 480,
        end_freq_hz: 860,
        freq_sweep_samples: 1200,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 480,
        envelope: AdsrEnvelope {
            attack_samples: 30,
            decay_samples: 600,
            sustain_level_q16: 16_000,
            release_samples: 400,
        },
        sustain_samples: 200,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_alert() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Square {
            duty_q16: DUTY_25_PERCENT,
        },
        start_freq_hz: 620,
        end_freq_hz: 960,
        freq_sweep_samples: 1800,
        arpeggio_step_samples: 600,
        arpeggio_freq_hz: 820,
        envelope: AdsrEnvelope {
            attack_samples: 40,
            decay_samples: 800,
            sustain_level_q16: 22_000,
            release_samples: 600,
        },
        sustain_samples: 400,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_player_hurt() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Sawtooth,
        start_freq_hz: 190,
        end_freq_hz: 80,
        freq_sweep_samples: 2800,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 190,
        envelope: AdsrEnvelope {
            attack_samples: 50,
            decay_samples: 1200,
            sustain_level_q16: 20_000,
            release_samples: 800,
        },
        sustain_samples: 600,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_smoke_supply() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 440,
        end_freq_hz: 660,
        freq_sweep_samples: 1400,
        arpeggio_step_samples: 0,
        arpeggio_freq_hz: 440,
        envelope: AdsrEnvelope {
            attack_samples: 40,
            decay_samples: 600,
            sustain_level_q16: 18_000,
            release_samples: 400,
        },
        sustain_samples: 300,
        gain_q16: UNITY_GAIN_Q16,
    }
}

fn sfx_stage_clear() -> SfxPatch {
    SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 440,
        end_freq_hz: 880,
        freq_sweep_samples: 3200,
        arpeggio_step_samples: 800,
        arpeggio_freq_hz: 660,
        envelope: AdsrEnvelope {
            attack_samples: 80,
            decay_samples: 1400,
            sustain_level_q16: 26_000,
            release_samples: 900,
        },
        sustain_samples: 1000,
        gain_q16: UNITY_GAIN_Q16,
    }
}

/// Trigger deterministic rewind chime on [`SfxBank`].
pub fn trigger_rewind_sfx(sfx: &mut SfxBank<4>) -> Result<(), StealthSimError> {
    let patch = SfxPatch {
        waveform: Waveform::Triangle,
        start_freq_hz: 880,
        end_freq_hz: 440,
        freq_sweep_samples: 2800,
        arpeggio_step_samples: 1200,
        arpeggio_freq_hz: 660,
        envelope: AdsrEnvelope {
            attack_samples: 60,
            decay_samples: 1000,
            sustain_level_q16: 24_000,
            release_samples: 800,
        },
        sustain_samples: 600,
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
        freq_sweep_samples: 3600,
        arpeggio_step_samples: 1000,
        arpeggio_freq_hz: 784,
        envelope: AdsrEnvelope {
            attack_samples: 100,
            decay_samples: 1800,
            sustain_level_q16: 30_000,
            release_samples: 1400,
        },
        sustain_samples: 2000,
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

    fn write_bytes(&mut self, data: &[u8]) -> Result<(), StealthSimError> {
        let end = self
            .cursor
            .checked_add(data.len())
            .ok_or(StealthSimError::CheckpointBufferTooSmall)?;
        let dst = self
            .buf
            .get_mut(self.cursor..end)
            .ok_or(StealthSimError::CheckpointBufferTooSmall)?;
        dst.copy_from_slice(data);
        self.cursor = end;
        Ok(())
    }

    fn write_u8(&mut self, v: u8) -> Result<(), StealthSimError> {
        self.write_bytes(&[v])
    }

    fn write_i8(&mut self, v: i8) -> Result<(), StealthSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u16(&mut self, v: u16) -> Result<(), StealthSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_i16(&mut self, v: i16) -> Result<(), StealthSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u32(&mut self, v: u32) -> Result<(), StealthSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_i32(&mut self, v: i32) -> Result<(), StealthSimError> {
        self.write_bytes(&v.to_le_bytes())
    }

    fn write_u64(&mut self, v: u64) -> Result<(), StealthSimError> {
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

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], StealthSimError> {
        let end = self
            .cursor
            .checked_add(N)
            .ok_or(StealthSimError::CorruptCheckpoint("truncated"))?;
        let slice = self
            .buf
            .get(self.cursor..end)
            .ok_or(StealthSimError::CorruptCheckpoint("truncated"))?;
        let mut out = [0_u8; N];
        out.copy_from_slice(slice);
        self.cursor = end;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, StealthSimError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_bool(&mut self) -> Result<bool, StealthSimError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(StealthSimError::CorruptCheckpoint("invalid bool byte")),
        }
    }

    fn read_i8(&mut self) -> Result<i8, StealthSimError> {
        Ok(i8::from_le_bytes(self.read_exact::<1>()?))
    }

    fn read_u16(&mut self) -> Result<u16, StealthSimError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_i16(&mut self) -> Result<i16, StealthSimError> {
        Ok(i16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, StealthSimError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_i32(&mut self) -> Result<i32, StealthSimError> {
        Ok(i32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_u64(&mut self) -> Result<u64, StealthSimError> {
        Ok(u64::from_le_bytes(self.read_exact::<8>()?))
    }
}

/// Format a human-readable heist stage title.
pub const fn active_stage_title(stage: u8) -> &'static str {
    stage_name(stage)
}
