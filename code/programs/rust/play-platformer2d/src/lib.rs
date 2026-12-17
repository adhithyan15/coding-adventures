//! # `play-platformer2d` — Deterministic 2D Precision Platformer (`ITEM-31a`)
//!
//! The first playable game built entirely by **composing** the validated 2D
//! engine bricks — no physics, camera, animation, entity storage, tile
//! rendering, sprite, palette, audio, clock, or window code is re-implemented
//! here:
//!
//! | Concern                        | Brick                                   |
//! |--------------------------------|-----------------------------------------|
//! | swept-AABB movement, gravity, coyote time, jump buffer, variable jump, one-way planks, hazards | `physics2d-kinematic` |
//! | pixel-snapped follow camera, deadzone, lookahead, bounds clamp, trauma shake, parallax | `camera2d-viewport` |
//! | player idle/run/jump/fall/hurt/win state machine, coin/spring/flag/beetle/pop clips | `game-anim-tick` |
//! | ABA-safe generational handles + dense storage for every entity | `game-entity-handles` |
//! | 4 bpp tileset, palette banks, parallax tile layers | `palette-indexed`, `tilemap2d` |
//! | 128-slot sprite OAM, priority order, h-flip texel lookup | `sprite-oam` |
//! | RGBA8 framebuffer | `pixel-container` |
//! | jump / coin / spring / checkpoint / hurt / clear SFX | `arcade-sfx` |
//! | fixed 60 Hz accumulator, edge-detected input frames | `game-clock`, `game-input-frame` |
//! | native window, cadence pacing, keyboard normalization | `window-core`, `window-cadence-input`, `window-win32` / `window-appkit` |
//!
//! ## Modules
//!
//! * [`art`] — glyph pixel art, tileset packing, palette banks.
//! * [`stages`] — three handcrafted ASCII stages, validated and lowered.
//! * [`script`] — bounded replayable input-script language.
//! * [`game`] — the pure integer simulation (zero floating point).
//! * [`demo`] — deterministic attract-mode autopilot.
//! * [`render`] — tilemap + OAM compositor and ASCII renderer.
//! * [`cli`] / [`host`] — hardened CLI and headless / ASCII / window sessions.
//!
//! ## Security & hygiene
//!
//! `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero third-party
//! crates, no `unwrap`/`expect`/`panic!` in library code paths, every loop and
//! buffer bounded (`MAX_FRAMES`, `MAX_ENTITIES`, `MAX_SCRIPT_BYTES`,
//! `MAX_EVENTS_PER_FRAME`, fixed 320x180 viewport).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod art;
pub mod cli;
pub mod demo;
pub mod game;
pub mod host;
pub mod render;
pub mod script;
pub mod stages;

pub use cli::{
    help_text, parse_cli_args_os, sanitize_echo, version_text, CliAction, CliError, Config,
    InputSource, Mode, DEFAULT_FRAMES, DEFAULT_SEED, MAX_ARGS, MAX_ARG_BYTES, MAX_ASCII_EVERY,
    MAX_FRAMES,
};
pub use demo::autopilot_buttons;
pub use game::{
    EntityKind, Game, GameError, PlayerIntent, PlayerState, TickEvents, MAX_ENTITIES, VIEW_H,
    VIEW_W,
};
pub use host::{
    key_to_scancode, read_line_bounded, run_cli_stdio, run_session, run_with_window_backend,
    window_title, HostError, RunSummary, Session, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES,
    MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES, MAX_TICKS_PER_FRAME,
};
pub use render::{render_ascii, RenderError, Renderer};
pub use script::{parse_script, InputScript, ScriptError, MAX_SCRIPT_BYTES, MAX_SCRIPT_STEPS};
pub use stages::{load_stage, parse_stage, StageData, StageError, STAGE_COUNT};
