//! # `play-quest2d` — Deterministic 2D Adventure Quest RPG
//!
//! Sixth playable 2D game built strictly by composing the validated 2D engine
//! bricks with zero floating-point simulation math, `#![forbid(unsafe_code)]`,
//! and `#![deny(missing_docs)]`:
//!
//! - [`dialogue_quest_vm`] (`ITEM-41`): `GDQ1` branching NPC conversations
//!   (`Elder`, `Blacksmith`, `Gatekeeper`, `Shrine Spirit`) and `QuestState`.
//! - [`ui2d_hud_layout`] (`ITEM-40`): `HudLayout` rendering anchored HP/Mana
//!   `MeterBar`s, quest counter `BitmapText`, and interactive `Panel` +
//!   `MenuList` dialogue choice box directly into `RenderList`.
//! - [`lighting2d_visibility`] (`ITEM-36`): real-time symmetric shadowcasting
//!   FOV/fog-of-war and multi-source torchlight.
//! - [`particles2d_pool`] (`ITEM-38`): `Q24.8` fixed-point particle bursts for
//!   torch embers, slash sparks, shard pickups, and victory celebrations.
//! - [`game_asset_pack`] (`GAP1`), [`game_render_list`] (`GRL1`),
//!   [`game_grid_nav`], [`game_entity_handles`], [`physics2d_kinematic`],
//!   [`camera2d_viewport`], [`game_anim_tick`], [`game_replay_checkpoint`]
//!   (`GRC1`), [`arcade_sfx`], [`audio_mixer_realtime`], [`pcm_audio`],
//!   [`game_clock`], [`game_input_frame`], [`window_core`],
//!   [`window_cadence_input`], and [`paint_vm_ascii`].

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod assets;
pub mod cli;
pub mod demo;
pub mod host;
pub mod render;
pub mod sim;

pub use assets::{
    asset_paths, build_quest_dialogue_pack, dialogue_nodes, quest_counters, quest_flags, sprite_id,
    tile_id, verify_asset_pack_security, verify_quest_pack_security, QuestAssetError, RegionLayout,
    VerifiedAssets, ENTITY_SHEET_ID, FONT_GLYPH_BYTES, FONT_GLYPH_COUNT, FONT_SHEET_ID,
    REGION_COLS, REGION_COUNT, REGION_ROWS,
};
pub use cli::{
    help_text, parse_cli_args_os, sanitize_echo, version_text, write_locked_safe,
    write_stderr_safe, write_stdout_safe, CliAction, CliError, Config, InputSource, Mode,
    DEFAULT_FRAMES, DEFAULT_SEED, MAX_ARGS, MAX_ARG_BYTES, MAX_ASCII_EVERY, MAX_FRAMES,
};
pub use demo::{
    decide_demo_input, parse_script, InputScript, ScriptError, MAX_SCRIPT_BYTES, MAX_SCRIPT_STEPS,
    MAX_STEP_FRAMES,
};
pub use host::{
    key_to_scancode, read_line_bounded, run_cli_stdio, run_session, run_with_window_backend,
    window_title, HostError, QuestSession, RunSummary, GAME_ID_QUEST2D, MAX_EVENTS_PER_FRAME,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES, MAX_TICKS_PER_FRAME,
};
pub use render::{
    fnv1a_bytes, fnv1a_mix_pcm16, render_world_ascii, AudioPipeline, HostRasterizer, RenderError,
};
pub use sim::{
    ActorData, ActorKind, QuestSimError, QuestWorld, ACTOR_H, ACTOR_W, BTN_DOWN, BTN_INTERACT,
    BTN_LEFT, BTN_QUIT, BTN_RIGHT, BTN_SLASH, BTN_UP, MAX_ENTITIES, MAX_QUEST_PARTICLES,
    MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS, MAX_SIM_STATE_BYTES, SFX_DIALOGUE, SFX_HIT,
    SFX_SHARD, SFX_SLASH, SFX_VICTORY, SIM_BUTTON_MASK, VIEW_H, VIEW_W,
};
