//! # `play-duel2d` — Deterministic 2D Platform Arena Duel Fighter (`ITEM-37`)
//!
//! Fourth playable 2D game built strictly by composing the validated 2D engine
//! bricks with zero floating-point simulation math, `#![forbid(unsafe_code)]`,
//! and `#![deny(missing_docs)]`:
//!
//! - [`game_asset_pack`] (`GBL-055`): `GAP1` content-addressed asset pack for all
//!   stages, 4bpp tilesets, sprite sheets, palettes, and fighter tuning.
//! - [`game_rollback_net`] (`GBL-052`): dual-peer `RollbackSession` + `GRB1`
//!   `SyncChecksum` convergence over deterministic delay/jitter channels.
//! - [`game_render_list`] (`GBL-057`): pure-integer `DrawCommand` emission into
//!   `RenderList` -> `FinalizedFrame` (`GRL1`), consumed exclusively by the
//!   decoupled `320x180` `HostRasterizer`.
//! - [`physics2d_kinematic`], [`camera2d_viewport`], [`game_anim_tick`],
//!   [`game_entity_handles`], [`game_replay_checkpoint`], [`tilemap2d`],
//!   [`sprite_oam`], [`palette_indexed`], [`pixel_container`], [`arcade_sfx`],
//!   [`audio_mixer_realtime`], [`pcm_audio`], [`game_clock`],
//!   [`game_input_frame`], [`window_core`], [`window_cadence_input`], and
//!   [`paint_vm_ascii`].

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod assets;
pub mod cli;
pub mod demo;
pub mod host;
pub mod render;
pub mod rollback;
pub mod sim;

pub use assets::{
    asset_paths, sprite_id, tile_id, verify_asset_pack_security, DuelAssetError, FighterConfig,
    StageLayout, VerifiedAssets, STAGE_COLS, STAGE_COUNT, STAGE_ROWS,
};
pub use cli::{
    help_text, parse_cli_args_os, sanitize_echo, version_text, write_locked_safe,
    write_stderr_safe, write_stdout_safe, CliAction, CliError, Config, InputSource, Mode,
    DEFAULT_FRAMES, DEFAULT_SEED, MAX_ARGS, MAX_ARG_BYTES, MAX_ASCII_EVERY, MAX_FRAMES,
};
pub use demo::{
    decide_ai_input, parse_script, InputScript, ScriptError, MAX_SCRIPT_BYTES, MAX_SCRIPT_STEPS,
    MAX_STEP_FRAMES,
};
pub use host::{
    key_to_scancode, read_line_bounded, run_cli_stdio, run_session, run_with_window_backend,
    window_title, DuelSession, HostError, RunSummary, GAME_ID_DUEL2D, MAX_EVENTS_PER_FRAME,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES, MAX_TICKS_PER_FRAME,
};
pub use render::{
    fnv1a_bytes, fnv1a_mix_pcm16, render_world_ascii, AudioPipeline, HostRasterizer, RenderError,
};
pub use rollback::{
    run_demo_rollback, run_dual_peer_rollback, RollbackHarnessError, RollbackReport,
    DUEL_ROLLBACK_WINDOW, MAX_SIM_LATENCY,
};
pub use sim::{
    DuelSimError, DuelWorld, EntityData, EntityKind, Fighter, FighterAnimState, MatchStats,
    PowerUpKind, BTN_BOLT, BTN_DOWN, BTN_JUMP, BTN_LEFT, BTN_MELEE, BTN_PARRY, BTN_QUIT, BTN_RIGHT,
    FIGHTER_H, FIGHTER_W, MAX_ENTITIES, MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS,
    MAX_SIM_STATE_BYTES, SIM_BUTTON_MASK, VIEW_H, VIEW_W,
};
