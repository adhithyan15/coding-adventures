//! # Playable 2D Top-Down Wave Arena Shoot-'Em-Up (`play-arena2d`, `ITEM-35`)
//!
//! Deterministic, hostile-input-hardened 2D top-down wave arena shoot-'em-up
//! composing **all seven** merged Phase 3 2D engine bricks:
//!
//! 1. `game-render-list` (`GBL-057`) — simulation emits pure-integer `DrawCommand`s
//!    into `RenderList`, finalizes `FinalizedFrame` (SHA-256 `render_hash` + `GRL1`
//!    wire codec), and a strictly decoupled host rasterizer executes `FinalizedFrame`
//! 2. `game-entity-handles` — ABA-safe generational `EntityAllocator`, `SparseSet`, `TickScheduler`
//! 3. `game-grid-nav` — weighted A* kiting & Dijkstra pursuit around arena pillars
//! 4. `physics2d-kinematic` — zero-gravity fixed-point swept-AABB wall sliding & hazards
//! 5. `camera2d-viewport` — pixel-snapped tracking, deadzone, aim lookahead, bounds clamp, trauma shake
//! 6. `game-anim-tick` — deterministic sprite animation state machines & event cues
//! 7. `game-replay-checkpoint` — live `GRC1` replay recording/verification & SHA-256 Rewind
//!
//! Layered over `tilemap2d`, `palette-indexed`, `sprite-oam`, `pixel-container`
//! (`320x180`), `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `game-clock`,
//! `game-input-frame`, `window-core`, `window-cadence-input`, and `paint-vm-ascii`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod arenas;
pub mod cli;
pub mod host;
pub mod render;
pub mod sim;

pub use arenas::{
    load_wave_layout, sync_collider_from_cells, sync_nav_from_cells, wave_name, ArenaLayout,
    ArenaSpawn, CellKind, SpawnKind, ARENA_CELLS, ARENA_COLS, ARENA_ROWS, COST_COOLANT, COST_FLOOR,
    COST_HAZARD, COST_WALL, TILE_PX, TILE_SUBPX,
};
pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, sanitize_diagnostic, version_text,
    write_locked_safe, write_stderr_safe, write_stdout_safe, ArenaConfig, BoundedReadError,
    CliAction, CliError, PresentationMode, RunMode, DEFAULT_DEMO_FRAMES, DEFAULT_REFRESH_HZ,
    DEFAULT_SEED, DEFAULT_WAVE, MAX_DEMO_FRAMES, MAX_DIAGNOSTIC_ECHO_CHARS, MAX_EVENTS_PER_FRAME,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES,
};
pub use host::{
    build_cadence_config, parse_script_command, run_arena_session, run_cli_stdio,
    run_with_window_backend, verify_replay_roundtrip, ArenaHost, ArenaHostError, RunSummary,
    ScriptCommand, CHECKPOINT_RING_SLOTS, GAME_ID_ARENA2D,
};
pub use render::{
    allocate_framebuffer, fnv1a_bytes, fnv1a_mix_pcm16, rasterize_finalized_frame,
    render_world_ascii, verify_render_list_roundtrip, ArenaAssets, AudioPipeline, RenderError,
    AUDIO_RING_CAPACITY, DEFAULT_AUDIO_SAMPLE_RATE_HZ, MAX_AUDIO_FRAME_SAMPLES,
};
pub use sim::{
    active_wave_title, body_center_tile, trigger_rewind_sfx, ArenaAnimBank, ArenaSimError,
    ArenaWorld, EntityAnim, EntityKind, FighterStats, GameStatus, PickupData, ProjectileData,
    SparkData, TelegraphData, AXIS_AIM_X, AXIS_AIM_Y, BTN_AIM_VECTOR, BTN_DASH, BTN_DOWN, BTN_FIRE,
    BTN_LEFT, BTN_QUIT, BTN_REWIND, BTN_RIGHT, BTN_UP, CHECKPOINT_INTERVAL_TICKS,
    LAYER_BG_PARALLAX, LAYER_CLEAR, LAYER_ENTITIES, LAYER_FLOOR_TILES, LAYER_HUD, LAYER_TELEGRAPHS,
    MAX_ARENA_CHECKPOINT_BYTES, MAX_NAV_EXPANSIONS, MAX_RENDER_LIST_CLIP_DEPTH,
    MAX_RENDER_LIST_COMMANDS, MAX_WORLD_ENTITIES, VIEWPORT_HEIGHT_PX, VIEWPORT_WIDTH_PX,
};
