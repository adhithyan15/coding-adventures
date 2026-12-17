//! # Deterministic Platformer Simulation Core
//!
//! 100% integer / fixed-point (`Q24.8` subpixels, `SUBPX_PER_PX = 256`); this
//! module contains **zero** floating-point types. Every tick composes the
//! validated 2D bricks in a fixed order:
//!
//! ```text
//!  PlayerIntent ──► physics2d-kinematic::step_body   (swept AABB, gravity, coyote,
//!       │                                             jump buffer, jump cut, one-way)
//!       ├──► entity interactions (game-entity-handles SparseSet over EntityId)
//!       │       coin ─► despawn + spawn Pop      spring ─► launch + boost
//!       │       checkpoint ─► respawn point      patrol/spikes ─► hurt
//!       │       goal ─► stage clear
//!       ├──► entity update (patrol walk, anim tick, pop expiry)
//!       ├──► player AnimStateMachine (game-anim-tick) idle/run/jump/fall/hurt/win
//!       ├──► Camera2D::step (camera2d-viewport) deadzone + lookahead + shake
//!       └──► SfxBank<4> triggers (arcade-sfx)
//! ```
//!
//! Identical `(stage, seed, intent sequence)` always yields a bit-identical
//! state hash; [`Game::state_hash`] folds the full dynamic state every tick.

use crate::art::{
    SPR_COIN0, SPR_COIN1, SPR_COIN2, SPR_CP_OFF, SPR_CP_ON0, SPR_CP_ON1, SPR_GOAL0, SPR_GOAL1,
    SPR_PATROL0, SPR_PATROL1, SPR_POP0, SPR_POP1, SPR_POP2, SPR_POP3, SPR_P_FALL, SPR_P_HURT,
    SPR_P_IDLE0, SPR_P_IDLE1, SPR_P_JUMP, SPR_P_RUN0, SPR_P_RUN1, SPR_P_WIN0, SPR_P_WIN1,
    SPR_SPRING_DOWN, SPR_SPRING_IDLE, SPR_SPRING_UP,
};
use crate::script::{BUTTON_DOWN, BUTTON_JUMP, BUTTON_LEFT, BUTTON_RIGHT};
use crate::stages::{load_stage, SpawnKind, StageData, StageError};
use arcade_sfx::{
    mix_bank_into, AdsrEnvelope, SfxBank, SfxError, SfxPatch, Waveform, DUTY_25_PERCENT,
    DUTY_50_PERCENT, UNITY_GAIN_Q16,
};
use camera2d_viewport::{Camera2D, CameraConfig, CameraError, ViewportRect, WorldBounds};
use game_anim_tick::{
    AnimBank, AnimBox, AnimError, AnimEvent, AnimFrame, AnimPlayer, AnimStateMachine,
    AnimStateSpec, ClipId, LoopMode, StateId,
};
use game_entity_handles::{EntityAllocator, EntityError, EntityId, SparseSet};
use physics2d_kinematic::{
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, TileSolidity, SUBPX_PER_PX,
};

// ---------------------------------------------------------------------------
// Tuning constants (all integer, Q24.8 subpixels where noted)
// ---------------------------------------------------------------------------

/// Viewport width in pixels.
pub const VIEW_W: u16 = 320;
/// Viewport height in pixels.
pub const VIEW_H: u16 = 180;
/// Tile edge in pixels.
pub const TILE_PX: i32 = 16;
/// Tile edge in subpixels.
pub const TILE_SUBPX: i32 = TILE_PX * SUBPX_PER_PX;
/// Player AABB width in subpixels (10 px).
pub const PLAYER_W: i32 = 10 * SUBPX_PER_PX;
/// Player AABB height in subpixels (14 px).
pub const PLAYER_H: i32 = 14 * SUBPX_PER_PX;
/// Hard cap on simultaneously alive entities (`CWE-400`).
pub const MAX_ENTITIES: usize = 256;
/// Upward launch speed of a spring in subpixels/tick.
pub const SPRING_SPEED: i32 = 2_240;
/// Ticks during which a spring launch ignores the variable jump cut.
pub const SPRING_BOOST_TICKS: u8 = 48;
/// Ticks the player stays frozen in the hurt state before respawning.
pub const HURT_TICKS: u16 = 45;
/// Patrol beetle walking speed in subpixels/tick (0.5 px).
pub const PATROL_SPEED: i32 = 128;
/// Maximum patrol scan distance in tiles each side of the spawn.
pub const PATROL_SCAN_TILES: i32 = 32;
/// Downward speed at landing above which the camera shakes.
pub const LAND_SHAKE_VY: i32 = 1_400;
/// Camera trauma added by a hard landing.
pub const LAND_TRAUMA: u16 = 14_000;
/// Camera trauma added when hurt.
pub const HURT_TRAUMA: u16 = 40_000;
/// Audio sample rate of the SFX bank.
pub const SAMPLE_RATE_HZ: u32 = 22_050;
/// PCM samples mixed per 60 Hz presentation frame (`ceil(22050 / 60)`).
pub const AUDIO_SAMPLES_PER_FRAME: usize = 368;
/// Size of the animation event scratch buffer.
const ANIM_EVENT_SCRATCH: usize = 8;

// Clip ids, in the order they are pushed into the AnimBank.
const CLIP_P_IDLE: ClipId = 0;
const CLIP_P_RUN: ClipId = 1;
const CLIP_P_JUMP: ClipId = 2;
const CLIP_P_FALL: ClipId = 3;
const CLIP_P_HURT: ClipId = 4;
const CLIP_P_WIN: ClipId = 5;
const CLIP_COIN: ClipId = 6;
const CLIP_SPRING_IDLE: ClipId = 7;
const CLIP_SPRING_BOING: ClipId = 8;
const CLIP_CP_OFF: ClipId = 9;
const CLIP_CP_ON: ClipId = 10;
const CLIP_PATROL: ClipId = 11;
const CLIP_POP: ClipId = 12;
const CLIP_GOAL: ClipId = 13;

/// Player animation states (index = `StateId`; trigger id = state + 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerAnim {
    /// Standing still.
    Idle = 0,
    /// Running on the ground.
    Run = 1,
    /// Rising.
    Jump = 2,
    /// Falling.
    Fall = 3,
    /// Hurt / dying.
    Hurt = 4,
    /// Stage clear celebration.
    Win = 5,
}

const PLAYER_ANIM_CLIPS: [ClipId; 6] = [
    CLIP_P_IDLE,
    CLIP_P_RUN,
    CLIP_P_JUMP,
    CLIP_P_FALL,
    CLIP_P_HURT,
    CLIP_P_WIN,
];

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors raised by the simulation core.
#[derive(Debug, Clone, PartialEq)]
pub enum GameError {
    /// Stage loading / validation failure.
    Stage(StageError),
    /// Physics brick rejected a step.
    Physics(PhysicsError),
    /// Camera brick rejected a configuration.
    Camera(CameraError),
    /// Animation brick rejected a clip, player, or state machine.
    Anim(AnimError),
    /// Entity storage error (capacity, stale handle).
    Entity(EntityError),
    /// Sound effect brick error.
    Sfx(SfxError),
    /// Animation bank clip ids did not match the expected layout.
    ClipLayout,
}

impl core::fmt::Display for GameError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stage(e) => write!(f, "stage error: {e}"),
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Camera(e) => write!(f, "camera error: {e:?}"),
            Self::Anim(e) => write!(f, "animation error: {e:?}"),
            Self::Entity(e) => write!(f, "entity error: {e:?}"),
            Self::Sfx(e) => write!(f, "sfx error: {e:?}"),
            Self::ClipLayout => write!(f, "animation clip layout mismatch"),
        }
    }
}

impl std::error::Error for GameError {}

macro_rules! impl_from {
    ($src:ty, $variant:ident) => {
        impl From<$src> for GameError {
            fn from(value: $src) -> Self {
                Self::$variant(value)
            }
        }
    };
}
impl_from!(StageError, Stage);
impl_from!(PhysicsError, Physics);
impl_from!(CameraError, Camera);
impl_from!(AnimError, Anim);
impl_from!(EntityError, Entity);
impl_from!(SfxError, Sfx);

// ---------------------------------------------------------------------------
// Public value types
// ---------------------------------------------------------------------------

/// Controller intent for one simulation tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerIntent {
    /// Horizontal direction `-1..=1`.
    pub move_x: i8,
    /// Rising edge of the jump button this tick.
    pub jump_pressed: bool,
    /// Jump button held (variable jump height).
    pub jump_held: bool,
    /// Drop through one-way planks.
    pub drop: bool,
}

impl PlayerIntent {
    /// Build an intent from held / rising-edge `BUTTON_*` masks.
    pub const fn from_buttons(held: u8, pressed: u8) -> Self {
        let left = held & BUTTON_LEFT != 0;
        let right = held & BUTTON_RIGHT != 0;
        let move_x = match (left, right) {
            (true, false) => -1,
            (false, true) => 1,
            _ => 0,
        };
        Self {
            move_x,
            jump_pressed: pressed & BUTTON_JUMP != 0,
            jump_held: held & BUTTON_JUMP != 0,
            drop: held & BUTTON_DOWN != 0,
        }
    }
}

/// High-level player state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerState {
    /// Under player control.
    Playing,
    /// Frozen after touching a hazard; respawns when `ticks_left` hits zero.
    Hurt {
        /// Remaining frozen ticks.
        ticks_left: u16,
    },
    /// Goal reached.
    Cleared,
}

/// Entity kinds stored in the generational entity table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    /// Spinning collectible coin.
    Coin,
    /// Bounce spring.
    Spring,
    /// Respawn checkpoint.
    Checkpoint,
    /// Patrolling hazard beetle.
    Patrol,
    /// Stage goal flag.
    Goal,
    /// Short-lived coin collect sparkle.
    Pop,
}

/// One dense-stored entity (positions in `Q24.8` subpixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entity {
    /// Kind.
    pub kind: EntityKind,
    /// Spawn tile `(tx, ty)`.
    pub tile: (u16, u16),
    /// AABB left.
    pub x: i32,
    /// AABB top.
    pub y: i32,
    /// AABB width.
    pub w: i32,
    /// AABB height.
    pub h: i32,
    /// Walk direction for patrols (`-1` / `1`).
    pub dir: i8,
    /// Leftmost patrol AABB x.
    pub min_x: i32,
    /// Rightmost patrol AABB x.
    pub max_x: i32,
    /// Checkpoint activated flag.
    pub active: bool,
    /// Animation playback state.
    pub anim: AnimPlayer,
}

impl Entity {
    /// Sprite top-left in subpixels (16x16 sprite).
    pub const fn sprite_origin(&self) -> (i32, i32) {
        match self.kind {
            EntityKind::Patrol => (self.x - 2 * SUBPX_PER_PX, self.y - 6 * SUBPX_PER_PX),
            _ => (
                self.tile.0 as i32 * TILE_SUBPX,
                self.tile.1 as i32 * TILE_SUBPX,
            ),
        }
    }
}

/// Events produced by one tick (drive SFX, camera shake, and telemetry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickEvents {
    /// Player jumped.
    pub jumped: bool,
    /// Player landed.
    pub landed: bool,
    /// Coins collected this tick.
    pub coins: u8,
    /// Spring launched the player.
    pub sprung: bool,
    /// A checkpoint was activated.
    pub checkpoint: bool,
    /// Player got hurt.
    pub hurt: bool,
    /// Player respawned.
    pub respawned: bool,
    /// Stage cleared this tick.
    pub cleared: bool,
}

/// Aggregate run counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameStats {
    /// Jumps performed.
    pub jumps: u32,
    /// Spring launches.
    pub springs: u32,
    /// Checkpoints activated.
    pub checkpoints: u32,
    /// Pop effects skipped because the entity table was full.
    pub dropped_effects: u32,
}

struct SfxPatches {
    jump: SfxPatch,
    coin: SfxPatch,
    spring: SfxPatch,
    checkpoint: SfxPatch,
    hurt: SfxPatch,
    clear: SfxPatch,
}

impl SfxPatches {
    fn build() -> Result<Self, SfxError> {
        let sr = SAMPLE_RATE_HZ;
        let half = UNITY_GAIN_Q16 / 2;
        Ok(Self {
            jump: SfxPatch::create_patch(
                Waveform::Square {
                    duty_q16: DUTY_25_PERCENT,
                },
                330,
                660,
                1_800,
                AdsrEnvelope::from_ms(2, 60, 0, 10, sr)?,
                0,
                half,
            )?,
            coin: SfxPatch::create_arpeggio_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                988,
                988,
                0,
                1_400,
                1_319,
                AdsrEnvelope::from_ms(1, 40, 40_000, 60, sr)?,
                2_000,
                half,
            )?,
            spring: SfxPatch::create_patch(
                Waveform::Triangle,
                200,
                900,
                4_000,
                AdsrEnvelope::from_ms(2, 120, 20_000, 40, sr)?,
                1_000,
                UNITY_GAIN_Q16,
            )?,
            checkpoint: SfxPatch::create_arpeggio_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                523,
                523,
                0,
                2_200,
                784,
                AdsrEnvelope::from_ms(2, 80, 30_000, 80, sr)?,
                3_000,
                half,
            )?,
            hurt: SfxPatch::create_patch(
                Waveform::LfsrNoise { short_mode: false },
                2_000,
                400,
                6_000,
                AdsrEnvelope::from_ms(1, 250, 0, 20, sr)?,
                0,
                half,
            )?,
            clear: SfxPatch::create_arpeggio_patch(
                Waveform::Square {
                    duty_q16: DUTY_50_PERCENT,
                },
                523,
                523,
                0,
                3_300,
                1_047,
                AdsrEnvelope::from_ms(5, 100, 40_000, 200, sr)?,
                8_000,
                half,
            )?,
        })
    }
}

// ---------------------------------------------------------------------------
// FNV-1a folding
// ---------------------------------------------------------------------------

/// FNV-1a 64-bit offset basis.
pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Fold `bytes` into FNV-1a 64-bit state `hash`.
pub fn fnv1a_fold(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn fold_i64(hash: u64, v: i64) -> u64 {
    fnv1a_fold(hash, &v.to_le_bytes())
}

// ---------------------------------------------------------------------------
// Animation bank construction
// ---------------------------------------------------------------------------

fn frame(tile: u16, ticks: u16, flip_x: bool) -> Result<AnimFrame, AnimError> {
    AnimFrame::new(tile, ticks, 0, 0, flip_x, false, 0, AnimBox::default())
}

/// `(expected clip id, loop mode, [(sprite tile, duration ticks, flip_x)])`.
type ClipSpec<'a> = (ClipId, LoopMode, &'a [(u16, u16, bool)]);

fn build_anim_bank() -> Result<AnimBank, GameError> {
    let mut bank = AnimBank::new();
    let clips: [ClipSpec<'static>; 14] = [
        (
            CLIP_P_IDLE,
            LoopMode::Loop,
            &[(SPR_P_IDLE0, 30, false), (SPR_P_IDLE1, 20, false)],
        ),
        (
            CLIP_P_RUN,
            LoopMode::Loop,
            &[(SPR_P_RUN0, 6, false), (SPR_P_RUN1, 6, false)],
        ),
        (CLIP_P_JUMP, LoopMode::OnceHold, &[(SPR_P_JUMP, 1, false)]),
        (CLIP_P_FALL, LoopMode::OnceHold, &[(SPR_P_FALL, 1, false)]),
        (CLIP_P_HURT, LoopMode::Loop, &[(SPR_P_HURT, 4, false)]),
        (
            CLIP_P_WIN,
            LoopMode::Loop,
            &[(SPR_P_WIN0, 12, false), (SPR_P_WIN1, 12, false)],
        ),
        (
            CLIP_COIN,
            LoopMode::Loop,
            &[
                (SPR_COIN0, 8, false),
                (SPR_COIN1, 6, false),
                (SPR_COIN2, 6, false),
                (SPR_COIN1, 6, true),
            ],
        ),
        (
            CLIP_SPRING_IDLE,
            LoopMode::Loop,
            &[(SPR_SPRING_IDLE, 60, false)],
        ),
        (
            CLIP_SPRING_BOING,
            LoopMode::OnceHold,
            &[
                (SPR_SPRING_DOWN, 3, false),
                (SPR_SPRING_UP, 8, false),
                (SPR_SPRING_IDLE, 2, false),
            ],
        ),
        (CLIP_CP_OFF, LoopMode::Loop, &[(SPR_CP_OFF, 60, false)]),
        (
            CLIP_CP_ON,
            LoopMode::Loop,
            &[(SPR_CP_ON0, 10, false), (SPR_CP_ON1, 10, false)],
        ),
        (
            CLIP_PATROL,
            LoopMode::Loop,
            &[(SPR_PATROL0, 10, false), (SPR_PATROL1, 10, false)],
        ),
        (
            CLIP_POP,
            LoopMode::OnceHold,
            &[
                (SPR_POP0, 3, false),
                (SPR_POP1, 3, false),
                (SPR_POP2, 3, false),
                (SPR_POP3, 3, false),
            ],
        ),
        (
            CLIP_GOAL,
            LoopMode::PingPong,
            &[(SPR_GOAL0, 10, false), (SPR_GOAL1, 10, false)],
        ),
    ];
    let mut frames = Vec::with_capacity(4);
    for (expected, mode, spec) in clips {
        frames.clear();
        for &(tile, ticks, flip) in spec {
            frames.push(frame(tile, ticks, flip)?);
        }
        let id = bank.add_clip(mode, &frames)?;
        if id != expected {
            return Err(GameError::ClipLayout);
        }
    }
    Ok(bank)
}

fn build_player_machine(bank: &AnimBank) -> Result<AnimStateMachine, GameError> {
    let states = [
        AnimStateSpec::new(CLIP_P_IDLE, None),
        AnimStateSpec::new(CLIP_P_RUN, None),
        AnimStateSpec::new(CLIP_P_JUMP, None),
        AnimStateSpec::new(CLIP_P_FALL, None),
        AnimStateSpec::new(CLIP_P_HURT, None),
        AnimStateSpec::new(CLIP_P_WIN, None),
    ];
    let mut sm = AnimStateMachine::new(bank, &states, PlayerAnim::Idle as StateId)?;
    for (from, _) in PLAYER_ANIM_CLIPS.iter().enumerate() {
        for (to, &clip) in PLAYER_ANIM_CLIPS.iter().enumerate() {
            if from != to {
                // Six states: indices always fit StateId (u16).
                let (f, t) = (from as StateId, to as StateId);
                sm.add_transition(bank, f, t + 1, t, clip, true)?;
            }
        }
    }
    Ok(sm)
}

// ---------------------------------------------------------------------------
// Game
// ---------------------------------------------------------------------------

/// The complete deterministic game state for one stage.
pub struct Game {
    stage_index: u8,
    stage: StageData,
    physics: KinematicConfig,
    body: KinematicBody2D,
    facing: i8,
    player_state: PlayerState,
    spring_boost: u8,
    respawn: (i32, i32),
    allocator: EntityAllocator,
    entities: SparseSet<Entity>,
    scratch: Vec<EntityId>,
    bank: AnimBank,
    player_sm: AnimStateMachine,
    player_anim: AnimPlayer,
    camera: Camera2D,
    sfx: SfxBank<4>,
    patches: SfxPatches,
    tick: u64,
    coins: u32,
    coins_total: u32,
    deaths: u32,
    clear_tick: Option<u64>,
    stats: GameStats,
    state_hash: u64,
    audio_hash: u64,
    audio_scratch: [i16; AUDIO_SAMPLES_PER_FRAME],
    events_scratch: [AnimEvent; ANIM_EVENT_SCRATCH],
}

const fn aabb_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    let (ax, ay, aw, ah) = (a.0 as i64, a.1 as i64, a.2 as i64, a.3 as i64);
    let (bx, by, bw, bh) = (b.0 as i64, b.1 as i64, b.2 as i64, b.3 as i64);
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

/// Player body top-left that stands centred on tile `(tx, ty)`.
const fn stand_position(tx: u16, ty: u16) -> (i32, i32) {
    (
        tx as i32 * TILE_SUBPX + (TILE_SUBPX - PLAYER_W) / 2,
        (ty as i32 + 1) * TILE_SUBPX - PLAYER_H,
    )
}

impl Game {
    /// Create a new game on built-in stage `stage` (`1..=3`) with camera-shake `seed`.
    pub fn new(stage: u8, seed: u64) -> Result<Self, GameError> {
        let data = load_stage(stage)?;
        Self::from_stage(stage, data, seed)
    }

    /// Create a new game from an already validated [`StageData`].
    pub fn from_stage(stage_index: u8, stage: StageData, seed: u64) -> Result<Self, GameError> {
        let physics = KinematicConfig::default();
        physics.validate()?;
        let (sx, sy) = stand_position(stage.player_start.0, stage.player_start.1);
        let body = KinematicBody2D::new(sx, sy, PLAYER_W, PLAYER_H)?;

        let bank = build_anim_bank()?;
        let player_sm = build_player_machine(&bank)?;
        let player_anim = player_sm.sync_player(&bank)?;

        let world_w_px = i32::from(stage.width) * TILE_PX;
        let world_h_px = i32::from(stage.height) * TILE_PX;
        let cam_cfg = CameraConfig::new(
            ViewportRect::new(VIEW_W, VIEW_H)?,
            WorldBounds::from_pixels(0, 0, world_w_px, world_h_px)?,
            24 * SUBPX_PER_PX,
            16 * SUBPX_PER_PX,
            32 * SUBPX_PER_PX,
            0,
            1,
            6,
            4,
            1_800,
        )?;
        let mut camera = Camera2D::new(cam_cfg, seed)?;
        camera.snap_to_target(sx + PLAYER_W / 2, sy + PLAYER_H / 2);

        let mut game = Self {
            stage_index,
            physics,
            body,
            facing: 1,
            player_state: PlayerState::Playing,
            spring_boost: 0,
            respawn: (sx, sy),
            allocator: EntityAllocator::new(MAX_ENTITIES)?,
            entities: SparseSet::with_capacity(MAX_ENTITIES)?,
            scratch: Vec::with_capacity(MAX_ENTITIES),
            player_sm,
            player_anim,
            camera,
            sfx: SfxBank::<4>::empty(SAMPLE_RATE_HZ)?,
            patches: SfxPatches::build()?,
            tick: 0,
            coins: 0,
            coins_total: 0,
            deaths: 0,
            clear_tick: None,
            stats: GameStats::default(),
            state_hash: FNV_OFFSET,
            audio_hash: FNV_OFFSET,
            audio_scratch: [0; AUDIO_SAMPLES_PER_FRAME],
            events_scratch: [AnimEvent {
                clip_id: 0,
                frame_index: 0,
                event_tag: 0,
                tick_offset: 0,
            }; ANIM_EVENT_SCRATCH],
            bank,
            stage,
        };
        game.spawn_stage_entities()?;
        game.fold_state_hash();
        Ok(game)
    }

    fn spawn_stage_entities(&mut self) -> Result<(), GameError> {
        let spawns = self.stage.spawns.clone();
        for spawn in spawns {
            let (tx, ty) = (spawn.tx, spawn.ty);
            let bx = i32::from(tx) * TILE_SUBPX;
            let by = i32::from(ty) * TILE_SUBPX;
            let px = SUBPX_PER_PX;
            let (kind, x, y, w, h, clip) = match spawn.kind {
                SpawnKind::Coin => {
                    self.coins_total = self.coins_total.saturating_add(1);
                    (
                        EntityKind::Coin,
                        bx + 3 * px,
                        by + 3 * px,
                        10 * px,
                        10 * px,
                        CLIP_COIN,
                    )
                }
                SpawnKind::Spring => (
                    EntityKind::Spring,
                    bx + px,
                    by + 8 * px,
                    14 * px,
                    8 * px,
                    CLIP_SPRING_IDLE,
                ),
                SpawnKind::Checkpoint => (
                    EntityKind::Checkpoint,
                    bx + 2 * px,
                    by,
                    12 * px,
                    16 * px,
                    CLIP_CP_OFF,
                ),
                SpawnKind::Patrol => (
                    EntityKind::Patrol,
                    bx + 2 * px,
                    by + 6 * px,
                    12 * px,
                    10 * px,
                    CLIP_PATROL,
                ),
                SpawnKind::Goal => (
                    EntityKind::Goal,
                    bx + 2 * px,
                    by - 2 * TILE_SUBPX,
                    12 * px,
                    3 * TILE_SUBPX,
                    CLIP_GOAL,
                ),
            };
            let (min_x, max_x) = if kind == EntityKind::Patrol {
                self.patrol_range(tx, ty)
            } else {
                (x, x)
            };
            let entity = Entity {
                kind,
                tile: (tx, ty),
                x,
                y,
                w,
                h,
                dir: -1,
                min_x,
                max_x,
                active: false,
                anim: AnimPlayer::new(&self.bank, clip)?,
            };
            self.insert_entity(entity)?;
        }
        Ok(())
    }

    fn insert_entity(&mut self, entity: Entity) -> Result<EntityId, GameError> {
        let id = self.allocator.spawn()?;
        if let Err(e) = self.entities.insert(id, entity) {
            let _ = self.allocator.despawn(id);
            return Err(e.into());
        }
        Ok(id)
    }

    fn remove_entity(&mut self, id: EntityId) -> Result<Entity, GameError> {
        let e = self.entities.remove(id)?;
        self.allocator.despawn(id)?;
        Ok(e)
    }

    /// Walkable patrol span around `(tx, ty)` as AABB x limits (bounded scan).
    fn patrol_range(&self, tx: u16, ty: u16) -> (i32, i32) {
        let (tx, ty) = (i32::from(tx), i32::from(ty));
        let walkable = |c: i32| {
            let here = self.stage.solidity(c, ty);
            let below = self.stage.solidity(c, ty + 1);
            !matches!(here, TileSolidity::Solid | TileSolidity::Hazard)
                && matches!(below, TileSolidity::Solid | TileSolidity::OneWayPlatform)
        };
        let mut left = tx;
        for c in (tx - PATROL_SCAN_TILES..tx).rev() {
            if !walkable(c) {
                break;
            }
            left = c;
        }
        let mut right = tx;
        for c in tx + 1..=tx + PATROL_SCAN_TILES {
            if !walkable(c) {
                break;
            }
            right = c;
        }
        let px = SUBPX_PER_PX;
        (left * TILE_SUBPX + 2 * px, right * TILE_SUBPX + 2 * px)
    }

    fn player_aabb(&self) -> (i32, i32, i32, i32) {
        (self.body.x, self.body.y, self.body.w, self.body.h)
    }

    fn trigger_sfx(&mut self, patch: SfxPatch) -> Result<(), GameError> {
        let _ = self.sfx.trigger_bank_patch(patch)?;
        Ok(())
    }

    /// Advance the simulation by exactly one fixed 60 Hz tick.
    pub fn step(&mut self, intent: PlayerIntent) -> Result<TickEvents, GameError> {
        let mut ev = TickEvents::default();
        self.tick = self.tick.saturating_add(1);

        match self.player_state {
            PlayerState::Playing => self.step_playing(intent, &mut ev)?,
            PlayerState::Hurt { ticks_left } => {
                if ticks_left <= 1 {
                    self.respawn_player()?;
                    ev.respawned = true;
                } else {
                    self.player_state = PlayerState::Hurt {
                        ticks_left: ticks_left - 1,
                    };
                }
            }
            PlayerState::Cleared => {
                let _ = self.body_step(PlayerIntent::default())?;
            }
        }

        self.update_entities(&mut ev)?;
        self.update_player_anim()?;

        let (cx, cy) = (self.body.x + self.body.w / 2, self.body.y + self.body.h / 2);
        self.camera.step(cx, cy, self.facing, 0);

        if ev.jumped {
            self.trigger_sfx(self.patches.jump)?;
        }
        if ev.coins > 0 {
            self.trigger_sfx(self.patches.coin)?;
        }
        if ev.sprung {
            self.trigger_sfx(self.patches.spring)?;
        }
        if ev.checkpoint {
            self.trigger_sfx(self.patches.checkpoint)?;
        }
        if ev.hurt {
            self.trigger_sfx(self.patches.hurt)?;
        }
        if ev.cleared {
            self.trigger_sfx(self.patches.clear)?;
        }

        self.fold_state_hash();
        Ok(ev)
    }

    fn body_step(
        &mut self,
        intent: PlayerIntent,
    ) -> Result<physics2d_kinematic::StepContacts, GameError> {
        let boosting = self.spring_boost > 0 && self.body.vy < 0;
        self.spring_boost = self.spring_boost.saturating_sub(1);
        let input = KinematicInput {
            move_x: intent.move_x.clamp(-1, 1),
            move_y: 0,
            jump_pressed: intent.jump_pressed,
            jump_held: intent.jump_held || boosting,
            drop_through: intent.drop,
        };
        Ok(self
            .stage
            .collider
            .step_body(&mut self.body, &self.physics, input)?)
    }

    fn step_playing(&mut self, intent: PlayerIntent, ev: &mut TickEvents) -> Result<(), GameError> {
        let prev_vy = self.body.vy;
        let contacts = self.body_step(intent)?;
        if intent.move_x != 0 {
            self.facing = intent.move_x.signum();
        }
        if contacts.jumped {
            ev.jumped = true;
            self.stats.jumps = self.stats.jumps.saturating_add(1);
        }
        if contacts.landed {
            ev.landed = true;
            if prev_vy >= LAND_SHAKE_VY {
                self.camera.add_trauma(LAND_TRAUMA);
            }
        }
        if contacts.touching_hazard {
            self.hurt_player(ev);
            return Ok(());
        }
        self.resolve_interactions(ev)
    }

    fn hurt_player(&mut self, ev: &mut TickEvents) {
        self.player_state = PlayerState::Hurt {
            ticks_left: HURT_TICKS,
        };
        self.deaths = self.deaths.saturating_add(1);
        self.body.vx = 0;
        self.body.vy = 0;
        self.spring_boost = 0;
        self.camera.add_trauma(HURT_TRAUMA);
        ev.hurt = true;
    }

    fn respawn_player(&mut self) -> Result<(), GameError> {
        let (x, y) = self.respawn;
        self.body = KinematicBody2D::new(x, y, PLAYER_W, PLAYER_H)?;
        self.facing = 1;
        self.spring_boost = 0;
        self.player_state = PlayerState::Playing;
        Ok(())
    }

    fn resolve_interactions(&mut self, ev: &mut TickEvents) -> Result<(), GameError> {
        let player = self.player_aabb();
        self.scratch.clear();
        for (id, e) in self.entities.iter() {
            if e.kind != EntityKind::Pop && aabb_overlap(player, (e.x, e.y, e.w, e.h)) {
                self.scratch.push(*id);
            }
        }
        let hits = core::mem::take(&mut self.scratch);
        for &id in &hits {
            let Some(e) = self.entities.get(id).copied() else {
                continue;
            };
            match e.kind {
                EntityKind::Coin => {
                    let coin = self.remove_entity(id)?;
                    self.coins = self.coins.saturating_add(1);
                    ev.coins = ev.coins.saturating_add(1);
                    self.spawn_pop(coin.tile)?;
                }
                EntityKind::Spring => {
                    let from_above = self.body.vy >= 0
                        && i64::from(self.body.y) + i64::from(self.body.h)
                            <= i64::from(e.y) + i64::from(8 * SUBPX_PER_PX);
                    if from_above {
                        self.body.vy = -SPRING_SPEED;
                        self.body.grounded = false;
                        self.body.coyote_ticks = 0;
                        self.body.jump_buffer_ticks = 0;
                        self.spring_boost = SPRING_BOOST_TICKS;
                        self.stats.springs = self.stats.springs.saturating_add(1);
                        ev.sprung = true;
                        if let Some(s) = self.entities.get_mut(id) {
                            let _ = s.anim.play(&self.bank, CLIP_SPRING_BOING, true)?;
                        }
                    }
                }
                EntityKind::Checkpoint => {
                    if !e.active {
                        self.respawn = stand_position(e.tile.0, e.tile.1);
                        self.stats.checkpoints = self.stats.checkpoints.saturating_add(1);
                        ev.checkpoint = true;
                        if let Some(c) = self.entities.get_mut(id) {
                            c.active = true;
                            let _ = c.anim.play(&self.bank, CLIP_CP_ON, true)?;
                        }
                    }
                }
                EntityKind::Patrol => {
                    if self.player_state == PlayerState::Playing {
                        self.hurt_player(ev);
                    }
                }
                EntityKind::Goal => {
                    if self.player_state == PlayerState::Playing {
                        self.player_state = PlayerState::Cleared;
                        self.clear_tick = Some(self.tick);
                        self.body.vx = 0;
                        ev.cleared = true;
                    }
                }
                EntityKind::Pop => {}
            }
        }
        self.scratch = hits;
        self.scratch.clear();
        Ok(())
    }

    fn spawn_pop(&mut self, tile: (u16, u16)) -> Result<(), GameError> {
        if self.allocator.len() >= MAX_ENTITIES {
            self.stats.dropped_effects = self.stats.dropped_effects.saturating_add(1);
            return Ok(());
        }
        let pop = Entity {
            kind: EntityKind::Pop,
            tile,
            x: i32::from(tile.0) * TILE_SUBPX,
            y: i32::from(tile.1) * TILE_SUBPX,
            w: TILE_SUBPX,
            h: TILE_SUBPX,
            dir: 1,
            min_x: 0,
            max_x: 0,
            active: false,
            anim: AnimPlayer::new(&self.bank, CLIP_POP)?,
        };
        let _ = self.insert_entity(pop)?;
        Ok(())
    }

    fn update_entities(&mut self, ev: &mut TickEvents) -> Result<(), GameError> {
        self.scratch.clear();
        for (id, e) in self.entities.iter_mut() {
            if e.kind == EntityKind::Patrol {
                let next = i64::from(e.x) + i64::from(e.dir) * i64::from(PATROL_SPEED);
                if next <= i64::from(e.min_x) {
                    e.x = e.min_x;
                    e.dir = 1;
                } else if next >= i64::from(e.max_x) {
                    e.x = e.max_x;
                    e.dir = -1;
                } else {
                    // Bounded between min_x and max_x, so it fits i32.
                    e.x = next as i32;
                }
            }
            let _ = e.anim.step(&self.bank, 1, &mut self.events_scratch)?;
            if e.anim.is_finished() {
                match e.kind {
                    EntityKind::Pop => self.scratch.push(*id),
                    EntityKind::Spring => {
                        let _ = e.anim.play(&self.bank, CLIP_SPRING_IDLE, true)?;
                    }
                    _ => {}
                }
            }
        }
        let expired = core::mem::take(&mut self.scratch);
        for &id in &expired {
            let _ = self.remove_entity(id)?;
        }
        self.scratch = expired;
        self.scratch.clear();

        // Patrol contact after movement (a beetle can walk into a standing player).
        if self.player_state == PlayerState::Playing {
            let player = self.player_aabb();
            let touched = self.entities.iter().any(|(_, e)| {
                e.kind == EntityKind::Patrol && aabb_overlap(player, (e.x, e.y, e.w, e.h))
            });
            if touched {
                // The hurt SFX fires from the event check at the end of step().
                self.hurt_player(ev);
            }
        }
        Ok(())
    }

    fn desired_player_anim(&self) -> PlayerAnim {
        match self.player_state {
            PlayerState::Hurt { .. } => PlayerAnim::Hurt,
            PlayerState::Cleared if self.body.grounded => PlayerAnim::Win,
            _ if !self.body.grounded => {
                if self.body.vy < 0 {
                    PlayerAnim::Jump
                } else {
                    PlayerAnim::Fall
                }
            }
            _ if self.body.vx.unsigned_abs() > 64 => PlayerAnim::Run,
            _ => PlayerAnim::Idle,
        }
    }

    fn update_player_anim(&mut self) -> Result<(), GameError> {
        let want = self.desired_player_anim() as StateId;
        if self.player_sm.current_state() != want {
            let _ = self
                .player_sm
                .trigger(&mut self.player_anim, &self.bank, want + 1)?;
        }
        let _ = self.player_sm.step_with_auto_transition(
            &mut self.player_anim,
            &self.bank,
            1,
            &mut self.events_scratch,
        )?;
        Ok(())
    }

    fn fold_state_hash(&mut self) {
        let mut h = self.state_hash;
        h = fnv1a_fold(h, &self.tick.to_le_bytes());
        for v in [
            self.body.x,
            self.body.y,
            self.body.vx,
            self.body.vy,
            i32::from(self.facing),
        ] {
            h = fold_i64(h, i64::from(v));
        }
        let (cx, cy) = self.camera.center_subpx();
        h = fold_i64(h, i64::from(cx));
        h = fold_i64(h, i64::from(cy));
        let state_tag: i64 = match self.player_state {
            PlayerState::Playing => 0,
            PlayerState::Hurt { ticks_left } => 1_000 + i64::from(ticks_left),
            PlayerState::Cleared => 2,
        };
        h = fold_i64(h, state_tag);
        h = fold_i64(h, i64::from(self.coins));
        h = fold_i64(h, i64::from(self.deaths));
        h = fold_i64(h, self.entities.len() as i64);
        for (id, e) in self.entities.iter() {
            h = fnv1a_fold(h, &id.to_u64().to_le_bytes());
            h = fold_i64(h, i64::from(e.x));
            h = fold_i64(h, i64::from(e.anim.frame_index()));
        }
        self.state_hash = h;
    }

    /// Mix one presentation frame of SFX audio (`AUDIO_SAMPLES_PER_FRAME`
    /// samples) and fold it into the audio hash. Silent frames are skipped.
    pub fn mix_audio_frame(&mut self) -> Result<usize, GameError> {
        if self.sfx.active_bank_voices() == 0 {
            return Ok(0);
        }
        let n = mix_bank_into(&mut self.sfx, &mut self.audio_scratch)?;
        let mut h = self.audio_hash;
        for s in self.audio_scratch.iter().take(n) {
            h = fnv1a_fold(h, &s.to_le_bytes());
        }
        self.audio_hash = h;
        Ok(n)
    }

    // -----------------------------------------------------------------------
    // Read-only accessors
    // -----------------------------------------------------------------------

    /// Stage number (`1..=3`).
    pub const fn stage_index(&self) -> u8 {
        self.stage_index
    }
    /// Stage data (collider, cells, name).
    pub const fn stage(&self) -> &StageData {
        &self.stage
    }
    /// Player kinematic body.
    pub const fn body(&self) -> &KinematicBody2D {
        &self.body
    }
    /// Player facing (`-1` left / `1` right).
    pub const fn facing(&self) -> i8 {
        self.facing
    }
    /// Player state.
    pub const fn player_state(&self) -> PlayerState {
        self.player_state
    }
    /// Current player animation state.
    pub fn player_anim_state(&self) -> StateId {
        self.player_sm.current_state()
    }
    /// Current player animation frame.
    pub fn player_frame(&self) -> Result<AnimFrame, GameError> {
        Ok(self.player_anim.current_frame(&self.bank)?)
    }
    /// Current animation frame of an entity.
    pub fn entity_frame(&self, e: &Entity) -> Result<AnimFrame, GameError> {
        Ok(e.anim.current_frame(&self.bank)?)
    }
    /// Dense entity view `(EntityId, Entity)`.
    pub fn entities(&self) -> &[(EntityId, Entity)] {
        self.entities.as_slice()
    }
    /// Alive entity count.
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }
    /// Camera.
    pub const fn camera(&self) -> &Camera2D {
        &self.camera
    }
    /// Ticks simulated.
    pub const fn tick(&self) -> u64 {
        self.tick
    }
    /// Coins collected.
    pub const fn coins(&self) -> u32 {
        self.coins
    }
    /// Coins in the stage.
    pub const fn coins_total(&self) -> u32 {
        self.coins_total
    }
    /// Times the player was hurt.
    pub const fn deaths(&self) -> u32 {
        self.deaths
    }
    /// Whether the goal was reached.
    pub const fn cleared(&self) -> bool {
        self.clear_tick.is_some()
    }
    /// Tick on which the goal was reached.
    pub const fn clear_tick(&self) -> Option<u64> {
        self.clear_tick
    }
    /// Run counters.
    pub const fn stats(&self) -> GameStats {
        self.stats
    }
    /// Rolling FNV-1a hash of the full dynamic state.
    pub const fn state_hash(&self) -> u64 {
        self.state_hash
    }
    /// Rolling FNV-1a hash of all mixed SFX audio.
    pub const fn audio_hash(&self) -> u64 {
        self.audio_hash
    }
    /// Active SFX voices.
    pub fn active_voices(&self) -> usize {
        self.sfx.active_bank_voices()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(game: &mut Game, intent: PlayerIntent, ticks: u32) {
        for _ in 0..ticks {
            game.step(intent).expect("step");
        }
    }

    #[test]
    fn player_starts_grounded_after_one_tick() {
        let mut g = Game::new(1, 7).expect("game");
        run(&mut g, PlayerIntent::default(), 2);
        assert!(g.body().grounded);
        assert_eq!(g.player_state(), PlayerState::Playing);
        assert_eq!(g.player_anim_state(), PlayerAnim::Idle as StateId);
    }

    #[test]
    fn running_and_jumping_change_animation_state() {
        let mut g = Game::new(1, 7).expect("game");
        run(&mut g, PlayerIntent::from_buttons(BUTTON_RIGHT, 0), 12);
        assert_eq!(g.player_anim_state(), PlayerAnim::Run as StateId);
        let ev = g
            .step(PlayerIntent::from_buttons(
                BUTTON_RIGHT | BUTTON_JUMP,
                BUTTON_JUMP,
            ))
            .expect("jump");
        assert!(ev.jumped);
        g.step(PlayerIntent::from_buttons(BUTTON_RIGHT | BUTTON_JUMP, 0))
            .expect("rise");
        assert_eq!(g.player_anim_state(), PlayerAnim::Jump as StateId);
        assert!(g.active_voices() > 0);
        assert!(g.mix_audio_frame().expect("mix") > 0);
    }

    #[test]
    fn intent_from_buttons_cancels_opposing_directions() {
        let i = PlayerIntent::from_buttons(BUTTON_LEFT | BUTTON_RIGHT, 0);
        assert_eq!(i.move_x, 0);
        let i = PlayerIntent::from_buttons(BUTTON_LEFT | BUTTON_DOWN, BUTTON_JUMP);
        assert_eq!(i.move_x, -1);
        assert!(i.drop && i.jump_pressed && !i.jump_held);
    }

    #[test]
    fn falling_into_a_pit_hurts_and_respawns() {
        let stage = crate::stages::parse_stage("pit", &["", "", "P.......G", "###...###"])
            .expect("tiny stage");
        let mut g = Game::from_stage(9, stage, 1).expect("game");
        let mut hurt = false;
        let mut respawned = false;
        for _ in 0..200u32 {
            let ev = g
                .step(PlayerIntent::from_buttons(BUTTON_RIGHT, 0))
                .expect("step");
            hurt |= ev.hurt;
            respawned |= ev.respawned;
        }
        assert!(hurt, "pit should hurt");
        assert!(respawned, "player should respawn");
        assert!(g.deaths() >= 1);
        assert!(!g.cleared());
    }

    #[test]
    fn entity_cap_and_handles_are_consistent() {
        let g = Game::new(3, 0).expect("game");
        assert!(g.entity_count() <= MAX_ENTITIES);
        assert_eq!(g.entity_count(), g.stage().spawns.len());
        assert!(g.coins_total() > 0);
    }
}
