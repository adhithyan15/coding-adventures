//! # Pure-Integer 2D Platform Arena Duel Simulation (`play-duel2d`)
//!
//! 100% pure-integer / `Q24.8` fixed-point simulation (zero `f32`/`f64`/`libm`)
//! composing all validated 2D engine bricks:
//!
//! - [`physics2d_kinematic`]: swept-AABB fighter movement, gravity, coyote time,
//!   jump buffering, variable jump cut, one-way girder platforms, and hazard pits.
//! - [`camera2d_viewport`]: dynamic midpoint tracking of both fighters with
//!   world-bounds clamp, parallax scrolling, visible tile culling, and trauma shake.
//! - [`game_anim_tick`]: 6-state animation state machine (`Idle`, `Run`, `Jump`,
//!   `Attack`, `Hurt`, `KoOrVictory`) for both fighters.
//! - [`game_entity_handles`]: generational [`EntityAllocator`] + [`SparseSet`] for
//!   energy bolts, hit sparks, and arena power-ups.
//! - [`game_render_list`]: emits strictly pure-integer [`DrawCommand`]s into a
//!   [`RenderList`] -> [`FinalizedFrame`] (SHA-256 `render_hash`).
//! - [`game_rollback_net`]: implements [`RollbackSim`] (`save_state`, `load_state`,
//!   `step_tick`) with deterministic `D2D1` binary state serialization.

use crate::assets::{
    sprite_id, tile_id, FighterConfig, StageLayout, VerifiedAssets, STAGE_COLS, STAGE_ROWS,
    TILE_PX, TILE_SUBPX,
};
use camera2d_viewport::{
    Camera2D, CameraConfig, CameraError, ParallaxLayer, ViewportRect, WorldBounds,
};
use coding_adventures_sha256::Sha256Hasher;
use core::fmt;
use game_anim_tick::{
    AnimBank, AnimBox, AnimError, AnimEvent, AnimFrame, AnimPlayer, AnimStateMachine,
    AnimStateSpec, ClipId, LoopMode, StateId, TriggerId,
};
use game_entity_handles::{EntityAllocator, EntityError, EntityId, SparseSet};
use game_render_list::{DrawCommand, IntRect, RenderError as RenderListError, RenderList};
use game_rollback_net::{InputFrame, RollbackError, RollbackSim};
use physics2d_kinematic::{
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, StepContacts, TileColliderGrid,
    SUBPX_PER_PX,
};

/// Logical software framebuffer width in pixels (`320`).
pub const VIEW_W: u16 = 320;

/// Logical software framebuffer height in pixels (`180`).
pub const VIEW_H: u16 = 180;

/// Hard entity capacity in the arena (`64`, `CWE-400`).
pub const MAX_ENTITIES: usize = 64;

/// Maximum serialized `D2D1` simulation snapshot size in bytes (`4_096 <= 65_536`).
pub const MAX_SIM_STATE_BYTES: usize = 4_096;

/// Maximum `RenderList` commands per frame (`1_024 <= 16_384`).
pub const MAX_RENDER_COMMANDS: usize = 1_024;

/// Maximum `RenderList` clip stack depth (`8 <= 32`).
pub const MAX_RENDER_CLIP_DEPTH: usize = 8;

/// Fighter collision AABB width in `Q24.8` subpixels (`10 px`).
pub const FIGHTER_W: i32 = 10 * SUBPX_PER_PX;

/// Fighter collision AABB height in `Q24.8` subpixels (`14 px`).
pub const FIGHTER_H: i32 = 14 * SUBPX_PER_PX;

/// Energy bolt collision AABB width/height in `Q24.8` subpixels (`6 px`).
pub const BOLT_SIZE: i32 = 6 * SUBPX_PER_PX;

/// Power-up collision AABB width/height in `Q24.8` subpixels (`10 px`).
pub const POWERUP_SIZE: i32 = 10 * SUBPX_PER_PX;

/// Input button bit: move left.
pub const BTN_LEFT: u8 = 0;
/// Input button bit: move right.
pub const BTN_RIGHT: u8 = 1;
/// Input button bit: jump.
pub const BTN_JUMP: u8 = 2;
/// Input button bit: drop through one-way girders.
pub const BTN_DOWN: u8 = 3;
/// Input button bit: dash-strike melee attack.
pub const BTN_MELEE: u8 = 4;
/// Input button bit: energy bolt projectile.
pub const BTN_BOLT: u8 = 5;
/// Input button bit: shield / parry.
pub const BTN_PARRY: u8 = 6;
/// Input button bit: quit (host-only, ignored by simulation).
pub const BTN_QUIT: u8 = 7;

/// Bitmask of all simulation-visible input buttons (`0..=6`).
pub const SIM_BUTTON_MASK: u64 = 0x7F;

/// SFX trigger bit: jump.
pub const SFX_JUMP: u32 = 1 << 0;
/// SFX trigger bit: dash-strike melee swing.
pub const SFX_MELEE: u32 = 1 << 1;
/// SFX trigger bit: energy bolt launch.
pub const SFX_BOLT: u32 = 1 << 2;
/// SFX trigger bit: hit impact.
pub const SFX_HIT: u32 = 1 << 3;
/// SFX trigger bit: parry deflect.
pub const SFX_PARRY: u32 = 1 << 4;
/// SFX trigger bit: KO / round end.
pub const SFX_KO: u32 = 1 << 5;
/// SFX trigger bit: power-up pickup.
pub const SFX_POWERUP: u32 = 1 << 6;

const STATE_MAGIC: [u8; 4] = *b"D2D1";
const STATE_VERSION: u16 = 1;

const CLIP_IDLE: ClipId = 0;
const CLIP_RUN: ClipId = 1;
const CLIP_JUMP: ClipId = 2;
const CLIP_ATTACK: ClipId = 3;
const CLIP_HURT: ClipId = 4;
const CLIP_KO: ClipId = 5;
const CLIP_VICTORY: ClipId = 6;

const ANIM_EVENT_SCRATCH: usize = 8;

const ROUND_END_PAUSE_TICKS: u8 = 8;
const POWERUP_RESPAWN_TICKS: u16 = 120;
const MELEE_ENERGY_COST: i16 = 15;
const BOLT_ENERGY_COST: i16 = 20;
const PARRY_ENERGY_COST: i16 = 10;

/// Six deterministic animation states per fighter (`game-anim-tick`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum FighterAnimState {
    /// Standing idle.
    Idle = 0,
    /// Running along ground.
    Run = 1,
    /// Airborne jump / fall.
    Jump = 2,
    /// Dash-strike attack lunge.
    Attack = 3,
    /// Hitstun knockback.
    Hurt = 4,
    /// Round KO or match victory pose.
    KoOrVictory = 5,
}

impl FighterAnimState {
    const fn from_u16(raw: u16) -> Option<Self> {
        match raw {
            0 => Some(Self::Idle),
            1 => Some(Self::Run),
            2 => Some(Self::Jump),
            3 => Some(Self::Attack),
            4 => Some(Self::Hurt),
            5 => Some(Self::KoOrVictory),
            _ => None,
        }
    }
}

/// Power-up variant spawned at the arena pedestal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PowerUpKind {
    /// Restores 25 HP (capped at `max_hp`).
    Heal = 0,
    /// Restores 50 energy (capped at `max_energy`).
    Energy = 1,
}

/// Entity archetype managed by `EntityAllocator` + `SparseSet`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntityKind {
    /// Energy bolt projectile fired by a fighter.
    Bolt = 1,
    /// Ephemeral hit or parry spark burst.
    Spark = 2,
    /// Collectible arena power-up orb.
    PowerUp = 3,
}

/// Dense component record stored in `SparseSet<EntityData>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityData {
    /// Monotonic spawn identifier for deterministic iteration/serialization.
    pub uid: u32,
    /// Entity archetype.
    pub kind: EntityKind,
    /// Owning player index (`0` or `1`, or `255` for neutral power-ups).
    pub owner: u8,
    /// Power-up kind (only meaningful for `EntityKind::PowerUp`).
    pub powerup: PowerUpKind,
    /// Top-left X in `Q24.8` subpixels.
    pub x: i32,
    /// Top-left Y in `Q24.8` subpixels.
    pub y: i32,
    /// Horizontal velocity in `Q24.8` subpixels/tick.
    pub vx: i32,
    /// Vertical velocity in `Q24.8` subpixels/tick.
    pub vy: i32,
    /// Remaining lifetime in ticks (`0` = persistent until collected).
    pub ttl: u16,
    /// Damage inflicted on hit.
    pub damage: i16,
}

/// Per-fighter deterministic simulation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fighter {
    /// Swept-AABB platformer kinematic body (`physics2d-kinematic`).
    pub body: KinematicBody2D,
    /// Facing direction (`-1` left, `+1` right).
    pub facing: i8,
    /// Current HP (`0..=max_hp`).
    pub hp: i16,
    /// Current energy (`0..=max_energy`).
    pub energy: i16,
    /// Round wins (`0..=rounds_to_win`).
    pub wins: u8,
    /// Active melee dash-strike ticks remaining.
    pub attack_ticks: u8,
    /// Remaining melee cooldown ticks.
    pub attack_cooldown: u8,
    /// Remaining energy bolt cooldown ticks.
    pub bolt_cooldown: u8,
    /// Active shield/parry ticks remaining.
    pub parry_ticks: u8,
    /// Remaining parry cooldown ticks.
    pub parry_cooldown: u8,
    /// Remaining hitstun hurt ticks.
    pub hurt_ticks: u8,
    /// Remaining post-hit invulnerability ticks.
    pub invuln_ticks: u8,
    /// Remaining parry-stun ticks (when own attack got parried).
    pub stun_ticks: u8,
    /// Guard bit preventing multi-hit from a single dash-strike swing.
    pub attack_hit_landed: bool,
    /// Dash-trail origin X in `Q24.8` subpixels.
    pub dash_origin_x: i32,
    /// Dash-trail origin Y in `Q24.8` subpixels.
    pub dash_origin_y: i32,
    /// Remaining dash-trail line visibility ticks.
    pub dash_trail_ticks: u8,
    /// 6-state animation state machine (`game-anim-tick`).
    pub anim_sm: AnimStateMachine,
    /// Animation clip playback cursor (`game-anim-tick`).
    pub anim_player: AnimPlayer,
}

/// Cumulative deterministic match telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct MatchStats {
    /// Successful melee dash-strike hits.
    pub melee_hits: u32,
    /// Successful energy bolt hits.
    pub bolt_hits: u32,
    /// Successful shield parries.
    pub parries: u32,
    /// Power-ups collected.
    pub powerups: u32,
    /// Total KOs scored.
    pub kos: u32,
    /// Entities dropped due to `MAX_ENTITIES` cap.
    pub dropped_entities: u32,
}

/// Errors returned by [`DuelWorld`] simulation or `D2D1` serialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuelSimError {
    /// Physics step or body validation failure.
    Physics(PhysicsError),
    /// Camera configuration or step failure.
    Camera(CameraError),
    /// Animation bank/player/state machine failure.
    Anim(AnimError),
    /// Entity allocator or sparse-set failure.
    Entity(EntityError),
    /// `RenderList` emission failure.
    RenderList(RenderListError),
    /// Stage blueprint or asset failure.
    Asset(&'static str),
    /// Corrupt `D2D1` serialized simulation state (`CWE-20` / `CWE-345`).
    CorruptState(&'static str),
    /// Serialized state exceeded buffer capacity.
    BufferTooSmall,
    /// Invalid input player count (expected 2).
    InvalidPlayerCount,
}

impl fmt::Display for DuelSimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Camera(e) => write!(f, "camera error: {e:?}"),
            Self::Anim(e) => write!(f, "animation error: {e:?}"),
            Self::Entity(e) => write!(f, "entity error: {e:?}"),
            Self::RenderList(e) => write!(f, "render list error: {e}"),
            Self::Asset(msg) => write!(f, "asset error: {msg}"),
            Self::CorruptState(msg) => write!(f, "corrupt D2D1 state: {msg}"),
            Self::BufferTooSmall => write!(f, "state buffer too small"),
            Self::InvalidPlayerCount => write!(f, "duel simulation requires 2 player inputs"),
        }
    }
}

impl std::error::Error for DuelSimError {}

impl From<PhysicsError> for DuelSimError {
    fn from(v: PhysicsError) -> Self {
        Self::Physics(v)
    }
}
impl From<CameraError> for DuelSimError {
    fn from(v: CameraError) -> Self {
        Self::Camera(v)
    }
}
impl From<AnimError> for DuelSimError {
    fn from(v: AnimError) -> Self {
        Self::Anim(v)
    }
}
impl From<EntityError> for DuelSimError {
    fn from(v: EntityError) -> Self {
        Self::Entity(v)
    }
}
impl From<RenderListError> for DuelSimError {
    fn from(v: RenderListError) -> Self {
        Self::RenderList(v)
    }
}

impl From<DuelSimError> for RollbackError {
    fn from(v: DuelSimError) -> Self {
        match v {
            DuelSimError::BufferTooSmall => Self::BufferTooSmall,
            DuelSimError::InvalidPlayerCount => Self::InvalidPlayer,
            _ => Self::MissingCheckpoint,
        }
    }
}

/// Complete deterministic 2-fighter arena duel simulation world.
#[derive(Clone, Debug)]
pub struct DuelWorld {
    stage_index: u8,
    stage: StageLayout,
    collider: TileColliderGrid,
    cfg: FighterConfig,
    phys_cfg: KinematicConfig,
    anim_bank: AnimBank,
    seed: u64,
    tick: u64,
    round: u8,
    round_end_ticks: u8,
    match_over: bool,
    winner: Option<u8>,
    fighters: [Fighter; 2],
    prev_buttons: [u64; 2],
    entities: EntityAllocator,
    entity_data: SparseSet<EntityData>,
    next_entity_uid: u32,
    powerup_timer: u16,
    last_tick_sfx: u32,
    stats: MatchStats,
    camera: Camera2D,
    far_parallax: ParallaxLayer,
}

impl DuelWorld {
    /// Construct a fresh duel simulation on `stage_index` (`1..=3`) using `VerifiedAssets`.
    pub fn new(assets: &VerifiedAssets, stage_index: u8, seed: u64) -> Result<Self, DuelSimError> {
        let stage = assets
            .stage(stage_index)
            .map_err(|_| DuelSimError::Asset("invalid stage index"))?
            .clone();
        let collider = stage
            .build_collider()
            .map_err(|_| DuelSimError::Asset("invalid stage collider"))?;
        let cfg = assets.fighter_cfg;
        let phys_cfg = KinematicConfig {
            gravity_subpx: 80,
            max_fall_speed_subpx: 1_792,
            max_move_speed_subpx: 640,
            accel_ground_subpx: 160,
            accel_air_subpx: 96,
            friction_ground_subpx: 160,
            jump_speed_subpx: 1_600,
            jump_cut_num: 1,
            jump_cut_den: 2,
            coyote_window_ticks: 5,
            jump_buffer_window_ticks: 5,
            wall_slide_max_fall_subpx: 512,
            max_substeps: 8,
            clamp_to_world: true,
        };
        let anim_bank = build_anim_bank()?;

        let f0 = build_fighter(&stage, &cfg, &anim_bank, 0, 0)?;
        let f1 = build_fighter(&stage, &cfg, &anim_bank, 1, 0)?;

        let bounds = WorldBounds::from_pixels(
            0,
            0,
            i32::from(STAGE_COLS) * (TILE_PX as i32),
            i32::from(STAGE_ROWS) * (TILE_PX as i32),
        )?;
        // Note: shake_max_px is 0 inside Camera2D so Camera2D's internal RNG never
        // diverges across rollback/load_state; trauma() still decays via Camera2D::step
        // and deterministic shake is computed from (seed, tick, trauma) on emission.
        let cam_cfg = CameraConfig::new(
            ViewportRect::new(VIEW_W, VIEW_H)?,
            bounds,
            16 * SUBPX_PER_PX,
            10 * SUBPX_PER_PX,
            0,
            0,
            1,
            4,
            0,
            2_500,
        )?;
        let mut camera = Camera2D::new(cam_cfg, seed)?;
        let mid_x = (f0.body.x + f1.body.x) / 2;
        let mid_y = (f0.body.y + f1.body.y) / 2;
        camera.snap_to_target(mid_x, mid_y);

        let far_parallax = ParallaxLayer::new(1, 3, 1, 4, 0, 0)?;

        let mut world = Self {
            stage_index,
            stage,
            collider,
            cfg,
            phys_cfg,
            anim_bank,
            seed,
            tick: 0,
            round: 1,
            round_end_ticks: 0,
            match_over: false,
            winner: None,
            fighters: [f0, f1],
            prev_buttons: [0, 0],
            entities: EntityAllocator::new(MAX_ENTITIES)?,
            entity_data: SparseSet::with_capacity(MAX_ENTITIES)?,
            next_entity_uid: 1,
            powerup_timer: 45,
            last_tick_sfx: 0,
            stats: MatchStats::default(),
            camera,
            far_parallax,
        };
        world.spawn_powerup(PowerUpKind::Energy);
        Ok(world)
    }

    /// Current stage index (`1..=3`).
    pub const fn stage_index(&self) -> u8 {
        self.stage_index
    }

    /// Borrow verified stage layout.
    pub const fn stage(&self) -> &StageLayout {
        &self.stage
    }

    /// Borrow fighter balance config.
    pub const fn fighter_config(&self) -> &FighterConfig {
        &self.cfg
    }

    /// Current simulation tick.
    pub const fn tick(&self) -> u64 {
        self.tick
    }

    /// Current round (`1..=3`).
    pub const fn round(&self) -> u8 {
        self.round
    }

    /// True if either fighter reached `rounds_to_win`.
    pub const fn match_over(&self) -> bool {
        self.match_over
    }

    /// Winning player index (`Some(0)` = P1, `Some(1)` = P2, `None` = undecided).
    pub const fn winner(&self) -> Option<u8> {
        self.winner
    }

    /// Borrow both fighters.
    pub const fn fighters(&self) -> &[Fighter; 2] {
        &self.fighters
    }

    /// Borrow cumulative match statistics.
    pub const fn stats(&self) -> &MatchStats {
        &self.stats
    }

    /// Bitmask of `SFX_*` triggers emitted during the most recent tick.
    pub const fn last_tick_sfx(&self) -> u32 {
        self.last_tick_sfx
    }

    /// Number of currently alive arena entities (`<= MAX_ENTITIES`).
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    /// Borrow the active [`Camera2D`].
    pub const fn camera(&self) -> &Camera2D {
        &self.camera
    }

    /// Borrow live entity data sorted in deterministic spawn `uid` order.
    pub fn sorted_entities(&self) -> Vec<EntityData> {
        let mut out: Vec<EntityData> = self.entity_data.iter().map(|(_, d)| *d).collect();
        out.sort_unstable_by_key(|d| d.uid);
        out
    }

    /// Compute the deterministic FIPS 180-4 SHA-256 digest of the canonical `D2D1` state.
    pub fn state_sha256(&self) -> Result<[u8; 32], DuelSimError> {
        let mut buf = [0_u8; MAX_SIM_STATE_BYTES];
        let n = self.encode_state_into(&mut buf)?;
        let mut hasher = Sha256Hasher::new();
        hasher.update(&buf[..n]);
        Ok(hasher.digest())
    }

    /// Compute a compact 64-bit state hash derived from [`Self::state_sha256`].
    pub fn state_hash_u64(&self) -> Result<u64, DuelSimError> {
        let digest = self.state_sha256()?;
        Ok(u64::from_le_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ]))
    }

    /// Advance the duel simulation by one fixed tick using `inputs[0..2]`.
    pub fn step_duel_tick(&mut self, inputs: &[InputFrame]) -> Result<(), DuelSimError> {
        if inputs.len() < 2 {
            return Err(DuelSimError::InvalidPlayerCount);
        }
        self.last_tick_sfx = 0;

        let b0 = inputs[0].buttons_mask & SIM_BUTTON_MASK;
        let b1 = inputs[1].buttons_mask & SIM_BUTTON_MASK;
        let p0 = b0 & !self.prev_buttons[0];
        let p1 = b1 & !self.prev_buttons[1];
        self.prev_buttons = [b0, b1];

        if self.match_over {
            self.step_animations_only()?;
            self.step_camera();
            self.tick = self.tick.saturating_add(1);
            return Ok(());
        }

        if self.round_end_ticks > 0 {
            self.round_end_ticks -= 1;
            self.step_entities(true)?;
            self.step_animations_only()?;
            self.step_camera();
            if self.round_end_ticks == 0 && !self.match_over {
                self.start_next_round()?;
            }
            self.tick = self.tick.saturating_add(1);
            return Ok(());
        }

        // Step both fighters deterministically: P0 then P1.
        let held = [b0, b1];
        let pressed = [p0, p1];
        for idx in 0..2 {
            self.step_fighter_input_and_physics(idx, held[idx], pressed[idx])?;
        }

        // Resolve melee dash-strike hitboxes between fighters.
        self.resolve_melee_clashes();

        // Update bolts, sparks, and power-ups in canonical uid order.
        self.step_entities(false)?;

        // Periodic arena power-up spawn.
        if self.powerup_timer > 0 {
            self.powerup_timer -= 1;
        } else if !self.has_live_powerup() {
            let kind = if (self.tick / 60).is_multiple_of(2) {
                PowerUpKind::Heal
            } else {
                PowerUpKind::Energy
            };
            self.spawn_powerup(kind);
            self.powerup_timer = POWERUP_RESPAWN_TICKS;
        }

        // Check KOs at tick end.
        self.check_round_ko()?;

        // Update fighter animation state machines & players.
        self.step_fighter_animations()?;

        // Update dynamic midpoint camera.
        self.step_camera();

        self.tick = self.tick.saturating_add(1);
        Ok(())
    }

    fn step_fighter_input_and_physics(
        &mut self,
        idx: usize,
        held: u64,
        pressed: u64,
    ) -> Result<(), DuelSimError> {
        let mut f = self.fighters[idx];
        f.attack_cooldown = f.attack_cooldown.saturating_sub(1);
        f.bolt_cooldown = f.bolt_cooldown.saturating_sub(1);
        f.parry_cooldown = f.parry_cooldown.saturating_sub(1);
        f.hurt_ticks = f.hurt_ticks.saturating_sub(1);
        f.invuln_ticks = f.invuln_ticks.saturating_sub(1);
        f.stun_ticks = f.stun_ticks.saturating_sub(1);
        f.dash_trail_ticks = f.dash_trail_ticks.saturating_sub(1);

        if f.attack_ticks > 0 {
            f.attack_ticks -= 1;
        }
        if f.parry_ticks > 0 {
            f.parry_ticks -= 1;
        }

        // Passive energy regen (1 energy every 2 ticks when not attacking/parrying).
        if f.attack_ticks == 0 && f.parry_ticks == 0 && self.tick.is_multiple_of(2) {
            f.energy = (f.energy + 1).min(self.cfg.max_energy);
        }

        let can_act = f.hp > 0 && f.hurt_ticks == 0 && f.stun_ticks == 0;
        let move_x = if can_act && f.parry_ticks == 0 {
            let left = (held & (1 << BTN_LEFT)) != 0;
            let right = (held & (1 << BTN_RIGHT)) != 0;
            match (left, right) {
                (true, false) => -1,
                (false, true) => 1,
                _ => 0,
            }
        } else {
            0
        };

        if move_x != 0 && f.attack_ticks == 0 {
            f.facing = move_x;
        }

        let mut spawn_bolt = false;
        if can_act {
            // Parry / Shield activation
            if (pressed & (1 << BTN_PARRY)) != 0
                && f.parry_ticks == 0
                && f.parry_cooldown == 0
                && f.attack_ticks == 0
                && f.energy >= PARRY_ENERGY_COST
            {
                f.energy -= PARRY_ENERGY_COST;
                f.parry_ticks = self.cfg.parry_ticks;
                f.parry_cooldown = self.cfg.parry_cooldown_ticks;
                f.body.vx /= 2;
            }

            // Dash-strike melee attack
            if (pressed & (1 << BTN_MELEE)) != 0
                && f.attack_ticks == 0
                && f.attack_cooldown == 0
                && f.parry_ticks == 0
                && f.energy >= MELEE_ENERGY_COST
            {
                f.energy -= MELEE_ENERGY_COST;
                f.attack_ticks = self.cfg.dash_ticks;
                f.attack_cooldown = self.cfg.melee_cooldown_ticks;
                f.attack_hit_landed = false;
                f.dash_origin_x = f.body.x + FIGHTER_W / 2;
                f.dash_origin_y = f.body.y + FIGHTER_H / 2;
                f.dash_trail_ticks = self.cfg.dash_ticks + 4;
                f.body.vx = i32::from(f.facing) * self.cfg.dash_speed_subpx;
                f.body.vy = (f.body.vy).min(0) / 2;
                self.last_tick_sfx |= SFX_MELEE;
            }

            // Energy bolt ranged projectile
            if (pressed & (1 << BTN_BOLT)) != 0
                && f.bolt_cooldown == 0
                && f.attack_ticks == 0
                && f.parry_ticks == 0
                && f.energy >= BOLT_ENERGY_COST
            {
                f.energy -= BOLT_ENERGY_COST;
                f.bolt_cooldown = self.cfg.bolt_cooldown_ticks;
                spawn_bolt = true;
                self.last_tick_sfx |= SFX_BOLT;
            }
        }

        // Maintain dash momentum during active dash-strike.
        if f.attack_ticks > 0 && f.hurt_ticks == 0 {
            f.body.vx = i32::from(f.facing) * self.cfg.dash_speed_subpx;
        }

        let k_input = KinematicInput {
            move_x: if f.attack_ticks > 0 { 0 } else { move_x },
            move_y: 0,
            jump_pressed: can_act && f.parry_ticks == 0 && (pressed & (1 << BTN_JUMP)) != 0,
            jump_held: can_act && (held & (1 << BTN_JUMP)) != 0,
            drop_through: can_act && (held & (1 << BTN_DOWN)) != 0,
        };

        let mut phys_cfg = self.phys_cfg;
        if f.attack_ticks > 0 || f.hurt_ticks > 0 {
            // Allow dash-strike and knockback to exceed base run speed cleanly.
            phys_cfg.max_move_speed_subpx = self.cfg.dash_speed_subpx.max(1_600);
        }

        let contacts: StepContacts = self.collider.step_body(&mut f.body, &phys_cfg, k_input)?;
        if contacts.jumped {
            self.last_tick_sfx |= SFX_JUMP;
        }

        if contacts.touching_hazard && f.invuln_ticks == 0 && f.hp > 0 {
            f.hp = (f.hp - 35).max(0);
            f.hurt_ticks = 16;
            f.invuln_ticks = 28;
            f.attack_ticks = 0;
            f.parry_ticks = 0;
            // Knock fighter upward and back toward arena center!
            let center_x = (i32::from(STAGE_COLS) * TILE_SUBPX) / 2;
            let push_dir = if f.body.x < center_x { 1 } else { -1 };
            f.body.vx = push_dir * 768;
            f.body.vy = -1_400;
            self.camera.add_trauma(24_000);
            self.last_tick_sfx |= SFX_HIT;
        }

        self.fighters[idx] = f;

        if spawn_bolt {
            let bx = f.body.x
                + if f.facing > 0 {
                    FIGHTER_W + 2 * SUBPX_PER_PX
                } else {
                    -BOLT_SIZE - 2 * SUBPX_PER_PX
                };
            let by = f.body.y + 4 * SUBPX_PER_PX;
            let _ = self.spawn_entity(EntityData {
                uid: 0,
                kind: EntityKind::Bolt,
                owner: idx as u8,
                powerup: PowerUpKind::Heal,
                x: bx,
                y: by,
                vx: i32::from(f.facing) * self.cfg.bolt_speed_subpx,
                vy: 0,
                ttl: 65,
                damage: self.cfg.bolt_damage,
            });
        }

        Ok(())
    }

    fn resolve_melee_clashes(&mut self) {
        let f0_active = self.fighters[0].attack_ticks > 0 && !self.fighters[0].attack_hit_landed;
        let f1_active = self.fighters[1].attack_ticks > 0 && !self.fighters[1].attack_hit_landed;

        let box0 = melee_hitbox(&self.fighters[0]);
        let box1 = melee_hitbox(&self.fighters[1]);

        let hit0_on_1 = f0_active && aabb_overlap(box0, fighter_aabb(&self.fighters[1]));
        let hit1_on_0 = f1_active && aabb_overlap(box1, fighter_aabb(&self.fighters[0]));

        if hit0_on_1 && hit1_on_0 {
            // Mutual sword clash: spark and recoil both!
            self.fighters[0].attack_hit_landed = true;
            self.fighters[1].attack_hit_landed = true;
            self.fighters[0].attack_ticks = 0;
            self.fighters[1].attack_ticks = 0;
            self.fighters[0].body.vx = -i32::from(self.fighters[0].facing) * 640;
            self.fighters[1].body.vx = -i32::from(self.fighters[1].facing) * 640;
            self.camera.add_trauma(14_000);
            self.last_tick_sfx |= SFX_PARRY;
            let mx = (self.fighters[0].body.x + self.fighters[1].body.x) / 2;
            let my = (self.fighters[0].body.y + self.fighters[1].body.y) / 2;
            self.spawn_spark(mx, my);
            return;
        }

        if hit0_on_1 {
            self.apply_melee_hit(0, 1);
        }
        if hit1_on_0 {
            self.apply_melee_hit(1, 0);
        }
    }

    fn apply_melee_hit(&mut self, attacker_idx: usize, defender_idx: usize) {
        self.fighters[attacker_idx].attack_hit_landed = true;
        let atk_facing = self.fighters[attacker_idx].facing;
        let def = &mut self.fighters[defender_idx];
        if def.hp == 0 || def.invuln_ticks > 0 {
            return;
        }

        if def.parry_ticks > 0 {
            // Parried! Reflect stun back onto attacker.
            self.stats.parries = self.stats.parries.saturating_add(1);
            def.energy = (def.energy + 20).min(self.cfg.max_energy);
            self.fighters[attacker_idx].attack_ticks = 0;
            self.fighters[attacker_idx].stun_ticks = 18;
            self.fighters[attacker_idx].body.vx = -i32::from(atk_facing) * 640;
            self.fighters[attacker_idx].body.vy = -512;
            self.camera.add_trauma(16_000);
            self.last_tick_sfx |= SFX_PARRY;
            let sx = self.fighters[defender_idx].body.x;
            let sy = self.fighters[defender_idx].body.y;
            self.spawn_spark(sx, sy);
            return;
        }

        def.hp = (def.hp - self.cfg.melee_damage).max(0);
        def.hurt_ticks = 10;
        def.invuln_ticks = 10;
        def.attack_ticks = 0;
        def.body.vx = i32::from(atk_facing) * 896;
        def.body.vy = -768;
        self.stats.melee_hits = self.stats.melee_hits.saturating_add(1);
        self.camera.add_trauma(22_000);
        self.last_tick_sfx |= SFX_HIT;
        let sx = def.body.x;
        let sy = def.body.y;
        self.spawn_spark(sx, sy);
    }

    fn step_entities(&mut self, sparks_only: bool) -> Result<(), DuelSimError> {
        // Collect live entities in canonical uid order on stack (0 alloc).
        let mut ordered: [(u32, EntityId); MAX_ENTITIES] =
            [(0, EntityId::new(0, 1)?); MAX_ENTITIES];
        let mut count = 0_usize;
        for (id, data) in self.entity_data.iter() {
            if count < MAX_ENTITIES {
                ordered[count] = (data.uid, *id);
                count += 1;
            }
        }
        ordered[..count].sort_unstable_by_key(|item| item.0);

        let mut to_despawn: [Option<EntityId>; MAX_ENTITIES] = [None; MAX_ENTITIES];
        let mut despawn_count = 0_usize;
        let mut sparks_to_spawn: [(i32, i32); 8] = [(0, 0); 8];
        let mut spark_count = 0_usize;

        for &(_, id) in ordered.iter().take(count) {
            let Some(mut data) = self.entity_data.get(id).copied() else {
                continue;
            };
            match data.kind {
                EntityKind::Spark => {
                    if data.ttl <= 1 {
                        to_despawn[despawn_count] = Some(id);
                        despawn_count += 1;
                    } else {
                        data.ttl -= 1;
                        let _ = self.entity_data.insert(id, data);
                    }
                }
                EntityKind::Bolt => {
                    if sparks_only {
                        to_despawn[despawn_count] = Some(id);
                        despawn_count += 1;
                        continue;
                    }
                    data.x = data.x.saturating_add(data.vx);
                    data.y = data.y.saturating_add(data.vy);
                    if data.ttl <= 1 || self.bolt_hits_solid(&data) {
                        if spark_count < sparks_to_spawn.len() {
                            sparks_to_spawn[spark_count] = (data.x, data.y);
                            spark_count += 1;
                        }
                        to_despawn[despawn_count] = Some(id);
                        despawn_count += 1;
                        continue;
                    }
                    data.ttl -= 1;

                    let target_idx = if data.owner == 0 { 1 } else { 0 };
                    let target = &mut self.fighters[target_idx];
                    let bolt_box = (data.x, data.y, BOLT_SIZE, BOLT_SIZE);
                    if target.hp > 0 && aabb_overlap(bolt_box, fighter_aabb(target)) {
                        if target.parry_ticks > 0 {
                            // Reflect energy bolt back toward original caster!
                            data.owner = target_idx as u8;
                            data.vx = -data.vx;
                            data.ttl = data.ttl.max(30);
                            target.energy = (target.energy + 15).min(self.cfg.max_energy);
                            self.stats.parries = self.stats.parries.saturating_add(1);
                            self.camera.add_trauma(14_000);
                            self.last_tick_sfx |= SFX_PARRY;
                            if spark_count < sparks_to_spawn.len() {
                                sparks_to_spawn[spark_count] = (data.x, data.y);
                                spark_count += 1;
                            }
                            let _ = self.entity_data.insert(id, data);
                        } else if target.invuln_ticks == 0 {
                            target.hp = (target.hp - data.damage).max(0);
                            target.hurt_ticks = 10;
                            target.invuln_ticks = 10;
                            target.attack_ticks = 0;
                            let dir = if data.vx >= 0 { 1 } else { -1 };
                            target.body.vx = dir * 640;
                            target.body.vy = -512;
                            self.stats.bolt_hits = self.stats.bolt_hits.saturating_add(1);
                            self.camera.add_trauma(18_000);
                            self.last_tick_sfx |= SFX_HIT;
                            if spark_count < sparks_to_spawn.len() {
                                sparks_to_spawn[spark_count] = (data.x, data.y);
                                spark_count += 1;
                            }
                            to_despawn[despawn_count] = Some(id);
                            despawn_count += 1;
                        } else {
                            let _ = self.entity_data.insert(id, data);
                        }
                    } else {
                        let _ = self.entity_data.insert(id, data);
                    }
                }
                EntityKind::PowerUp => {
                    if sparks_only {
                        continue;
                    }
                    let p_box = (data.x, data.y, POWERUP_SIZE, POWERUP_SIZE);
                    let mut picked = false;
                    for fighter in &mut self.fighters {
                        if fighter.hp > 0 && aabb_overlap(p_box, fighter_aabb(fighter)) {
                            match data.powerup {
                                PowerUpKind::Heal => {
                                    fighter.hp = (fighter.hp + 25).min(self.cfg.max_hp);
                                }
                                PowerUpKind::Energy => {
                                    fighter.energy = (fighter.energy + 50).min(self.cfg.max_energy);
                                }
                            }
                            self.stats.powerups = self.stats.powerups.saturating_add(1);
                            self.last_tick_sfx |= SFX_POWERUP;
                            picked = true;
                            break;
                        }
                    }
                    if picked {
                        if spark_count < sparks_to_spawn.len() {
                            sparks_to_spawn[spark_count] = (data.x, data.y);
                            spark_count += 1;
                        }
                        to_despawn[despawn_count] = Some(id);
                        despawn_count += 1;
                    }
                }
            }
        }

        for id in to_despawn.iter().take(despawn_count).flatten() {
            let _ = self.entity_data.remove(*id);
            let _ = self.entities.despawn(*id);
        }
        for &(sx, sy) in sparks_to_spawn.iter().take(spark_count) {
            self.spawn_spark(sx, sy);
        }
        Ok(())
    }

    fn bolt_hits_solid(&self, data: &EntityData) -> bool {
        let cx = data.x + BOLT_SIZE / 2;
        let cy = data.y + BOLT_SIZE / 2;
        if cx < 0 || cy < 0 {
            return true;
        }
        let tx = cx.div_euclid(TILE_SUBPX);
        let ty = cy.div_euclid(TILE_SUBPX);
        if tx < 0 || ty < 0 || tx >= i32::from(STAGE_COLS) || ty >= i32::from(STAGE_ROWS) {
            return true;
        }
        matches!(
            self.collider.get_tile(tx as u16, ty as u16),
            Ok(physics2d_kinematic::TileSolidity::Solid)
        )
    }

    fn has_live_powerup(&self) -> bool {
        self.entity_data
            .iter()
            .any(|(_, d)| d.kind == EntityKind::PowerUp)
    }

    fn spawn_powerup(&mut self, kind: PowerUpKind) {
        let (tx, ty) = self.stage.powerup_spawn;
        let x = i32::from(tx) * TILE_SUBPX + (TILE_SUBPX - POWERUP_SIZE) / 2;
        let y = i32::from(ty) * TILE_SUBPX + (TILE_SUBPX - POWERUP_SIZE) / 2;
        let _ = self.spawn_entity(EntityData {
            uid: 0,
            kind: EntityKind::PowerUp,
            owner: 255,
            powerup: kind,
            x,
            y,
            vx: 0,
            vy: 0,
            ttl: 0,
            damage: 0,
        });
    }

    fn spawn_spark(&mut self, x: i32, y: i32) {
        let _ = self.spawn_entity(EntityData {
            uid: 0,
            kind: EntityKind::Spark,
            owner: 255,
            powerup: PowerUpKind::Heal,
            x,
            y,
            vx: 0,
            vy: 0,
            ttl: 8,
            damage: 0,
        });
    }

    fn spawn_entity(&mut self, mut data: EntityData) -> Option<EntityId> {
        if self.entities.len() >= MAX_ENTITIES {
            self.stats.dropped_entities = self.stats.dropped_entities.saturating_add(1);
            return None;
        }
        let Ok(id) = self.entities.spawn() else {
            self.stats.dropped_entities = self.stats.dropped_entities.saturating_add(1);
            return None;
        };
        data.uid = self.next_entity_uid;
        self.next_entity_uid = self.next_entity_uid.saturating_add(1);
        if self
            .entity_data
            .insert_alive(&self.entities, id, data)
            .is_err()
        {
            let _ = self.entities.despawn(id);
            return None;
        }
        Some(id)
    }

    fn check_round_ko(&mut self) -> Result<(), DuelSimError> {
        let ko0 = self.fighters[0].hp <= 0;
        let ko1 = self.fighters[1].hp <= 0;
        if !ko0 && !ko1 {
            return Ok(());
        }

        self.stats.kos = self.stats.kos.saturating_add(1);
        self.camera.add_trauma(48_000);
        self.last_tick_sfx |= SFX_KO;

        if ko0 && !ko1 {
            self.fighters[1].wins = self.fighters[1].wins.saturating_add(1);
        } else if ko1 && !ko0 {
            self.fighters[0].wins = self.fighters[0].wins.saturating_add(1);
        } else {
            // Double KO: award point to fighter with higher remaining round count lead or P1 tiebreak if final.
            if self.fighters[0].wins < self.cfg.rounds_to_win - 1 {
                self.fighters[0].wins = self.fighters[0].wins.saturating_add(1);
            }
            if self.fighters[1].wins < self.cfg.rounds_to_win - 1 {
                self.fighters[1].wins = self.fighters[1].wins.saturating_add(1);
            }
        }

        if self.fighters[0].wins >= self.cfg.rounds_to_win {
            self.match_over = true;
            self.winner = Some(0);
        } else if self.fighters[1].wins >= self.cfg.rounds_to_win {
            self.match_over = true;
            self.winner = Some(1);
        } else {
            self.round_end_ticks = ROUND_END_PAUSE_TICKS;
        }
        Ok(())
    }

    fn start_next_round(&mut self) -> Result<(), DuelSimError> {
        let wins0 = self.fighters[0].wins;
        let wins1 = self.fighters[1].wins;
        self.round = self.round.saturating_add(1);
        self.fighters[0] = build_fighter(&self.stage, &self.cfg, &self.anim_bank, 0, wins0)?;
        self.fighters[1] = build_fighter(&self.stage, &self.cfg, &self.anim_bank, 1, wins1)?;
        self.entities.clear_reset();
        self.entity_data.clear();
        self.spawn_powerup(PowerUpKind::Energy);
        Ok(())
    }

    fn step_fighter_animations(&mut self) -> Result<(), DuelSimError> {
        let mut scratch = [AnimEvent {
            clip_id: 0,
            frame_index: 0,
            event_tag: 0,
            tick_offset: 0,
        }; ANIM_EVENT_SCRATCH];

        for idx in 0..2 {
            let f = &mut self.fighters[idx];
            let target_state = if f.hp <= 0 || self.match_over {
                FighterAnimState::KoOrVictory
            } else if f.hurt_ticks > 0 || f.stun_ticks > 0 {
                FighterAnimState::Hurt
            } else if f.attack_ticks > 0 {
                FighterAnimState::Attack
            } else if !f.body.grounded {
                FighterAnimState::Jump
            } else if f.body.vx != 0 {
                FighterAnimState::Run
            } else {
                FighterAnimState::Idle
            };

            let target_id = target_state as StateId;
            if f.anim_sm.current_state() != target_id {
                let trig = if target_state == FighterAnimState::KoOrVictory && f.hp > 0 {
                    7
                } else {
                    target_id + 1
                };
                let _ = f
                    .anim_sm
                    .trigger(&mut f.anim_player, &self.anim_bank, trig)?;
            }
            let _ = f.anim_sm.step_with_auto_transition(
                &mut f.anim_player,
                &self.anim_bank,
                1,
                &mut scratch,
            )?;
        }
        Ok(())
    }

    fn step_animations_only(&mut self) -> Result<(), DuelSimError> {
        self.step_fighter_animations()
    }

    fn step_camera(&mut self) {
        let cx = (self.fighters[0].body.x + self.fighters[1].body.x) / 2 + FIGHTER_W / 2;
        let cy = (self.fighters[0].body.y + self.fighters[1].body.y) / 2 + FIGHTER_H / 2;
        let lead_x = (self.fighters[0].facing + self.fighters[1].facing).clamp(-1, 1);
        self.camera.step(cx, cy, lead_x, 0);
    }

    /// Emit a complete pure-integer frame of [`DrawCommand`]s into `list` and finalize it
    /// (`game-render-list`, `GBL-057`).
    ///
    /// Simulation code writes **only** integer `DrawCommand`s into `RenderList` and never
    /// touches pixels, palettes, or platform APIs.
    pub fn emit_render_list<'a>(
        &self,
        list: &'a mut RenderList,
    ) -> Result<game_render_list::FinalizedFrame<'a>, DuelSimError> {
        list.begin_frame(self.tick, VIEW_W, VIEW_H)?;

        // 1. Clear backdrop sky.
        list.submit_clear(-20, 0, self.stage.sky_rgba)?;

        // Deterministic screen-shake offset derived purely from (seed, tick, trauma).
        let (base_cam_x, base_cam_y) = self.camera.pixel_origin();
        let (shake_x, shake_y) = deterministic_shake_px(self.seed, self.tick, self.camera.trauma());
        let cam_x = base_cam_x + shake_x;
        let cam_y = base_cam_y + shake_y;

        // 2. Parallax backdrop decorative TileSpans (layer -10, tileset_id 1).
        let (par_x, par_y) = self.camera.parallax_scroll_px(&self.far_parallax)?;
        let par_x_px = (par_x as i32).rem_euclid(32);
        let par_y_px = (par_y as i32).rem_euclid(32);
        for row in 0..7_i32 {
            for col in 0..11_i32 {
                let tile_index = if (row + col) % 2 == 0 {
                    tile_id::DECO_GRID
                } else {
                    tile_id::DECO_CLOUD
                };
                list.submit(
                    -10,
                    row,
                    DrawCommand::TileSpan {
                        tileset_id: 1,
                        tile_index,
                        dst_x: col * 32 - par_x_px,
                        dst_y: 16 + row * 28 - par_y_px,
                        width: TILE_PX as u16,
                        height: TILE_PX as u16,
                        flip_flags: 0,
                        palette_bank: self.stage.palette_bank,
                    },
                )?;
            }
        }

        // 3. Visible arena tiles via Camera2D::visible_tile_range (layer 0, tileset_id 0).
        let vis = self.camera.visible_tile_range(
            TILE_PX as u16,
            TILE_PX as u16,
            u32::from(STAGE_COLS),
            u32::from(STAGE_ROWS),
            1,
        )?;
        for ty in vis.min_ty..vis.max_ty {
            for tx in vis.min_tx..vis.max_tx {
                let idx = (ty as usize) * (STAGE_COLS as usize) + (tx as usize);
                let tid = self.stage.tiles[idx];
                if tid == tile_id::EMPTY {
                    continue;
                }
                let dst_x = (tx as i32) * (TILE_PX as i32) - cam_x;
                let dst_y = (ty as i32) * (TILE_PX as i32) - cam_y;
                list.submit(
                    0,
                    ty as i32,
                    DrawCommand::TileSpan {
                        tileset_id: 0,
                        tile_index: tid,
                        dst_x,
                        dst_y,
                        width: TILE_PX as u16,
                        height: TILE_PX as u16,
                        flip_flags: 0,
                        palette_bank: self.stage.palette_bank,
                    },
                )?;
            }
        }

        // 4. Dash-strike trails & parry lines (layer 5).
        for (p_idx, f) in self.fighters.iter().enumerate() {
            if f.dash_trail_ticks > 0 {
                let sx0 = f.dash_origin_x.div_euclid(SUBPX_PER_PX) - cam_x;
                let sy0 = f.dash_origin_y.div_euclid(SUBPX_PER_PX) - cam_y;
                let sx1 = (f.body.x + FIGHTER_W / 2).div_euclid(SUBPX_PER_PX) - cam_x;
                let sy1 = (f.body.y + FIGHTER_H / 2).div_euclid(SUBPX_PER_PX) - cam_y;
                let color = if p_idx == 0 { 0x4CEC_FFFF } else { 0xFF64_70FF };
                list.line(5, sy1, sx0, sy0, sx1, sy1, color)?;
                list.line(5, sy1 + 1, sx0, sy0 + 2, sx1, sy1 + 2, 0xFFFF_FFFF)?;
            }
        }

        // 5. Fighters, active slash arcs, parry shields, and live entities (layer 10).
        for (p_idx, f) in self.fighters.iter().enumerate() {
            let sx = (f.body.x - 3 * SUBPX_PER_PX).div_euclid(SUBPX_PER_PX) - cam_x;
            let sy = (f.body.y - 2 * SUBPX_PER_PX).div_euclid(SUBPX_PER_PX) - cam_y;
            let frame = f.anim_player.current_frame(&self.anim_bank)?;
            let flash = f.hurt_ticks > 0 && (self.tick / 2).is_multiple_of(2);
            let bank = if flash { 3 } else { p_idx as u8 };
            let flip_flags = u8::from((f.facing < 0) ^ frame.flip_x);
            list.submit(
                10,
                sy,
                DrawCommand::Sprite {
                    sheet_id: 0,
                    frame_index: frame.sprite_tile,
                    dst_x: sx,
                    dst_y: sy,
                    width: TILE_PX as u16,
                    height: TILE_PX as u16,
                    flip_flags,
                    palette_bank: bank,
                    tint_rgba: 0xFFFF_FFFF,
                },
            )?;

            if f.attack_ticks > 0 {
                let slash_x = sx + i32::from(f.facing) * 12;
                list.submit(
                    11,
                    sy,
                    DrawCommand::Sprite {
                        sheet_id: 1,
                        frame_index: sprite_id::SLASH_ARC,
                        dst_x: slash_x,
                        dst_y: sy,
                        width: TILE_PX as u16,
                        height: TILE_PX as u16,
                        flip_flags: u8::from(f.facing < 0),
                        palette_bank: 2,
                        tint_rgba: 0xFFFF_FFFF,
                    },
                )?;
            }
            if f.parry_ticks > 0 {
                list.submit(
                    11,
                    sy,
                    DrawCommand::Sprite {
                        sheet_id: 1,
                        frame_index: sprite_id::PARRY_SHIELD,
                        dst_x: sx,
                        dst_y: sy,
                        width: TILE_PX as u16,
                        height: TILE_PX as u16,
                        flip_flags: 0,
                        palette_bank: 2,
                        tint_rgba: 0xFFFF_FFFF,
                    },
                )?;
            }
        }

        for data in self.sorted_entities() {
            let sx = data.x.div_euclid(SUBPX_PER_PX) - cam_x;
            let sy = data.y.div_euclid(SUBPX_PER_PX) - cam_y;
            let (frame_index, bank) = match data.kind {
                EntityKind::Bolt => {
                    let f = if (self.tick / 3).is_multiple_of(2) {
                        sprite_id::BOLT0
                    } else {
                        sprite_id::BOLT1
                    };
                    (f, if data.owner == 0 { 0 } else { 1 })
                }
                EntityKind::Spark => {
                    let f = if data.ttl > 4 {
                        sprite_id::SPARK0
                    } else {
                        sprite_id::SPARK1
                    };
                    (f, 2)
                }
                EntityKind::PowerUp => {
                    let f = match data.powerup {
                        PowerUpKind::Heal => sprite_id::POWER_HEAL,
                        PowerUpKind::Energy => sprite_id::POWER_ENERGY,
                    };
                    (f, 2)
                }
            };
            list.submit(
                10,
                sy,
                DrawCommand::Sprite {
                    sheet_id: 1,
                    frame_index,
                    dst_x: sx - 3,
                    dst_y: sy - 3,
                    width: TILE_PX as u16,
                    height: TILE_PX as u16,
                    flip_flags: 0,
                    palette_bank: bank,
                    tint_rgba: 0xFFFF_FFFF,
                },
            )?;
        }

        // 6. Clipped Top HUD (PushClip / FillRect / PopClip, layer 100).
        list.push_clip(100, 0, IntRect::new(0, 0, VIEW_W, 20))?;
        list.fill_rect(100, 1, IntRect::new(0, 0, VIEW_W, 18), 0x0C10_1CE8)?;

        // P1 HP & Energy bars (left)
        let p1_hp_w = ((i32::from(self.fighters[0].hp.max(0)) * 110)
            / i32::from(self.cfg.max_hp.max(1))) as u16;
        let p1_en_w = ((i32::from(self.fighters[0].energy.max(0)) * 110)
            / i32::from(self.cfg.max_energy.max(1))) as u16;
        list.fill_rect(100, 2, IntRect::new(8, 3, 110, 6), 0x2428_38FF)?;
        if p1_hp_w > 0 {
            list.fill_rect(100, 3, IntRect::new(8, 3, p1_hp_w, 6), 0x489C_FCFF)?;
        }
        list.fill_rect(100, 2, IntRect::new(8, 11, 110, 3), 0x1E22_30FF)?;
        if p1_en_w > 0 {
            list.fill_rect(100, 3, IntRect::new(8, 11, p1_en_w, 3), 0x4CEC_FFFF)?;
        }
        for pip in 0..self.cfg.rounds_to_win {
            let px = 124 + i32::from(pip) * 8;
            let col = if self.fighters[0].wins > pip {
                0xFFE0_5CFF
            } else {
                0x363C_50FF
            };
            list.fill_rect(100, 3, IntRect::new(px, 4, 6, 6), col)?;
        }

        // P2 HP & Energy bars (right)
        let p2_hp_w = ((i32::from(self.fighters[1].hp.max(0)) * 110)
            / i32::from(self.cfg.max_hp.max(1))) as u16;
        let p2_en_w = ((i32::from(self.fighters[1].energy.max(0)) * 110)
            / i32::from(self.cfg.max_energy.max(1))) as u16;
        list.fill_rect(100, 2, IntRect::new(202, 3, 110, 6), 0x2428_38FF)?;
        if p2_hp_w > 0 {
            let rx = 202 + (110 - i32::from(p2_hp_w));
            list.fill_rect(100, 3, IntRect::new(rx, 3, p2_hp_w, 6), 0xEC4A_56FF)?;
        }
        list.fill_rect(100, 2, IntRect::new(202, 11, 110, 3), 0x1E22_30FF)?;
        if p2_en_w > 0 {
            let rx = 202 + (110 - i32::from(p2_en_w));
            list.fill_rect(100, 3, IntRect::new(rx, 11, p2_en_w, 3), 0xFF90_48FF)?;
        }
        for pip in 0..self.cfg.rounds_to_win {
            let px = 190 - i32::from(pip) * 8;
            let col = if self.fighters[1].wins > pip {
                0xFFE0_5CFF
            } else {
                0x363C_50FF
            };
            list.fill_rect(100, 3, IntRect::new(px, 4, 6, 6), col)?;
        }

        // Center round indicator pip
        let round_col = if self.match_over {
            0x62EE_88FF
        } else {
            0xE8EE_FFFF
        };
        list.fill_rect(100, 3, IntRect::new(155, 4, 10, 8), round_col)?;
        list.pop_clip(100, 4)?;

        Ok(list.finalize()?)
    }

    /// Encode the complete canonical simulation state into `out` (`D2D1` format, `0` alloc).
    pub fn encode_state_into(&self, out: &mut [u8]) -> Result<usize, DuelSimError> {
        let sorted_ents = self.sorted_entities();
        let needed = 96 + 2 * 96 + 10 + 2 + sorted_ents.len() * 32;
        if out.len() < needed {
            return Err(DuelSimError::BufferTooSmall);
        }

        let mut cur = 0_usize;
        write_bytes(out, &mut cur, &STATE_MAGIC)?;
        write_u16(out, &mut cur, STATE_VERSION)?;
        write_u8(out, &mut cur, self.stage_index)?;
        write_u8(out, &mut cur, self.round)?;
        write_u8(out, &mut cur, self.round_end_ticks)?;
        write_u8(out, &mut cur, u8::from(self.match_over))?;
        write_u8(out, &mut cur, self.winner.unwrap_or(255))?;
        write_u8(out, &mut cur, 0)?;

        write_u64(out, &mut cur, self.seed)?;
        write_u64(out, &mut cur, self.tick)?;
        write_u32(out, &mut cur, self.next_entity_uid)?;
        write_u16(out, &mut cur, self.powerup_timer)?;
        write_u32(out, &mut cur, self.last_tick_sfx)?;
        write_u64(out, &mut cur, self.prev_buttons[0])?;
        write_u64(out, &mut cur, self.prev_buttons[1])?;

        write_u32(out, &mut cur, self.stats.melee_hits)?;
        write_u32(out, &mut cur, self.stats.bolt_hits)?;
        write_u32(out, &mut cur, self.stats.parries)?;
        write_u32(out, &mut cur, self.stats.powerups)?;
        write_u32(out, &mut cur, self.stats.kos)?;
        write_u32(out, &mut cur, self.stats.dropped_entities)?;

        let (cam_x, cam_y) = self.camera.center_subpx();
        write_i32(out, &mut cur, cam_x)?;
        write_i32(out, &mut cur, cam_y)?;
        write_u16(out, &mut cur, self.camera.trauma())?;

        for f in &self.fighters {
            write_i32(out, &mut cur, f.body.x)?;
            write_i32(out, &mut cur, f.body.y)?;
            write_i32(out, &mut cur, f.body.w)?;
            write_i32(out, &mut cur, f.body.h)?;
            write_i32(out, &mut cur, f.body.vx)?;
            write_i32(out, &mut cur, f.body.vy)?;
            write_u8(out, &mut cur, f.body.coyote_ticks)?;
            write_u8(out, &mut cur, f.body.jump_buffer_ticks)?;
            let body_flags = u8::from(f.body.grounded)
                | (u8::from(f.body.on_wall_left) << 1)
                | (u8::from(f.body.on_wall_right) << 2)
                | (u8::from(f.body.hit_ceiling) << 3)
                | (u8::from(f.body.touching_hazard) << 4);
            write_u8(out, &mut cur, body_flags)?;
            write_u8(out, &mut cur, f.facing as u8)?;
            write_i16(out, &mut cur, f.hp)?;
            write_i16(out, &mut cur, f.energy)?;
            write_u8(out, &mut cur, f.wins)?;
            write_u8(out, &mut cur, f.attack_ticks)?;
            write_u8(out, &mut cur, f.attack_cooldown)?;
            write_u8(out, &mut cur, f.bolt_cooldown)?;
            write_u8(out, &mut cur, f.parry_ticks)?;
            write_u8(out, &mut cur, f.parry_cooldown)?;
            write_u8(out, &mut cur, f.hurt_ticks)?;
            write_u8(out, &mut cur, f.invuln_ticks)?;
            write_u8(out, &mut cur, f.stun_ticks)?;
            write_u8(out, &mut cur, u8::from(f.attack_hit_landed))?;
            write_i32(out, &mut cur, f.dash_origin_x)?;
            write_i32(out, &mut cur, f.dash_origin_y)?;
            write_u8(out, &mut cur, f.dash_trail_ticks)?;
            write_u16(out, &mut cur, f.anim_sm.current_state())?;
            write_u16(out, &mut cur, f.anim_player.clip_id())?;
            write_u16(out, &mut cur, f.anim_player.frame_index())?;
            write_u16(out, &mut cur, f.anim_player.ticks_in_frame())?;
            write_u8(out, &mut cur, f.anim_player.direction() as u8)?;
            write_u8(out, &mut cur, u8::from(f.anim_player.is_finished()))?;
            write_u32(out, &mut cur, f.anim_player.cycle_count())?;
            write_u16(out, &mut cur, f.anim_player.speed_num())?;
            write_u16(out, &mut cur, f.anim_player.speed_den())?;
            write_u32(out, &mut cur, f.anim_player.speed_accum())?;
        }

        let ent_count = u16::try_from(sorted_ents.len())
            .map_err(|_| DuelSimError::CorruptState("entity count"))?;
        write_u16(out, &mut cur, ent_count)?;
        for ent in &sorted_ents {
            write_u32(out, &mut cur, ent.uid)?;
            write_u8(out, &mut cur, ent.kind as u8)?;
            write_u8(out, &mut cur, ent.owner)?;
            write_u8(out, &mut cur, ent.powerup as u8)?;
            write_i32(out, &mut cur, ent.x)?;
            write_i32(out, &mut cur, ent.y)?;
            write_i32(out, &mut cur, ent.vx)?;
            write_i32(out, &mut cur, ent.vy)?;
            write_u16(out, &mut cur, ent.ttl)?;
            write_i16(out, &mut cur, ent.damage)?;
        }

        Ok(cur)
    }

    /// Decode and atomically restore a `D2D1` snapshot into `self` (`0` alloc).
    pub fn decode_state_from(&mut self, bytes: &[u8]) -> Result<(), DuelSimError> {
        let mut cur = 0_usize;
        let magic = read_bytes::<4>(bytes, &mut cur)?;
        if magic != STATE_MAGIC {
            return Err(DuelSimError::CorruptState("magic mismatch"));
        }
        let version = read_u16(bytes, &mut cur)?;
        if version != STATE_VERSION {
            return Err(DuelSimError::CorruptState("version mismatch"));
        }
        let stage_index = read_u8(bytes, &mut cur)?;
        if stage_index != self.stage_index {
            return Err(DuelSimError::CorruptState("stage mismatch"));
        }
        let round = read_u8(bytes, &mut cur)?;
        if round == 0 || round > 16 {
            return Err(DuelSimError::CorruptState("round bounds"));
        }
        let round_end_ticks = read_u8(bytes, &mut cur)?;
        let match_over = read_u8(bytes, &mut cur)? != 0;
        let winner_raw = read_u8(bytes, &mut cur)?;
        let winner = match winner_raw {
            0 => Some(0),
            1 => Some(1),
            255 => None,
            _ => return Err(DuelSimError::CorruptState("winner discriminant")),
        };
        let _pad = read_u8(bytes, &mut cur)?;

        let seed = read_u64(bytes, &mut cur)?;
        let tick = read_u64(bytes, &mut cur)?;
        let next_entity_uid = read_u32(bytes, &mut cur)?;
        let powerup_timer = read_u16(bytes, &mut cur)?;
        let last_tick_sfx = read_u32(bytes, &mut cur)?;
        let prev0 = read_u64(bytes, &mut cur)?;
        let prev1 = read_u64(bytes, &mut cur)?;

        let stats = MatchStats {
            melee_hits: read_u32(bytes, &mut cur)?,
            bolt_hits: read_u32(bytes, &mut cur)?,
            parries: read_u32(bytes, &mut cur)?,
            powerups: read_u32(bytes, &mut cur)?,
            kos: read_u32(bytes, &mut cur)?,
            dropped_entities: read_u32(bytes, &mut cur)?,
        };

        let cam_x = read_i32(bytes, &mut cur)?;
        let cam_y = read_i32(bytes, &mut cur)?;
        let trauma = read_u16(bytes, &mut cur)?;

        let mut fighters = self.fighters;
        for dst in &mut fighters {
            let bx = read_i32(bytes, &mut cur)?;
            let by = read_i32(bytes, &mut cur)?;
            let bw = read_i32(bytes, &mut cur)?;
            let bh = read_i32(bytes, &mut cur)?;
            if bw != FIGHTER_W || bh != FIGHTER_H {
                return Err(DuelSimError::CorruptState("fighter dimensions"));
            }
            let mut body = KinematicBody2D::new(bx, by, bw, bh)?;
            body.vx = read_i32(bytes, &mut cur)?;
            body.vy = read_i32(bytes, &mut cur)?;
            body.coyote_ticks = read_u8(bytes, &mut cur)?;
            body.jump_buffer_ticks = read_u8(bytes, &mut cur)?;
            let body_flags = read_u8(bytes, &mut cur)?;
            body.grounded = (body_flags & 1) != 0;
            body.on_wall_left = (body_flags & 2) != 0;
            body.on_wall_right = (body_flags & 4) != 0;
            body.hit_ceiling = (body_flags & 8) != 0;
            body.touching_hazard = (body_flags & 16) != 0;

            let gw = self.collider.world_width_subpx();
            let gh = self.collider.world_height_subpx();
            if body.x < 0 || body.y < 0 || body.x + body.w > gw || body.y + body.h > gh {
                return Err(DuelSimError::CorruptState("fighter out of bounds"));
            }
            if self.collider.body_overlaps_solid(&body)? {
                return Err(DuelSimError::CorruptState("fighter overlaps solid tile"));
            }

            let facing = read_u8(bytes, &mut cur)? as i8;
            if facing != -1 && facing != 1 {
                return Err(DuelSimError::CorruptState("fighter facing"));
            }
            let hp = read_i16(bytes, &mut cur)?;
            let energy = read_i16(bytes, &mut cur)?;
            let wins = read_u8(bytes, &mut cur)?;
            let attack_ticks = read_u8(bytes, &mut cur)?;
            let attack_cooldown = read_u8(bytes, &mut cur)?;
            let bolt_cooldown = read_u8(bytes, &mut cur)?;
            let parry_ticks = read_u8(bytes, &mut cur)?;
            let parry_cooldown = read_u8(bytes, &mut cur)?;
            let hurt_ticks = read_u8(bytes, &mut cur)?;
            let invuln_ticks = read_u8(bytes, &mut cur)?;
            let stun_ticks = read_u8(bytes, &mut cur)?;
            let attack_hit_landed = read_u8(bytes, &mut cur)? != 0;
            let dash_origin_x = read_i32(bytes, &mut cur)?;
            let dash_origin_y = read_i32(bytes, &mut cur)?;
            let dash_trail_ticks = read_u8(bytes, &mut cur)?;

            let state_raw = read_u16(bytes, &mut cur)?;
            let state = FighterAnimState::from_u16(state_raw)
                .ok_or(DuelSimError::CorruptState("anim state"))?;
            let clip_id = read_u16(bytes, &mut cur)?;
            let frame_index = read_u16(bytes, &mut cur)?;
            let ticks_in_frame = read_u16(bytes, &mut cur)?;
            let anim_dir = read_u8(bytes, &mut cur)? as i8;
            let finished = read_u8(bytes, &mut cur)? != 0;
            let cycle_count = read_u32(bytes, &mut cur)?;
            let speed_num = read_u16(bytes, &mut cur)?;
            let speed_den = read_u16(bytes, &mut cur)?;
            let speed_accum = read_u32(bytes, &mut cur)?;

            let mut anim_sm = build_fighter_state_machine(&self.anim_bank)?;
            let mut anim_player = AnimPlayer::restore(
                &self.anim_bank,
                clip_id,
                frame_index,
                ticks_in_frame,
                anim_dir,
                finished,
                cycle_count,
                false,
                speed_num,
                speed_den,
                speed_accum,
            )?;
            if state != FighterAnimState::Idle {
                let trig = if state == FighterAnimState::KoOrVictory && hp > 0 {
                    7
                } else {
                    (state as StateId) + 1
                };
                let _ = anim_sm.trigger(&mut anim_player, &self.anim_bank, trig)?;
                anim_player = AnimPlayer::restore(
                    &self.anim_bank,
                    clip_id,
                    frame_index,
                    ticks_in_frame,
                    anim_dir,
                    finished,
                    cycle_count,
                    false,
                    speed_num,
                    speed_den,
                    speed_accum,
                )?;
            }

            *dst = Fighter {
                body,
                facing,
                hp,
                energy,
                wins,
                attack_ticks,
                attack_cooldown,
                bolt_cooldown,
                parry_ticks,
                parry_cooldown,
                hurt_ticks,
                invuln_ticks,
                stun_ticks,
                attack_hit_landed,
                dash_origin_x,
                dash_origin_y,
                dash_trail_ticks,
                anim_sm,
                anim_player,
            };
        }

        let ent_count = usize::from(read_u16(bytes, &mut cur)?);
        if ent_count > MAX_ENTITIES {
            return Err(DuelSimError::CorruptState(
                "entity count exceeds MAX_ENTITIES",
            ));
        }
        let mut ent_buf: [Option<EntityData>; MAX_ENTITIES] = [None; MAX_ENTITIES];
        for slot in ent_buf.iter_mut().take(ent_count) {
            let uid = read_u32(bytes, &mut cur)?;
            let kind_raw = read_u8(bytes, &mut cur)?;
            let kind = match kind_raw {
                1 => EntityKind::Bolt,
                2 => EntityKind::Spark,
                3 => EntityKind::PowerUp,
                _ => return Err(DuelSimError::CorruptState("entity kind")),
            };
            let owner = read_u8(bytes, &mut cur)?;
            let powerup = match read_u8(bytes, &mut cur)? {
                0 => PowerUpKind::Heal,
                1 => PowerUpKind::Energy,
                _ => return Err(DuelSimError::CorruptState("powerup kind")),
            };
            let x = read_i32(bytes, &mut cur)?;
            let y = read_i32(bytes, &mut cur)?;
            let vx = read_i32(bytes, &mut cur)?;
            let vy = read_i32(bytes, &mut cur)?;
            let ttl = read_u16(bytes, &mut cur)?;
            let damage = read_i16(bytes, &mut cur)?;
            *slot = Some(EntityData {
                uid,
                kind,
                owner,
                powerup,
                x,
                y,
                vx,
                vy,
                ttl,
                damage,
            });
        }

        if cur != bytes.len() {
            return Err(DuelSimError::CorruptState("trailing state bytes"));
        }

        // All checks passed -> atomic commit.
        self.round = round;
        self.round_end_ticks = round_end_ticks;
        self.match_over = match_over;
        self.winner = winner;
        self.seed = seed;
        self.tick = tick;
        self.next_entity_uid = next_entity_uid;
        self.powerup_timer = powerup_timer;
        self.last_tick_sfx = last_tick_sfx;
        self.prev_buttons = [prev0, prev1];
        self.stats = stats;
        self.fighters = fighters;
        self.camera.snap_to_target(cam_x, cam_y);
        self.camera.add_trauma(trauma);

        self.entities.clear_reset();
        self.entity_data.clear();
        for ent in ent_buf.iter().take(ent_count).flatten() {
            let id = self.entities.spawn()?;
            let _ = self.entity_data.insert_alive(&self.entities, id, *ent)?;
        }
        Ok(())
    }
}

impl RollbackSim for DuelWorld {
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        self.encode_state_into(out).map_err(RollbackError::from)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
        self.decode_state_from(bytes).map_err(RollbackError::from)
    }

    fn step_tick(&mut self, _tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
        self.step_duel_tick(inputs).map_err(RollbackError::from)
    }
}

fn build_fighter(
    stage: &StageLayout,
    cfg: &FighterConfig,
    bank: &AnimBank,
    player_idx: usize,
    wins: u8,
) -> Result<Fighter, DuelSimError> {
    let (tx, ty) = if player_idx == 0 {
        stage.p1_spawn
    } else {
        stage.p2_spawn
    };
    let x = i32::from(tx) * TILE_SUBPX + (TILE_SUBPX - FIGHTER_W) / 2;
    let y = (i32::from(ty) + 1) * TILE_SUBPX - FIGHTER_H;
    let mut body = KinematicBody2D::new(x, y, FIGHTER_W, FIGHTER_H)?;
    body.grounded = true;
    let anim_sm = build_fighter_state_machine(bank)?;
    let anim_player = anim_sm.sync_player(bank)?;
    Ok(Fighter {
        body,
        facing: if player_idx == 0 { 1 } else { -1 },
        hp: cfg.max_hp,
        energy: cfg.max_energy,
        wins,
        attack_ticks: 0,
        attack_cooldown: 0,
        bolt_cooldown: 0,
        parry_ticks: 0,
        parry_cooldown: 0,
        hurt_ticks: 0,
        invuln_ticks: 0,
        stun_ticks: 0,
        attack_hit_landed: false,
        dash_origin_x: x,
        dash_origin_y: y,
        dash_trail_ticks: 0,
        anim_sm,
        anim_player,
    })
}

fn build_anim_bank() -> Result<AnimBank, DuelSimError> {
    let mut bank = AnimBank::new();
    let frame = |tile: u16, ticks: u16| -> Result<AnimFrame, AnimError> {
        AnimFrame::new(tile, ticks, 0, 0, false, false, 0, AnimBox::default())
    };
    let idle = [frame(sprite_id::IDLE0, 18)?, frame(sprite_id::IDLE1, 18)?];
    let run = [frame(sprite_id::RUN0, 5)?, frame(sprite_id::RUN1, 5)?];
    let jump = [frame(sprite_id::JUMP, 60)?];
    let attack = [frame(sprite_id::ATTACK0, 6)?, frame(sprite_id::ATTACK1, 6)?];
    let hurt = [frame(sprite_id::HURT, 12)?];
    let ko = [frame(sprite_id::KO, 60)?];
    let victory = [frame(sprite_id::VICTORY, 16)?, frame(sprite_id::IDLE0, 16)?];

    let c0 = bank.add_clip(LoopMode::Loop, &idle)?;
    let c1 = bank.add_clip(LoopMode::Loop, &run)?;
    let c2 = bank.add_clip(LoopMode::OnceHold, &jump)?;
    let c3 = bank.add_clip(LoopMode::OnceHold, &attack)?;
    let c4 = bank.add_clip(LoopMode::Loop, &hurt)?;
    let c5 = bank.add_clip(LoopMode::OnceHold, &ko)?;
    let c6 = bank.add_clip(LoopMode::Loop, &victory)?;
    if (c0, c1, c2, c3, c4, c5, c6)
        != (
            CLIP_IDLE,
            CLIP_RUN,
            CLIP_JUMP,
            CLIP_ATTACK,
            CLIP_HURT,
            CLIP_KO,
            CLIP_VICTORY,
        )
    {
        return Err(DuelSimError::Asset("unexpected animation clip layout"));
    }
    Ok(bank)
}

fn build_fighter_state_machine(bank: &AnimBank) -> Result<AnimStateMachine, DuelSimError> {
    let states = [
        AnimStateSpec::new(CLIP_IDLE, None),
        AnimStateSpec::new(CLIP_RUN, None),
        AnimStateSpec::new(CLIP_JUMP, None),
        AnimStateSpec::new(CLIP_ATTACK, None),
        AnimStateSpec::new(CLIP_HURT, None),
        AnimStateSpec::new(CLIP_KO, None),
    ];
    let clips = [
        CLIP_IDLE,
        CLIP_RUN,
        CLIP_JUMP,
        CLIP_ATTACK,
        CLIP_HURT,
        CLIP_KO,
    ];
    let mut sm = AnimStateMachine::new(bank, &states, FighterAnimState::Idle as StateId)?;
    for (from_idx, _) in clips.iter().enumerate() {
        for (to_idx, &clip) in clips.iter().enumerate() {
            if from_idx != to_idx {
                let trig = (to_idx as TriggerId) + 1;
                sm.add_transition(
                    bank,
                    from_idx as StateId,
                    trig,
                    to_idx as StateId,
                    clip,
                    true,
                )?;
            }
        }
        if from_idx != FighterAnimState::KoOrVictory as usize {
            sm.add_transition(
                bank,
                from_idx as StateId,
                7,
                FighterAnimState::KoOrVictory as StateId,
                CLIP_VICTORY,
                true,
            )?;
        }
    }
    Ok(sm)
}

#[inline]
const fn fighter_aabb(f: &Fighter) -> (i32, i32, i32, i32) {
    (f.body.x, f.body.y, f.body.w, f.body.h)
}

#[inline]
const fn melee_hitbox(f: &Fighter) -> (i32, i32, i32, i32) {
    let reach = 14 * SUBPX_PER_PX;
    let hx = if f.facing > 0 {
        f.body.x + f.body.w - 2 * SUBPX_PER_PX
    } else {
        f.body.x - reach + 2 * SUBPX_PER_PX
    };
    (
        hx,
        f.body.y - 2 * SUBPX_PER_PX,
        reach,
        f.body.h + 4 * SUBPX_PER_PX,
    )
}

#[inline]
const fn aabb_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    let (ax, ay, aw, ah) = a;
    let (bx, by, bw, bh) = b;
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}

#[inline]
const fn deterministic_shake_px(seed: u64, tick: u64, trauma: u16) -> (i32, i32) {
    if trauma == 0 {
        return (0, 0);
    }
    let t = trauma as u64;
    let amp = (4 * t * t) / (65_535 * 65_535);
    if amp == 0 {
        return (0, 0);
    }
    let mut z = seed ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    let r1 = z ^ (z >> 31);
    let r2 = r1.rotate_left(17).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let span = 2 * amp + 1;
    let sx = (r1 % span) as i32 - (amp as i32);
    let sy = (r2 % span) as i32 - (amp as i32);
    (sx, sy)
}

#[inline]
fn write_bytes(out: &mut [u8], cur: &mut usize, src: &[u8]) -> Result<(), DuelSimError> {
    let end = cur
        .checked_add(src.len())
        .ok_or(DuelSimError::BufferTooSmall)?;
    let dst = out.get_mut(*cur..end).ok_or(DuelSimError::BufferTooSmall)?;
    dst.copy_from_slice(src);
    *cur = end;
    Ok(())
}

#[inline]
fn write_u8(out: &mut [u8], cur: &mut usize, v: u8) -> Result<(), DuelSimError> {
    write_bytes(out, cur, &[v])
}

#[inline]
fn write_u16(out: &mut [u8], cur: &mut usize, v: u16) -> Result<(), DuelSimError> {
    write_bytes(out, cur, &v.to_le_bytes())
}

#[inline]
fn write_i16(out: &mut [u8], cur: &mut usize, v: i16) -> Result<(), DuelSimError> {
    write_bytes(out, cur, &v.to_le_bytes())
}

#[inline]
fn write_u32(out: &mut [u8], cur: &mut usize, v: u32) -> Result<(), DuelSimError> {
    write_bytes(out, cur, &v.to_le_bytes())
}

#[inline]
fn write_i32(out: &mut [u8], cur: &mut usize, v: i32) -> Result<(), DuelSimError> {
    write_bytes(out, cur, &v.to_le_bytes())
}

#[inline]
fn write_u64(out: &mut [u8], cur: &mut usize, v: u64) -> Result<(), DuelSimError> {
    write_bytes(out, cur, &v.to_le_bytes())
}

#[inline]
fn read_bytes<const N: usize>(buf: &[u8], cur: &mut usize) -> Result<[u8; N], DuelSimError> {
    let end = cur
        .checked_add(N)
        .ok_or(DuelSimError::CorruptState("truncated state"))?;
    let src = buf
        .get(*cur..end)
        .ok_or(DuelSimError::CorruptState("truncated state"))?;
    let mut out = [0_u8; N];
    out.copy_from_slice(src);
    *cur = end;
    Ok(out)
}

#[inline]
fn read_u8(buf: &[u8], cur: &mut usize) -> Result<u8, DuelSimError> {
    Ok(read_bytes::<1>(buf, cur)?[0])
}

#[inline]
fn read_u16(buf: &[u8], cur: &mut usize) -> Result<u16, DuelSimError> {
    Ok(u16::from_le_bytes(read_bytes::<2>(buf, cur)?))
}

#[inline]
fn read_i16(buf: &[u8], cur: &mut usize) -> Result<i16, DuelSimError> {
    Ok(i16::from_le_bytes(read_bytes::<2>(buf, cur)?))
}

#[inline]
fn read_u32(buf: &[u8], cur: &mut usize) -> Result<u32, DuelSimError> {
    Ok(u32::from_le_bytes(read_bytes::<4>(buf, cur)?))
}

#[inline]
fn read_i32(buf: &[u8], cur: &mut usize) -> Result<i32, DuelSimError> {
    Ok(i32::from_le_bytes(read_bytes::<4>(buf, cur)?))
}

#[inline]
fn read_u64(buf: &[u8], cur: &mut usize) -> Result<u64, DuelSimError> {
    Ok(u64::from_le_bytes(read_bytes::<8>(buf, cur)?))
}
