//! # Playable Shell 2: Unified Arcade Host (`play-arcade`, ITEM-20)
//!
//! Deterministic, cross-platform host shell integrating three pure simulation
//! titles (`game-pong`, `game-breakout`, `game-monster-rpg`) across headless,
//! terminal ASCII (`paint-vm-ascii`), software RGBA8 (`pixel-container`), and
//! optional native `window-core` presentation (`window-win32` / `window-appkit`).
//!
//! ## Architecture Pipeline
//!
//! ```text
//!   window_core::WindowEvent / ScriptCommand / Demo AI
//!       │
//!       ▼  InputNormalizer + CadenceScheduler (60 / 120 / 240 Hz, UI11b)
//!   GameInputFrame / ActionFrame ──► [Optional WCIS v1 InputStreamRecorder]
//!       │
//!       ▼  step_{pong,breakout,rpg}_with_clock (game-clock)
//!   Sprites + SfxBank<4>
//!       ├──► paint-batch-tiles (PaintScene) ──► paint-vm-ascii / PixelContainer
//!       └──► render_*_audio_into ──► PcmRingBuffer ──► RealtimeMixerState / PcmAudio
//! ```
//!
//! ## Security & Hygiene Guarantees (`#589`, `#429`)
//!
//! - `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
//! - Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
//!   `print!`, `println!`, or `eprintln!` in `src/*.rs`.
//! - Non-Unicode `argv` safety via `std::env::args_os().skip(1)` returning
//!   [`CliError::InvalidUtf8Argument`] (exit code `2`, zero panics).
//! - Broken-pipe safety via locked `Write` ignoring `ErrorKind::BrokenPipe`.
//! - Bounded line reading (`MAX_INPUT_LINE_BYTES = 4_096`,
//!   `MAX_LINE_DRAIN_BYTES = 1_048_576`), bounded interactive retries
//!   (`MAX_INVALID_ATTEMPTS = 1_024`), bounded frame counts
//!   (`MAX_DEMO_FRAMES = 60_000`), and bounded stream sizes (`MAX_STREAM_BYTES`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod host;
pub mod render;

pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, version_text, write_locked_safe,
    write_stderr_safe, write_stdout_safe, ArcadeConfig, ArcadeTitle, BoundedReadError, CliAction,
    CliError, PresentationMode, RunMode, DEFAULT_DEMO_FRAMES, DEFAULT_REFRESH_HZ, DEFAULT_SEED,
    MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS,
    MAX_LINE_DRAIN_BYTES, MAX_PATH_BYTES,
};
pub use game_input_frame::ActionFrame;
pub use host::{
    build_cadence_config, parse_script_command, read_and_verify_wcis_stream_file,
    run_arcade_session, run_cli_stdio, run_with_window_backend, window_event_to_raw_sample,
    write_report_stdout, write_wcis_stream_file, ActiveGameState, ArcadeError, ArcadeHost,
    RunSummary, ScriptCommand, BTN_ACTION, BTN_CANCEL, BTN_P1_DOWN, BTN_P1_LEFT, BTN_P1_RIGHT,
    BTN_P1_UP, BTN_P2_DOWN, BTN_P2_UP, BTN_QUIT, MAX_SPRITE_SCRATCH,
};
pub use render::{
    allocate_framebuffer, fnv1a_bytes, fnv1a_mix_pcm16, parse_css_hex_rgba,
    rasterize_scene_into_framebuffer, render_scene_ascii, title_viewport_spec, AudioPipeline,
    RenderPipelineError, AUDIO_RING_CAPACITY, DEFAULT_AUDIO_SAMPLE_RATE_HZ,
    MAX_AUDIO_FRAME_SAMPLES,
};
