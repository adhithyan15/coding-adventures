//! # Playable 2D Stealth Dungeon Heist (`play-stealth2d`, `ITEM-39`)
//!
//! Deterministic, hostile-input-hardened **2D Stealth Dungeon Heist** composing
//! all validated Phase 3/4 2D engine bricks in pure integer / `Q24.8` fixed-point
//! simulation:
//!
//! 1. `lighting2d-visibility` — real-time symmetric shadowcasting player FOV
//!    (`VisibilityState::{Unexplored, Explored, Visible}` fog-of-war), guard LOS
//!    vision cones, smoke-bomb `CellOpacity::Opaque` occlusion, and multi-source
//!    flickering torchlight (`compute_lighting`)
//! 2. `particles2d-pool` — pre-allocated `ParticlePool` emitting deterministic
//!    torch embers, smoke-bomb puffs, dash puffs, loot sparkles, and alert sparks
//!    rendered as `DrawCommand::FillRect` into `RenderList`
//! 3. `game-asset-pack` (`GAP1`) — 3 handcrafted heist stages, `Bpp4` tileset/sprites,
//!    and palettes packed into `GAP1` and loaded exclusively via verified
//!    `decode()` + `get_by_path()`
//! 4. `game-render-list` (`GRL1`) — simulation emits pure-integer `DrawCommand`s
//!    into `RenderList` -> `FinalizedFrame` (SHA-256 `render_hash`) passed
//!    exclusively to the decoupled `320x180` host rasterizer
//! 5. `game-grid-nav` — guard patrol routes, alert investigation A*, and `--demo`
//!    weighted A* stealth autopilot
//! 6. `game-entity-handles`, `physics2d-kinematic`, `camera2d-viewport`,
//!    `game-anim-tick`, and `game-replay-checkpoint` (`GRC1` + SHA-256 Rewind)

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod host;
pub mod render;
pub mod sim;
pub mod stages;

pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, sanitize_diagnostic, version_text,
    write_locked_safe, write_stderr_safe, write_stdout_safe, BoundedReadError, CliAction, CliError,
    PresentationMode, RunMode, StealthConfig, DEFAULT_DEMO_FRAMES, DEFAULT_REFRESH_HZ,
    DEFAULT_SEED, DEFAULT_STAGE, MAX_DEMO_FRAMES, MAX_DIAGNOSTIC_ECHO_CHARS, MAX_EVENTS_PER_FRAME,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES,
};
pub use host::{
    build_cadence_config, parse_script_command, run_cli_stdio, run_stealth_session,
    run_with_window_backend, verify_gap1_assets, verify_replay_roundtrip, RunSummary,
    ScriptCommand, StealthHost, StealthHostError, CHECKPOINT_RING_SLOTS, GAME_ID_STEALTH2D,
};
pub use render::{
    allocate_framebuffer, fnv1a_bytes, fnv1a_mix_pcm16, rasterize_finalized_frame,
    render_world_ascii, verify_render_list_roundtrip, AudioPipeline, RenderError, StealthAssets,
    AUDIO_RING_CAPACITY, DEFAULT_AUDIO_SAMPLE_RATE_HZ, MAX_AUDIO_FRAME_SAMPLES,
};
pub use sim::{
    active_stage_title, body_center_tile, trigger_rewind_sfx, EntityAnim, EntityKind, GameStatus,
    GuardAlertState, GuardData, PickupData, SmokeCloud, StealthAnimBank, StealthSimError,
    StealthWorld, AXIS_AIM_X, AXIS_AIM_Y, BTN_AIM_VECTOR, BTN_DASH, BTN_DOWN, BTN_LEFT, BTN_QUIT,
    BTN_REWIND, BTN_RIGHT, BTN_SMOKE, BTN_UP, CHECKPOINT_INTERVAL_TICKS, GUARD_FOV_RADIUS,
    LAYER_BG_PARALLAX, LAYER_CLEAR, LAYER_ENTITIES, LAYER_FLOOR_TILES, LAYER_HUD,
    LAYER_LIGHTING_FOG, LAYER_PARTICLES, LAYER_TELEGRAPHS, MAX_NAV_EXPANSIONS,
    MAX_RENDER_LIST_CLIP_DEPTH, MAX_RENDER_LIST_COMMANDS, MAX_SMOKE_CLOUDS,
    MAX_STEALTH_CHECKPOINT_BYTES, MAX_WORLD_ENTITIES, PLAYER_FOV_RADIUS, SENTINEL_FOV_RADIUS,
    STEALTH_PARTICLE_CAPACITY, VIEWPORT_HEIGHT_PX, VIEWPORT_WIDTH_PX,
};
pub use stages::{
    asset_path, build_canonical_gap1_wire, decode_and_verify_gap1_wire, decode_stage_payload,
    load_palette_from_pack, load_stage_from_pack, load_verified_gap1_pack, sprite_tile,
    stage_asset_path, stage_name, sync_collider_from_cells, sync_nav_from_cells,
    sync_visibility_opacities, tile_id, CellKind, SpawnKind, StageAssetError, StageLayout,
    StageSpawn, ALL_ASSET_PATHS, COST_CISTERN, COST_FLOOR, COST_LASER, COST_WALL, NUM_BG_TILES,
    NUM_SPRITE_TILES, STAGE_CELLS, STAGE_COLS, STAGE_ROWS, STEALTH_PACK_MAX_ASSETS,
    STEALTH_PACK_MAX_PAYLOAD, STEALTH_PACK_MAX_WIRE, TILE_PACKED_BYTES, TILE_PX, TILE_SUBPX,
};
