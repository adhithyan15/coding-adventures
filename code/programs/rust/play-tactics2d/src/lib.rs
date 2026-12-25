//! # Playable 2D Top-Down Tactics Dungeon Crawler (`play-tactics2d`, `ITEM-31b`)
//!
//! Deterministic, hostile-input-hardened 2D top-down tactical roguelike dungeon
//! crawler composing all six Phase 3 2D engine bricks:
//!
//! 1. `game-grid-nav` — A* / Dijkstra distance fields with weighted terrain costs
//! 2. `game-entity-handles` — ABA-safe generational `EntityAllocator`, `SparseSet`, `TickScheduler`
//! 3. `physics2d-kinematic` — zero-gravity fixed-point swept-AABB wall sliding & hazards
//! 4. `camera2d-viewport` — pixel-snapped tracking, deadzone, bounds clamp, trauma shake, parallax
//! 5. `game-anim-tick` — deterministic sprite animation state machines & hitbox/SFX events
//! 6. `game-replay-checkpoint` — live `GRC1` replay recording/verification & SHA-256 Rewind
//!
//! Layered over `tilemap2d`, `palette-indexed`, `sprite-oam`, `pixel-container`
//! (`320x180`), `arcade-sfx`, `game-clock`, `game-input-frame`, `window-core`,
//! `window-cadence-input`, and `paint-vm-ascii`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod host;
pub mod levels;
pub mod render;
pub mod sim;

pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, version_text, write_locked_safe,
    write_stderr_safe, write_stdout_safe, BoundedReadError, CliAction, CliError, PresentationMode,
    RunMode, TacticsConfig, DEFAULT_DEMO_FRAMES, DEFAULT_FLOOR, DEFAULT_REFRESH_HZ, DEFAULT_SEED,
    MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS,
    MAX_LINE_DRAIN_BYTES,
};
pub use host::{
    build_cadence_config, parse_script_command, run_cli_stdio, run_tactics_session,
    run_with_window_backend, verify_replay_roundtrip, RunSummary, ScriptCommand, TacticsHost,
    TacticsHostError, CHECKPOINT_RING_SLOTS, GAME_ID_TACTICS2D,
};
pub use levels::{
    floor_name, load_floor_layout, CellKind, FloorLayout, FloorSpawn, SpawnKind, COST_FLOOR,
    COST_MUD, COST_TRAP, COST_WALL, FLOOR_CELLS, FLOOR_COLS, FLOOR_ROWS, TILE_PX, TILE_SUBPX,
};
pub use render::{
    allocate_framebuffer, fnv1a_bytes, fnv1a_mix_pcm16, render_world_ascii,
    render_world_to_framebuffer, AudioPipeline, DungeonAssets, RenderError, AUDIO_RING_CAPACITY,
    DEFAULT_AUDIO_SAMPLE_RATE_HZ, MAX_AUDIO_FRAME_SAMPLES,
};
pub use sim::{
    active_floor_title, body_center_tile, trigger_rewind_sfx, CombatStats, DungeonAnimBank,
    EntityAnim, EntityKind, GameStatus, PickupData, TacticsSimError, TacticsWorld,
    AXIS_CLICK_TILE_X, AXIS_CLICK_TILE_Y, BTN_ATTACK, BTN_CLICK_MOVE, BTN_DOWN, BTN_INTERACT,
    BTN_LEFT, BTN_QUIT, BTN_REWIND, BTN_RIGHT, BTN_UP, CHECKPOINT_INTERVAL_TICKS,
    MAX_NAV_EXPANSIONS, MAX_TACTICS_CHECKPOINT_BYTES, MAX_WORLD_ENTITIES, VIEWPORT_HEIGHT_PX,
    VIEWPORT_WIDTH_PX,
};
