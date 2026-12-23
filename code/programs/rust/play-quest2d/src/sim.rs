//! # Pure-Integer 2D Adventure Quest RPG Simulation (`play-quest2d`)
//!
//! 100% pure integer / `Q24.8` fixed-point simulation (zero `f32`/`f64`/`libm`)
//! composing all validated 2D engine bricks:
//!
//! - [`dialogue_quest_vm`]: `QuestState` (256 flags + 64 counters) and
//!   [`DialogueRunner`] executing the `GDQ1` branching dialogue graph.
//! - [`ui2d_hud_layout`]: [`HudLayout`] emitting anchored HP/Mana [`MeterBar`]s,
//!   quest counter [`BitmapText`], and interactive [`Panel`] + [`MenuList`]
//!   dialogue choice boxes directly into [`RenderList`].
//! - [`lighting2d_visibility`]: real-time symmetric shadowcasting FOV &
//!   multi-source torchlight on [`VisibilityGrid`].
//! - [`particles2d_pool`]: `Q24.8` fixed-point [`ParticlePool`] for torch
//!   embers, slash sparks, shard pickups, and quest-complete bursts.
//! - [`game_grid_nav`]: [`NavGrid`] A* pathfinding for NPC patrol and `--demo`
//!   quest autopilot.
//! - [`game_entity_handles`], [`physics2d_kinematic`], [`camera2d_viewport`],
//!   [`game_anim_tick`], [`game_render_list`], and [`game_replay_checkpoint`].

use crate::assets::{
    dialogue_nodes, quest_counters, quest_flags, sprite_id, tile_id, QuestAssetError, RegionLayout,
    VerifiedAssets, ENTITY_SHEET_ID, FONT_SHEET_ID, REGION_CELLS, REGION_COLS, REGION_COUNT,
    REGION_ROWS, TILE_PX, TILE_SUBPX,
};
use camera2d_viewport::{Camera2D, CameraConfig, CameraError, ViewportRect, WorldBounds};
use coding_adventures_sha256::Sha256Hasher;
use core::fmt;
use dialogue_quest_vm::{DialogueError, DialogueRunner, QuestState};
use game_anim_tick::{AnimBank, AnimBox, AnimError, AnimFrame, AnimPlayer, LoopMode};
use game_entity_handles::{EntityAllocator, EntityError, EntityId, SparseSet};
use game_grid_nav::{NavAlgorithm, NavCoord, NavError, NavGrid, NavOutcome, NavScratch, Topology};
use game_render_list::{
    DrawCommand, FinalizedFrame, IntRect, RenderError as RenderListError, RenderList,
};
use lighting2d_visibility::{
    CellOpacity, LightCombineMode, LightSource, VisibilityError, VisibilityGrid, VisibilityState,
};
use particles2d_pool::{
    EmitterSpec, OverflowPolicy, ParticleError, ParticlePool, ParticleSnapshot, Q8_ONE,
};
use physics2d_kinematic::{
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, TileColliderGrid, SUBPX_PER_PX,
};
use ui2d_hud_layout::{
    Anchor, BitmapText, HudError, HudLayout, HudWidget, LayoutBox, MenuList, MenuStyle, MeterBar,
    Panel,
};

/// Logical software framebuffer width in pixels (`320`).
pub const VIEW_W: u16 = 320;

/// Logical software framebuffer height in pixels (`180`).
pub const VIEW_H: u16 = 180;

/// Hard entity capacity per region (`64`, `CWE-400`).
pub const MAX_ENTITIES: usize = 64;

/// Maximum `RenderList` commands per frame (`2_048 <= 16_384`).
pub const MAX_RENDER_COMMANDS: usize = 2_048;

/// Maximum `RenderList` clip stack depth (`8 <= 32`).
pub const MAX_RENDER_CLIP_DEPTH: usize = 8;

/// Maximum serialized `QST1` snapshot size in bytes (`2_048`).
pub const MAX_SIM_STATE_BYTES: usize = 2_048;

/// Maximum particle capacity in [`ParticlePool`] (`256`).
pub const MAX_QUEST_PARTICLES: usize = 256;

/// Maximum A* expansions per path query (`1_024`).
pub const MAX_NAV_EXPANSIONS: u32 = 1_024;

/// Hero collision AABB width in `Q24.8` subpixels (`10 px`).
pub const ACTOR_W: i32 = 10 * SUBPX_PER_PX;

/// Hero collision AABB height in `Q24.8` subpixels (`10 px`).
pub const ACTOR_H: i32 = 10 * SUBPX_PER_PX;

/// Input bitmask: Move Left.
pub const BTN_LEFT: u16 = 1 << 0;
/// Input bitmask: Move Right.
pub const BTN_RIGHT: u16 = 1 << 1;
/// Input bitmask: Move Up.
pub const BTN_UP: u16 = 1 << 2;
/// Input bitmask: Move Down.
pub const BTN_DOWN: u16 = 1 << 3;
/// Input bitmask: Sword Slash / Attack.
pub const BTN_SLASH: u16 = 1 << 4;
/// Input bitmask: Interact / Talk / Confirm Menu Choice.
pub const BTN_INTERACT: u16 = 1 << 5;
/// Input bitmask: Quit.
pub const BTN_QUIT: u16 = 1 << 6;

/// Mask of simulation-relevant input bits.
pub const SIM_BUTTON_MASK: u16 =
    BTN_LEFT | BTN_RIGHT | BTN_UP | BTN_DOWN | BTN_SLASH | BTN_INTERACT;

/// Sound cue bitmask: Sword slash.
pub const SFX_SLASH: u8 = 1 << 0;
/// Sound cue bitmask: Dialogue open / choice confirm.
pub const SFX_DIALOGUE: u8 = 1 << 1;
/// Sound cue bitmask: Relic shard collected.
pub const SFX_SHARD: u8 = 1 << 2;
/// Sound cue bitmask: Enemy hit / defeated.
pub const SFX_HIT: u8 = 1 << 3;
/// Sound cue bitmask: Quest complete / victory fanfare.
pub const SFX_VICTORY: u8 = 1 << 4;

const QST1_MAGIC: [u8; 4] = *b"QST1";

/// Entity archetype tag stored in `SparseSet<ActorData>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ActorKind {
    /// Player hero.
    Hero = 0,
    /// Village Elder NPC.
    Elder = 1,
    /// Village Blacksmith NPC.
    Blacksmith = 2,
    /// Village Gatekeeper NPC.
    Gatekeeper = 3,
    /// Sunlit Shrine Spirit NPC.
    ShrineSpirit = 4,
    /// Ember Ruins Wisp enemy.
    RuinWisp = 5,
    /// Ember Ruins Guardian boss.
    RuinGuardian = 6,
    /// Collectible Relic Shard.
    RelicShard = 7,
}

/// Per-entity simulation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorData {
    /// Entity archetype.
    pub kind: ActorKind,
    /// Current hit points.
    pub hp: i32,
    /// Maximum hit points.
    pub max_hp: i32,
    /// Patrol / cooldown timer.
    pub timer: u16,
    /// Active flag (`false` when collected or defeated).
    pub alive: bool,
    /// Patrol anchor tile `(col, row)`.
    pub home_tile: (u16, u16),
}

/// Typed simulation errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestSimError {
    /// Asset pack error.
    Asset(QuestAssetError),
    /// Dialogue/Quest VM error.
    Dialogue(DialogueError),
    /// HUD layout error.
    Hud(HudError),
    /// Visibility/Lighting error.
    Visibility(VisibilityError),
    /// Particle pool error.
    Particle(ParticleError),
    /// Grid navigation error.
    Nav(NavError),
    /// Entity allocator error.
    Entity(EntityError),
    /// Physics error.
    Physics(PhysicsError),
    /// Camera error.
    Camera(CameraError),
    /// Animation error.
    Anim(AnimError),
    /// RenderList error.
    RenderList(RenderListError),
    /// Invalid region ID (`1..=3`).
    InvalidRegion(u8),
    /// Corrupt or oversized `QST1` checkpoint snapshot.
    InvalidSnapshot(&'static str),
}

impl fmt::Display for QuestSimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(e) => write!(f, "asset error: {e}"),
            Self::Dialogue(e) => write!(f, "dialogue error: {e}"),
            Self::Hud(e) => write!(f, "hud error: {e}"),
            Self::Visibility(e) => write!(f, "visibility error: {e}"),
            Self::Particle(e) => write!(f, "particle error: {e}"),
            Self::Nav(e) => write!(f, "nav error: {e}"),
            Self::Entity(e) => write!(f, "entity error: {e}"),
            Self::Physics(e) => write!(f, "physics error: {e}"),
            Self::Camera(e) => write!(f, "camera error: {e}"),
            Self::Anim(e) => write!(f, "anim error: {e}"),
            Self::RenderList(e) => write!(f, "render list error: {e}"),
            Self::InvalidRegion(r) => write!(f, "invalid region {r} (expected 1..={REGION_COUNT})"),
            Self::InvalidSnapshot(msg) => write!(f, "invalid snapshot: {msg}"),
        }
    }
}

impl std::error::Error for QuestSimError {}

impl From<QuestAssetError> for QuestSimError {
    fn from(v: QuestAssetError) -> Self {
        Self::Asset(v)
    }
}
impl From<DialogueError> for QuestSimError {
    fn from(v: DialogueError) -> Self {
        Self::Dialogue(v)
    }
}
impl From<HudError> for QuestSimError {
    fn from(v: HudError) -> Self {
        Self::Hud(v)
    }
}
impl From<VisibilityError> for QuestSimError {
    fn from(v: VisibilityError) -> Self {
        Self::Visibility(v)
    }
}
impl From<ParticleError> for QuestSimError {
    fn from(v: ParticleError) -> Self {
        Self::Particle(v)
    }
}
impl From<NavError> for QuestSimError {
    fn from(v: NavError) -> Self {
        Self::Nav(v)
    }
}
impl From<EntityError> for QuestSimError {
    fn from(v: EntityError) -> Self {
        Self::Entity(v)
    }
}
impl From<PhysicsError> for QuestSimError {
    fn from(v: PhysicsError) -> Self {
        Self::Physics(v)
    }
}
impl From<CameraError> for QuestSimError {
    fn from(v: CameraError) -> Self {
        Self::Camera(v)
    }
}
impl From<AnimError> for QuestSimError {
    fn from(v: AnimError) -> Self {
        Self::Anim(v)
    }
}
impl From<RenderListError> for QuestSimError {
    fn from(v: RenderListError) -> Self {
        Self::RenderList(v)
    }
}

/// Complete deterministic 2D Adventure Quest RPG world state.
pub struct QuestWorld {
    /// Verified `GAP1` + `GDQ1` assets.
    pub assets: VerifiedAssets,
    /// Current region `1..=3`.
    pub region_id: u8,
    /// Current simulation tick (`wrapping_add(1)` on step).
    pub sim_tick: u64,
    /// Deterministic seed.
    pub seed: u64,
    /// Hero mana (`0..=100`).
    pub mana: u32,
    /// Slash cooldown ticks remaining.
    pub slash_cooldown: u16,
    /// Active slash visual timer.
    pub slash_fx_ticks: u16,
    /// Previous frame button state for edge-triggered actions.
    pub prev_buttons: u16,
    /// Sound cue bitmask emitted on the latest tick.
    pub sfx_cues: u8,
    /// Quest flags & counters (`dialogue-quest-vm`).
    pub quest: QuestState,
    /// Branching dialogue runner (`dialogue-quest-vm`).
    pub dialogue: DialogueRunner,
    /// Active interactive choice menu (`ui2d-hud-layout`).
    pub choice_menu: Option<MenuList>,
    /// Mapped raw choice indices for the active `choice_menu`.
    pub choice_raw_indices: [u8; 6],
    /// Number of mapped choices in `choice_raw_indices`.
    pub choice_raw_len: usize,
    /// Real-time FOV & torchlight grid (`lighting2d-visibility`).
    pub visibility: VisibilityGrid,
    /// Fixed-point particle pool (`particles2d-pool`).
    pub particles: ParticlePool,
    /// Grid navigation map (`game-grid-nav`).
    pub nav_grid: NavGrid,
    /// Pre-allocated A* scratch buffer (`game-grid-nav`).
    pub nav_scratch: NavScratch,
    /// Generational entity allocator (`game-entity-handles`).
    pub entities: EntityAllocator,
    /// Hero entity handle.
    pub hero_id: EntityId,
    /// Kinematic AABB bodies (`physics2d-kinematic`).
    pub bodies: SparseSet<KinematicBody2D>,
    /// Per-entity RPG metadata.
    pub actors: SparseSet<ActorData>,
    /// Per-entity animation players (`game-anim-tick`).
    pub anims: SparseSet<AnimPlayer>,
    /// Shared animation clip bank (`game-anim-tick`).
    pub anim_bank: AnimBank,
    /// Tile collider grid (`physics2d-kinematic`).
    pub collider: TileColliderGrid,
    /// Viewport camera (`camera2d-viewport`).
    pub camera: Camera2D,
}

impl QuestWorld {
    /// Creates a new [`QuestWorld`] starting in `region_id` (`1..=3`).
    pub fn new(assets: VerifiedAssets, region_id: u8, seed: u64) -> Result<Self, QuestSimError> {
        if !(1..=REGION_COUNT).contains(&region_id) {
            return Err(QuestSimError::InvalidRegion(region_id));
        }

        let quest = assets.initial_quest;
        let dialogue = DialogueRunner::new();
        let visibility = VisibilityGrid::new(REGION_COLS, REGION_ROWS)?;
        let particles = ParticlePool::new(MAX_QUEST_PARTICLES, OverflowPolicy::OverwriteOldest)?;
        let nav_grid = NavGrid::new(REGION_COLS, REGION_ROWS, 1)?;
        let nav_scratch = NavScratch::new(REGION_CELLS)?;

        let mut entities = EntityAllocator::new(MAX_ENTITIES)?;
        let hero_id = entities.spawn()?;
        let bodies = SparseSet::with_capacity(MAX_ENTITIES)?;
        let actors = SparseSet::with_capacity(MAX_ENTITIES)?;
        let anims = SparseSet::with_capacity(MAX_ENTITIES)?;
        let anim_bank = build_anim_bank()?;

        let layout = assets.region(region_id)?.clone();
        let collider = layout.build_collider(false)?;

        let cam_cfg = CameraConfig::new(
            ViewportRect::new(VIEW_W, VIEW_H)?,
            WorldBounds::new(
                0,
                0,
                (REGION_COLS as i32) * TILE_SUBPX,
                (REGION_ROWS as i32) * TILE_SUBPX,
            )?,
            16 * SUBPX_PER_PX,
            12 * SUBPX_PER_PX,
            8 * SUBPX_PER_PX,
            8 * SUBPX_PER_PX,
            2,
            16,
            0,
            2_500,
        )?;
        let camera = Camera2D::new(cam_cfg, seed)?;

        let mut world = Self {
            assets,
            region_id,
            sim_tick: 0,
            seed,
            mana: 100,
            slash_cooldown: 0,
            slash_fx_ticks: 0,
            prev_buttons: 0,
            sfx_cues: 0,
            quest,
            dialogue,
            choice_menu: None,
            choice_raw_indices: [0; 6],
            choice_raw_len: 0,
            visibility,
            particles,
            nav_grid,
            nav_scratch,
            entities,
            hero_id,
            bodies,
            actors,
            anims,
            anim_bank,
            collider,
            camera,
        };
        world.load_region(region_id)?;
        if region_id >= 2 {
            world.quest.set_flag(quest_flags::FLAG_ELDER_SPOKEN, true)?;
            world
                .quest
                .set_flag(quest_flags::FLAG_VILLAGE_GATE_OPEN, true)?;
        }
        if region_id >= 3 {
            world
                .quest
                .set_flag(quest_flags::FLAG_GUARDIAN_DEFEATED, true)?;
            world.quest.set_counter(quest_counters::COUNTER_SHARDS, 2)?;
        }
        Ok(world)
    }

    /// Loads region `region_id` (`1..=3`), spawning its NPCs, enemies, shards,
    /// visibility grid, navigation costs, and hero position.
    pub fn load_region(&mut self, region_id: u8) -> Result<(), QuestSimError> {
        if !(1..=REGION_COUNT).contains(&region_id) {
            return Err(QuestSimError::InvalidRegion(region_id));
        }
        self.region_id = region_id;
        let layout = self.assets.region(region_id)?.clone();
        let gate_open = self.quest.flag(quest_flags::FLAG_VILLAGE_GATE_OPEN)?;

        // If starting directly in Region 2 or 3 for testing/demo, ensure prerequisites
        // are coherent when quests haven't been triggered yet.
        self.collider = layout.build_collider(gate_open)?;

        self.entities.clear_reset();
        self.bodies.clear();
        self.actors.clear();
        self.anims.clear();
        self.particles.clear();
        self.visibility.reset_fog();

        self.hero_id = self.entities.spawn()?;
        let hero_x = (layout.spawn_tile.0 as i32) * TILE_SUBPX + 3 * SUBPX_PER_PX;
        let hero_y = (layout.spawn_tile.1 as i32) * TILE_SUBPX + 3 * SUBPX_PER_PX;
        self.bodies.insert(
            self.hero_id,
            KinematicBody2D::new(hero_x, hero_y, ACTOR_W, ACTOR_H)?,
        )?;
        self.actors.insert(
            self.hero_id,
            ActorData {
                kind: ActorKind::Hero,
                hp: 100,
                max_hp: 100,
                timer: 0,
                alive: true,
                home_tile: layout.spawn_tile,
            },
        )?;
        self.anims
            .insert(self.hero_id, AnimPlayer::new(&self.anim_bank, 0)?)?;

        match region_id {
            1 => {
                self.spawn_actor(ActorKind::Elder, (6, 5), 100)?;
                self.spawn_actor(ActorKind::Blacksmith, (12, 4), 100)?;
                self.spawn_actor(ActorKind::Gatekeeper, (19, 7), 100)?;
            }
            2 => {
                self.spawn_actor(ActorKind::RelicShard, (7, 6), 1)?;
                self.spawn_actor(ActorKind::RelicShard, (13, 8), 1)?;
                self.spawn_actor(ActorKind::RuinWisp, (10, 7), 1)?;
                self.spawn_actor(ActorKind::RuinGuardian, (18, 7), 2)?;
            }
            _ => {
                self.spawn_actor(ActorKind::ShrineSpirit, (11, 7), 100)?;
            }
        }

        self.sync_grid_from_region(&layout)?;
        self.recompute_visibility_and_lighting(&layout)?;
        self.camera.snap_to_target(hero_x, hero_y);
        Ok(())
    }

    fn spawn_actor(
        &mut self,
        kind: ActorKind,
        tile: (u16, u16),
        hp: i32,
    ) -> Result<EntityId, QuestSimError> {
        let id = self.entities.spawn()?;
        let x = (tile.0 as i32) * TILE_SUBPX + 3 * SUBPX_PER_PX;
        let y = (tile.1 as i32) * TILE_SUBPX + 3 * SUBPX_PER_PX;
        self.bodies
            .insert(id, KinematicBody2D::new(x, y, ACTOR_W, ACTOR_H)?)?;
        self.actors.insert(
            id,
            ActorData {
                kind,
                hp,
                max_hp: hp,
                timer: 0,
                alive: true,
                home_tile: tile,
            },
        )?;
        self.anims
            .insert(id, AnimPlayer::new(&self.anim_bank, 0)?)?;
        Ok(id)
    }

    fn sync_grid_from_region(&mut self, layout: &RegionLayout) -> Result<(), QuestSimError> {
        let gate_open = self.quest.flag(quest_flags::FLAG_VILLAGE_GATE_OPEN)?;
        for row in 0..REGION_ROWS {
            for col in 0..REGION_COLS {
                let tid = layout.tiles[(row as usize) * (REGION_COLS as usize) + (col as usize)];
                let opaque = matches!(tid, tile_id::WALL | tile_id::BORDER)
                    || (tid == tile_id::GATE && !gate_open);
                self.visibility.set_opacity(
                    col as i32,
                    row as i32,
                    if opaque {
                        CellOpacity::Opaque
                    } else {
                        CellOpacity::Transparent
                    },
                )?;

                let cost = match tid {
                    tile_id::WALL | tile_id::BORDER | tile_id::ALTAR => 0,
                    tile_id::GATE if !gate_open => 0,
                    tile_id::HAZARD => 4,
                    _ => 1,
                };
                self.nav_grid.set_cost(NavCoord::new(col, row), cost)?;
            }
        }
        Ok(())
    }

    fn recompute_visibility_and_lighting(
        &mut self,
        layout: &RegionLayout,
    ) -> Result<(), QuestSimError> {
        let (hx, hy) = self.hero_tile();
        self.visibility.compute_fov(hx as i32, hy as i32, 9)?;

        let mut lights = [LightSource::new(0, 0, 0, 0, 0); 5];
        let mut count = 0usize;
        lights[count] = LightSource::new(hx as i32, hy as i32, 7, 220, 26);
        count += 1;
        for &(tx, ty) in layout.torches.iter().take(layout.torch_count.min(4)) {
            lights[count] = LightSource::new(tx as i32, ty as i32, 6, 200, 28);
            count += 1;
        }
        self.visibility
            .compute_lighting(&lights[..count], LightCombineMode::Max)?;
        Ok(())
    }

    /// Returns the hero's current tile `(col, row)`.
    pub fn hero_tile(&self) -> (u16, u16) {
        if let Some(body) = self.bodies.get(self.hero_id) {
            let cx = (body.x + body.w / 2) / TILE_SUBPX;
            let cy = (body.y + body.h / 2) / TILE_SUBPX;
            (
                cx.clamp(0, (REGION_COLS - 1) as i32) as u16,
                cy.clamp(0, (REGION_ROWS - 1) as i32) as u16,
            )
        } else {
            (1, 1)
        }
    }

    /// Returns `true` when the 3-region adventure quest is complete.
    pub fn is_victory(&self) -> bool {
        self.quest
            .flag(quest_flags::FLAG_QUEST_COMPLETE)
            .unwrap_or(false)
    }

    /// Advances the simulation by one deterministic 60 Hz tick.
    pub fn step_tick(&mut self, raw_buttons: u16) -> Result<(), QuestSimError> {
        let buttons = raw_buttons & SIM_BUTTON_MASK;
        let pressed = buttons & !self.prev_buttons;
        self.prev_buttons = buttons;
        self.sfx_cues = 0;

        // Safe wrapping increment (CWE-190: u64::MAX never panics in debug mode).
        self.sim_tick = self.sim_tick.wrapping_add(1);

        if self.slash_cooldown > 0 {
            self.slash_cooldown -= 1;
        }
        if self.slash_fx_ticks > 0 {
            self.slash_fx_ticks -= 1;
        }

        // Handle active dialogue menu first
        if self.dialogue.active_node().is_some() {
            self.step_dialogue_input(pressed)?;
        } else {
            self.step_world_movement(buttons, pressed)?;
        }

        // Emit ambient torch embers every 8 ticks & step particles
        let layout = self.assets.region(self.region_id)?.clone();
        if self.sim_tick.is_multiple_of(8) && layout.torch_count > 0 {
            let tidx = ((self.sim_tick / 8) as usize) % layout.torch_count;
            let (tx, ty) = layout.torches[tidx];
            let spec = EmitterSpec {
                origin_x_q8: ((tx as i32) * 16 + 8) * Q8_ONE,
                origin_y_q8: ((ty as i32) * 16 + 5) * Q8_ONE,
                count: 2,
                speed_min_q8: 32,
                speed_max_q8: 96,
                gravity_y_q8: -8,
                drag_shift: 4,
                ttl_min: 10,
                ttl_max: 20,
                size_px: 2,
                color_start_rgba: 0xFF_B0_30_FF,
                color_end_rgba: 0xC0_30_10_00,
                kind: 1,
                spread_mask: 0xFF,
            };
            let _ = self
                .particles
                .emit_burst(&spec, self.seed ^ self.sim_tick)?;
        }
        self.particles.step(-4, 4)?;

        // Step animations
        for (_id, anim) in self.anims.iter_mut() {
            let _ = anim.step(&self.anim_bank, 1, &mut [])?;
        }

        self.recompute_visibility_and_lighting(&layout)?;

        if let Some(hero_body) = self.bodies.get(self.hero_id) {
            let hx = hero_body.x + hero_body.w / 2;
            let hy = hero_body.y + hero_body.h / 2;
            let vx = (hero_body.vx.signum()).clamp(-1, 1) as i8;
            let vy = (hero_body.vy.signum()).clamp(-1, 1) as i8;
            self.camera.step(hx, hy, vx, vy);
        }

        Ok(())
    }

    fn step_dialogue_input(&mut self, pressed: u16) -> Result<(), QuestSimError> {
        if (pressed & BTN_UP) != 0 {
            if let Some(menu) = &mut self.choice_menu {
                menu.move_up();
                self.sfx_cues |= SFX_DIALOGUE;
            }
        } else if (pressed & BTN_DOWN) != 0 {
            if let Some(menu) = &mut self.choice_menu {
                menu.move_down();
                self.sfx_cues |= SFX_DIALOGUE;
            }
        } else if (pressed & BTN_INTERACT) != 0 {
            let selected = self.choice_menu.as_ref().and_then(|m| m.activate());
            if let Some(menu_idx) = selected {
                if menu_idx < self.choice_raw_len {
                    let raw_idx = self.choice_raw_indices[menu_idx] as usize;
                    let next = self.dialogue.choose(
                        raw_idx,
                        &self.assets.dialogue_graph,
                        &mut self.quest,
                    )?;
                    self.sfx_cues |= SFX_DIALOGUE;
                    if next.is_some() {
                        self.rebuild_choice_menu()?;
                    } else {
                        self.choice_menu = None;
                        self.choice_raw_len = 0;
                    }
                    // Sync gate/victory side effects
                    let layout = self.assets.region(self.region_id)?.clone();
                    let gate_open = self.quest.flag(quest_flags::FLAG_VILLAGE_GATE_OPEN)?;
                    self.collider = layout.build_collider(gate_open)?;
                    self.sync_grid_from_region(&layout)?;

                    if self.is_victory() {
                        self.sfx_cues |= SFX_VICTORY;
                        self.emit_burst_at_hero(0xFF_E0_40_FF, 0xFF_FF_FF_00, 24)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn step_world_movement(&mut self, buttons: u16, pressed: u16) -> Result<(), QuestSimError> {
        let mut move_x: i8 = 0;
        let mut move_y: i8 = 0;
        if (buttons & BTN_LEFT) != 0 {
            move_x -= 1;
        }
        if (buttons & BTN_RIGHT) != 0 {
            move_x += 1;
        }
        if (buttons & BTN_UP) != 0 {
            move_y -= 1;
        }
        if (buttons & BTN_DOWN) != 0 {
            move_y += 1;
        }

        let phys_cfg = KinematicConfig {
            gravity_subpx: 0,
            max_fall_speed_subpx: 0,
            max_move_speed_subpx: 6 * SUBPX_PER_PX,
            accel_ground_subpx: 6 * SUBPX_PER_PX,
            accel_air_subpx: 6 * SUBPX_PER_PX,
            friction_ground_subpx: 6 * SUBPX_PER_PX,
            jump_speed_subpx: 0,
            jump_cut_num: 1,
            jump_cut_den: 2,
            coyote_window_ticks: 0,
            jump_buffer_window_ticks: 0,
            wall_slide_max_fall_subpx: 0,
            max_substeps: 8,
            clamp_to_world: true,
        };

        if let Some(hero_body) = self.bodies.get_mut(self.hero_id) {
            let _ = self.collider.step_topdown_body(
                hero_body,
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

        // Collect nearby Relic Shards automatically
        let (hx, hy) = self.hero_center_subpx();
        let mut shard_collected = false;
        let ids: Vec<EntityId> = self.actors.iter().map(|(id, _)| *id).collect();
        for id in ids {
            if id == self.hero_id {
                continue;
            }
            if let Some(actor) = self.actors.get_mut(id) {
                if !actor.alive || actor.kind != ActorKind::RelicShard {
                    continue;
                }
                if let Some(body) = self.bodies.get(id) {
                    let bx = body.x + body.w / 2;
                    let by = body.y + body.h / 2;
                    if (hx - bx).abs() <= 18 * SUBPX_PER_PX && (hy - by).abs() <= 18 * SUBPX_PER_PX
                    {
                        actor.alive = false;
                        shard_collected = true;
                    }
                }
            }
        }
        if shard_collected {
            self.quest.add_counter(quest_counters::COUNTER_SHARDS, 1)?;
            self.sfx_cues |= SFX_SHARD;
            self.emit_burst_at_hero(0xFF_E0_50_FF, 0xFF_FF_80_00, 12)?;
        }

        // Sword slash attack
        if (pressed & BTN_SLASH) != 0 && self.slash_cooldown == 0 {
            self.slash_cooldown = 10;
            self.slash_fx_ticks = 6;
            self.sfx_cues |= SFX_SLASH;
            self.emit_burst_at_hero(0xE0_F0_FF_FF, 0x60_B0_FF_00, 8)?;
            self.perform_sword_slash(hx, hy)?;
        }

        // Interact with nearby NPC
        if (pressed & BTN_INTERACT) != 0 {
            if let Some(entry_node) = self.find_nearby_npc_entry(hx, hy) {
                self.dialogue
                    .start(&self.assets.dialogue_graph, entry_node, &self.quest)?;
                self.rebuild_choice_menu()?;
                self.sfx_cues |= SFX_DIALOGUE;
                return Ok(());
            }
        }

        // Check portal transition
        let htile = self.hero_tile();
        let layout = self.assets.region(self.region_id)?.clone();
        if let Some(portal) = layout.portal_tile {
            if htile == portal {
                match self.region_id {
                    1 if self.quest.flag(quest_flags::FLAG_VILLAGE_GATE_OPEN)? => {
                        self.load_region(2)?;
                    }
                    2 if self.quest.flag(quest_flags::FLAG_GUARDIAN_DEFEATED)? => {
                        self.load_region(3)?;
                    }
                    _ => {}
                }
            }
        }

        Ok(())
    }

    fn perform_sword_slash(&mut self, hx: i32, hy: i32) -> Result<(), QuestSimError> {
        let dmg = if self.quest.flag(quest_flags::FLAG_BLADE_FORGED)? {
            2
        } else {
            1
        };
        let mut hit_any = false;
        let mut guardian_slain = false;
        let ids: Vec<EntityId> = self.actors.iter().map(|(id, _)| *id).collect();
        for id in ids {
            if id == self.hero_id {
                continue;
            }
            if let Some(actor) = self.actors.get_mut(id) {
                if !actor.alive
                    || !matches!(actor.kind, ActorKind::RuinWisp | ActorKind::RuinGuardian)
                {
                    continue;
                }
                if let Some(body) = self.bodies.get(id) {
                    let bx = body.x + body.w / 2;
                    let by = body.y + body.h / 2;
                    if (hx - bx).abs() <= 26 * SUBPX_PER_PX && (hy - by).abs() <= 26 * SUBPX_PER_PX
                    {
                        actor.hp = actor.hp.saturating_sub(dmg);
                        hit_any = true;
                        if actor.hp <= 0 {
                            actor.alive = false;
                            if actor.kind == ActorKind::RuinGuardian {
                                guardian_slain = true;
                            }
                        }
                    }
                }
            }
        }
        if hit_any {
            self.sfx_cues |= SFX_HIT;
            self.camera.add_trauma(64);
        }
        if guardian_slain {
            self.quest
                .set_flag(quest_flags::FLAG_GUARDIAN_DEFEATED, true)?;
            self.quest
                .add_counter(quest_counters::COUNTER_GUARDIAN_KILLS, 1)?;
            self.emit_burst_at_hero(0xFF_60_40_FF, 0xFF_E0_40_00, 16)?;
        }
        Ok(())
    }

    fn find_nearby_npc_entry(&self, hx: i32, hy: i32) -> Option<u16> {
        for (id, actor) in self.actors.iter() {
            if !actor.alive {
                continue;
            }
            let entry = match actor.kind {
                ActorKind::Elder => dialogue_nodes::ELDER_ENTRY,
                ActorKind::Blacksmith => dialogue_nodes::BLACKSMITH_ENTRY,
                ActorKind::Gatekeeper => dialogue_nodes::GATEKEEPER_ENTRY,
                ActorKind::ShrineSpirit => dialogue_nodes::SHRINE_SPIRIT_ENTRY,
                _ => continue,
            };
            if let Some(body) = self.bodies.get(*id) {
                let bx = body.x + body.w / 2;
                let by = body.y + body.h / 2;
                if (hx - bx).abs() <= 24 * SUBPX_PER_PX && (hy - by).abs() <= 24 * SUBPX_PER_PX {
                    return Some(entry);
                }
            }
        }
        None
    }

    fn rebuild_choice_menu(&mut self) -> Result<(), QuestSimError> {
        let avail = self
            .dialogue
            .available_choices(&self.assets.dialogue_graph, &self.quest)?;
        let node_id = match self.dialogue.active_node() {
            Some(id) => id,
            None => {
                self.choice_menu = None;
                self.choice_raw_len = 0;
                return Ok(());
            }
        };
        let node = self.assets.dialogue_graph.node(node_id)?;
        let style = MenuStyle {
            row_height: 10,
            bg_color_rgba: 0x10_14_20_E8,
            highlight_color_rgba: 0x38_64_B0_FF,
            text_color_rgba: 0xD8_E0_F0_FF,
            selected_text_color_rgba: 0xFF_E8_70_FF,
            font_sheet_id: FONT_SHEET_ID,
            glyph_w: 8,
            glyph_h: 8,
            base_glyph_index: 0,
            palette_bank: 0,
        };
        let mut menu = MenuList::new(3, true, style)?;
        self.choice_raw_len = 0;
        for &raw_idx in avail.as_slice() {
            let choice = &node.active_choices()[raw_idx as usize];
            menu.add_item(choice.label.as_bytes())?;
            if self.choice_raw_len < self.choice_raw_indices.len() {
                self.choice_raw_indices[self.choice_raw_len] = raw_idx;
                self.choice_raw_len += 1;
            }
        }
        self.choice_menu = Some(menu);
        Ok(())
    }

    fn hero_center_subpx(&self) -> (i32, i32) {
        if let Some(b) = self.bodies.get(self.hero_id) {
            (b.x + b.w / 2, b.y + b.h / 2)
        } else {
            (0, 0)
        }
    }

    fn emit_burst_at_hero(
        &mut self,
        start_rgba: u32,
        end_rgba: u32,
        count: u16,
    ) -> Result<(), QuestSimError> {
        let (hx, hy) = self.hero_center_subpx();
        let spec = EmitterSpec {
            origin_x_q8: hx,
            origin_y_q8: hy,
            count,
            speed_min_q8: 64,
            speed_max_q8: 192,
            gravity_y_q8: 8,
            drag_shift: 3,
            ttl_min: 8,
            ttl_max: 18,
            size_px: 2,
            color_start_rgba: start_rgba,
            color_end_rgba: end_rgba,
            kind: 2,
            spread_mask: 0xFF,
        };
        let _ = self
            .particles
            .emit_burst(&spec, self.seed ^ self.sim_tick)?;
        Ok(())
    }

    /// Computes a deterministic camera top-left origin in pixels.
    pub fn camera_origin_px(&self) -> (i32, i32) {
        let (cx, cy) = self.camera.center_subpx();
        let max_x = ((REGION_COLS as i32) * (TILE_PX as i32)).saturating_sub(VIEW_W as i32);
        let max_y = ((REGION_ROWS as i32) * (TILE_PX as i32)).saturating_sub(VIEW_H as i32);
        (
            ((cx >> 8) - (VIEW_W as i32) / 2).clamp(0, max_x.max(0)),
            ((cy >> 8) - (VIEW_H as i32) / 2).clamp(0, max_y.max(0)),
        )
    }

    /// Computes a deterministic A* path on `nav_grid` between two tile coordinates.
    pub fn find_tile_path(
        &mut self,
        start: (u16, u16),
        goal: (u16, u16),
        out_path: &mut [NavCoord],
    ) -> Result<NavOutcome, QuestSimError> {
        let outcome = self.nav_grid.find_path_into(
            NavCoord::new(start.0, start.1),
            NavCoord::new(goal.0, goal.1),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut self.nav_scratch,
            out_path,
        )?;
        Ok(outcome)
    }

    /// Emits all world tiles, visibility/lighting overlays, entities, particles,
    /// and `ui2d-hud-layout` HUD/dialogue widgets into `list` and finalizes a `GRL1` frame.
    pub fn emit_render_list<'a>(
        &self,
        list: &'a mut RenderList,
    ) -> Result<FinalizedFrame<'a>, QuestSimError> {
        list.begin_frame(self.sim_tick, VIEW_W, VIEW_H)?;
        list.submit_clear(-20, 0, 0x0E_12_18_FF)?;

        let (cam_x, cam_y) = self.camera_origin_px();
        let layout = self.assets.region(self.region_id)?;
        let gate_open = self.quest.flag(quest_flags::FLAG_VILLAGE_GATE_OPEN)?;

        // 1. Tile spans (world layer -10)
        for row in 0..REGION_ROWS {
            let sy = (row as i32) * (TILE_PX as i32) - cam_y;
            if sy + (TILE_PX as i32) <= 0 || sy >= (VIEW_H as i32) {
                continue;
            }
            for col in 0..REGION_COLS {
                let sx = (col as i32) * (TILE_PX as i32) - cam_x;
                if sx + (TILE_PX as i32) <= 0 || sx >= (VIEW_W as i32) {
                    continue;
                }
                let mut tid =
                    layout.tiles[(row as usize) * (REGION_COLS as usize) + (col as usize)];
                if tid == tile_id::GATE && gate_open {
                    tid = tile_id::STONE_FLOOR;
                }
                let vis = self
                    .visibility
                    .visibility(col as i32, row as i32)
                    .unwrap_or(VisibilityState::Unexplored);
                let light = self
                    .visibility
                    .light_level(col as i32, row as i32)
                    .unwrap_or(0);

                if vis == VisibilityState::Unexplored {
                    list.fill_rect(
                        -10,
                        0,
                        IntRect::new(sx, sy, TILE_PX as u16, TILE_PX as u16),
                        0x08_0A_0E_FF,
                    )?;
                    continue;
                }

                list.submit(
                    -10,
                    0,
                    DrawCommand::TileSpan {
                        tileset_id: 0,
                        palette_bank: self.region_id - 1,
                        dst_x: sx,
                        dst_y: sy,
                        tile_index: tid,
                        width: TILE_PX as u16,
                        height: TILE_PX as u16,
                        flip_flags: 0,
                    },
                )?;

                if vis == VisibilityState::Explored || light < 120 {
                    let alpha = if vis == VisibilityState::Explored {
                        0x98
                    } else {
                        ((120u16.saturating_sub(light as u16)) / 2) as u8
                    };
                    list.fill_rect(
                        -8,
                        0,
                        IntRect::new(sx, sy, TILE_PX as u16, TILE_PX as u16),
                        u32::from_be_bytes([0x08, 0x0A, 0x10, alpha]),
                    )?;
                }
            }
        }

        // 2. Torches
        for &(tx, ty) in layout.torches.iter().take(layout.torch_count) {
            let sx = (tx as i32) * (TILE_PX as i32) - cam_x;
            let sy = (ty as i32) * (TILE_PX as i32) - cam_y;
            let frame = if (self.sim_tick / 10).is_multiple_of(2) {
                sprite_id::TORCH0
            } else {
                sprite_id::TORCH1
            };
            list.submit(
                0,
                sy,
                DrawCommand::Sprite {
                    sheet_id: ENTITY_SHEET_ID,
                    frame_index: frame,
                    dst_x: sx,
                    dst_y: sy,
                    width: 16,
                    height: 16,
                    flip_flags: 0,
                    palette_bank: 0,
                    tint_rgba: 0xFF_FF_FF_FF,
                },
            )?;
        }

        // 3. Entities
        for (id, actor) in self.actors.iter() {
            if !actor.alive {
                continue;
            }
            let Some(body) = self.bodies.get(*id) else {
                continue;
            };
            let sx = (body.x >> 8) - 3 - cam_x;
            let sy = (body.y >> 8) - 3 - cam_y;
            let frame = match actor.kind {
                ActorKind::Hero => {
                    if self.slash_fx_ticks > 0 {
                        sprite_id::HERO_SLASH
                    } else if body.vx != 0 || body.vy != 0 {
                        if (self.sim_tick / 6).is_multiple_of(2) {
                            sprite_id::HERO_WALK0
                        } else {
                            sprite_id::HERO_WALK1
                        }
                    } else {
                        sprite_id::HERO_IDLE0
                    }
                }
                ActorKind::Elder => sprite_id::NPC_ELDER,
                ActorKind::Blacksmith => sprite_id::NPC_BLACKSMITH,
                ActorKind::Gatekeeper => sprite_id::NPC_GATEKEEPER,
                ActorKind::ShrineSpirit => sprite_id::NPC_SHRINE_SPIRIT,
                ActorKind::RuinWisp => sprite_id::ENEMY_WISP,
                ActorKind::RuinGuardian => sprite_id::ENEMY_GUARDIAN,
                ActorKind::RelicShard => sprite_id::RELIC_SHARD,
            };
            list.submit(
                10,
                sy,
                DrawCommand::Sprite {
                    sheet_id: ENTITY_SHEET_ID,
                    frame_index: frame,
                    dst_x: sx,
                    dst_y: sy,
                    width: 16,
                    height: 16,
                    flip_flags: 0,
                    palette_bank: 0,
                    tint_rgba: 0xFF_FF_FF_FF,
                },
            )?;
        }

        // 4. Particles (particles2d-pool)
        let mut snaps = [ParticleSnapshot::default(); 64];
        let count = self.particles.snapshot_particles(&mut snaps);
        for snap in &snaps[..count] {
            let px = (snap.pos_x_q8 >> 8) - cam_x;
            let py = (snap.pos_y_q8 >> 8) - cam_y;
            if px >= 0 && py >= 0 && px < (VIEW_W as i32) && py < (VIEW_H as i32) {
                list.fill_rect(
                    20,
                    0,
                    IntRect::new(px, py, snap.size_px as u16, snap.size_px as u16),
                    snap.color_rgba,
                )?;
            }
        }

        // 5. HUD & Dialogue UI (ui2d-hud-layout)
        self.emit_hud_layout(list)?;

        Ok(list.finalize()?)
    }

    fn emit_hud_layout(&self, list: &mut RenderList) -> Result<(), QuestSimError> {
        let mut hud = HudLayout::new(VIEW_W, VIEW_H, 16)?;
        let hero_hp = self
            .actors
            .get(self.hero_id)
            .map(|a| a.hp.max(0) as u32)
            .unwrap_or(0);
        let hero_max = self
            .actors
            .get(self.hero_id)
            .map(|a| a.max_hp.max(1) as u32)
            .unwrap_or(100);

        hud.push_widget(HudWidget::Panel(
            LayoutBox::new(Anchor::TopLeft, 4, 4, 128, 30, 2, 30),
            Panel::new(0x10_14_20_CC, Some(0x60_70_90_FF), false),
        ))?;

        hud.push_widget(HudWidget::MeterBar(
            LayoutBox::new(Anchor::TopLeft, 8, 8, 60, 6, 1, 31),
            MeterBar::new(
                hero_hp,
                hero_max,
                0x30_14_18_FF,
                0xD8_38_48_FF,
                Some(0x10_10_14_FF),
                5,
            )?,
        ))?;

        hud.push_widget(HudWidget::MeterBar(
            LayoutBox::new(Anchor::TopLeft, 8, 16, 60, 6, 1, 31),
            MeterBar::new(
                self.mana,
                100,
                0x14_1C_34_FF,
                0x38_90_E8_FF,
                Some(0x10_10_14_FF),
                5,
            )?,
        ))?;

        let shards = self
            .quest
            .counter(quest_counters::COUNTER_SHARDS)
            .unwrap_or(0);
        let quest_str = format!("R{} S:{}/2", self.region_id, shards);
        hud.push_widget(HudWidget::BitmapText(
            LayoutBox::new(Anchor::TopLeft, 72, 8, 56, 10, 0, 32),
            BitmapText::new(
                quest_str.as_bytes(),
                FONT_SHEET_ID,
                8,
                8,
                0,
                0,
                0xFF_E8_70_FF,
            )?,
        ))?;

        if let Some(node_id) = self.dialogue.active_node() {
            let node = self.assets.dialogue_graph.node(node_id)?;
            hud.push_widget(HudWidget::Panel(
                LayoutBox::new(Anchor::BottomCenter, 0, -4, 304, 62, 4, 40),
                Panel::new(0x10_14_22_EE, Some(0x90_A8_D8_FF), false),
            ))?;
            hud.push_widget(HudWidget::BitmapText(
                LayoutBox::new(Anchor::BottomCenter, 0, -54, 292, 10, 0, 41),
                BitmapText::new(
                    node.speaker.as_bytes(),
                    FONT_SHEET_ID,
                    8,
                    8,
                    0,
                    0,
                    0xFF_D8_60_FF,
                )?,
            ))?;
            let line_slice = &node.line.as_bytes()[..node.line.len().min(36)];
            hud.push_widget(HudWidget::BitmapText(
                LayoutBox::new(Anchor::BottomCenter, 0, -44, 292, 10, 0, 41),
                BitmapText::new(line_slice, FONT_SHEET_ID, 8, 8, 0, 0, 0xF0_F4_FF_FF)?,
            ))?;
            if let Some(menu) = &self.choice_menu {
                hud.push_widget(HudWidget::MenuList(
                    LayoutBox::new(Anchor::BottomCenter, 0, -6, 292, 34, 2, 42),
                    menu.clone(),
                ))?;
            }
        }

        hud.emit_to_render_list(list)?;
        Ok(())
    }

    /// Computes a canonical SHA-256 digest of the deterministic quest simulation state.
    pub fn state_digest(&self) -> [u8; 32] {
        let mut h = Sha256Hasher::new();
        h.update(b"QST1-STATE-DIGEST");
        h.update(&[self.region_id]);
        h.update(&self.sim_tick.to_le_bytes());
        h.update(&self.mana.to_le_bytes());
        h.update(&self.quest.state_digest());
        if let Some(b) = self.bodies.get(self.hero_id) {
            h.update(&b.x.to_le_bytes());
            h.update(&b.y.to_le_bytes());
            h.update(&b.vx.to_le_bytes());
            h.update(&b.vy.to_le_bytes());
        }
        for (_id, actor) in self.actors.iter() {
            h.update(&[u8::from(actor.alive)]);
            h.update(&actor.hp.to_le_bytes());
        }
        h.digest()
    }

    /// Serializes the deterministic simulation state into a canonical `QST1` snapshot.
    pub fn save_state(&self, out: &mut Vec<u8>) -> Result<(), QuestSimError> {
        out.clear();
        out.extend_from_slice(&QST1_MAGIC);
        out.push(self.region_id);
        out.extend_from_slice(&self.sim_tick.to_le_bytes());
        out.extend_from_slice(&self.mana.to_le_bytes());
        out.extend_from_slice(&self.slash_cooldown.to_le_bytes());
        out.extend_from_slice(&self.slash_fx_ticks.to_le_bytes());
        out.extend_from_slice(&self.prev_buttons.to_le_bytes());
        let (hx, hy, hvx, hvy) = self
            .bodies
            .get(self.hero_id)
            .map(|b| (b.x, b.y, b.vx, b.vy))
            .unwrap_or((0, 0, 0, 0));
        out.extend_from_slice(&hx.to_le_bytes());
        out.extend_from_slice(&hy.to_le_bytes());
        out.extend_from_slice(&hvx.to_le_bytes());
        out.extend_from_slice(&hvy.to_le_bytes());
        let actor_count = self.actors.len().min(255) as u8;
        out.push(actor_count);
        for (_id, actor) in self.actors.iter().take(actor_count as usize) {
            out.push(u8::from(actor.alive));
            out.extend_from_slice(&actor.hp.to_le_bytes());
        }
        // Save quest flags & counters via GDQ1
        let gdq_len = dialogue_quest_vm::wire_len(&self.assets.dialogue_graph);
        let mut gdq_buf = vec![0u8; gdq_len];
        let written =
            dialogue_quest_vm::encode(&self.assets.dialogue_graph, &self.quest, &mut gdq_buf)?;
        out.extend_from_slice(&(written as u32).to_le_bytes());
        out.extend_from_slice(&gdq_buf[..written]);
        if out.len() > MAX_SIM_STATE_BYTES {
            return Err(QuestSimError::InvalidSnapshot(
                "snapshot exceeds MAX_SIM_STATE_BYTES",
            ));
        }
        Ok(())
    }

    /// Restores simulation state from a canonical `QST1` snapshot.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), QuestSimError> {
        if bytes.len() < 44 || bytes[0..4] != QST1_MAGIC {
            return Err(QuestSimError::InvalidSnapshot("bad QST1 header"));
        }
        let region_id = bytes[4];
        let sim_tick = u64::from_le_bytes(
            bytes[5..13]
                .try_into()
                .map_err(|_| QuestSimError::InvalidSnapshot("bad tick"))?,
        );
        let mana = u32::from_le_bytes(
            bytes[13..17]
                .try_into()
                .map_err(|_| QuestSimError::InvalidSnapshot("bad mana"))?,
        );
        let slash_cooldown = u16::from_le_bytes([bytes[17], bytes[18]]);
        let slash_fx_ticks = u16::from_le_bytes([bytes[19], bytes[20]]);
        let prev_buttons = u16::from_le_bytes([bytes[21], bytes[22]]);
        let hx = i32::from_le_bytes([bytes[23], bytes[24], bytes[25], bytes[26]]);
        let hy = i32::from_le_bytes([bytes[27], bytes[28], bytes[29], bytes[30]]);
        let hvx = i32::from_le_bytes([bytes[31], bytes[32], bytes[33], bytes[34]]);
        let hvy = i32::from_le_bytes([bytes[35], bytes[36], bytes[37], bytes[38]]);
        let actor_count = bytes[39] as usize;
        let actors_end = 40 + actor_count * 5;
        if bytes.len() < actors_end + 4 {
            return Err(QuestSimError::InvalidSnapshot("truncated actor payload"));
        }
        let gdq_len = u32::from_le_bytes([
            bytes[actors_end],
            bytes[actors_end + 1],
            bytes[actors_end + 2],
            bytes[actors_end + 3],
        ]) as usize;
        let expected_len = actors_end
            .checked_add(4)
            .and_then(|v| v.checked_add(gdq_len))
            .ok_or(QuestSimError::InvalidSnapshot("QST1 length overflow"))?;
        if bytes.len() != expected_len {
            return Err(QuestSimError::InvalidSnapshot("truncated GDQ1 payload"));
        }
        let _ = self.assets.region(region_id)?;
        let mut tmp_graph = dialogue_quest_vm::DialogueGraph::new();
        let mut tmp_quest = QuestState::new();
        dialogue_quest_vm::decode(&bytes[actors_end + 4..], &mut tmp_graph, &mut tmp_quest)?;

        self.quest = tmp_quest;
        self.load_region(region_id)?;
        self.sim_tick = sim_tick;
        self.mana = mana;
        self.slash_cooldown = slash_cooldown;
        self.slash_fx_ticks = slash_fx_ticks;
        self.prev_buttons = prev_buttons;
        if let Some(hero_body) = self.bodies.get_mut(self.hero_id) {
            hero_body.x = hx;
            hero_body.y = hy;
            hero_body.vx = hvx;
            hero_body.vy = hvy;
        }
        let ids: Vec<EntityId> = self.actors.iter().map(|(id, _)| *id).collect();
        for (idx, id) in ids.into_iter().enumerate().take(actor_count) {
            let off = 40 + idx * 5;
            if let Some(actor) = self.actors.get_mut(id) {
                actor.alive = bytes[off] != 0;
                actor.hp = i32::from_le_bytes([
                    bytes[off + 1],
                    bytes[off + 2],
                    bytes[off + 3],
                    bytes[off + 4],
                ]);
            }
        }
        self.camera.snap_to_target(hx, hy);
        let layout = self.assets.region(region_id)?.clone();
        self.recompute_visibility_and_lighting(&layout)?;
        Ok(())
    }
}

fn build_anim_bank() -> Result<AnimBank, QuestSimError> {
    let mut bank = AnimBank::new();
    let frames = [
        AnimFrame::new(0, 8, 0, 0, false, false, 0, AnimBox::default())?,
        AnimFrame::new(1, 8, 0, 0, false, false, 0, AnimBox::default())?,
    ];
    let _ = bank.add_clip(LoopMode::Loop, &frames)?;
    Ok(bank)
}
