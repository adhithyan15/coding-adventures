//! # Playable Shell 3: Unified 3D Host (`play-3d`, ITEM-23)
//!
//! Deterministic, cross-platform host shell integrating two 3D simulation
//! titles (`game-labyrinth3d` and `game-flight-sim`) across headless, terminal
//! ASCII (`paint-vm-ascii` + luminance downsampling), software RGBA8
//! (`pixel-container`), and optional native `window-core` presentation
//! (`window-win32` / `window-appkit`).
//!
//! ## Architecture Pipeline
//!
//! ```text
//!   window_core::WindowEvent / ScriptCommand / Demo AI
//!       │
//!       ▼  InputNormalizer + CadenceScheduler (60 / 120 / 240 Hz, UI11b)
//!   GameInputFrame ──► [Optional WCIS v1 InputStreamRecorder]
//!       │
//!       ├──► Labyrinth 3D (game-labyrinth3d: Raycast25D / Software3D)
//!       │      └──► PixelContainer + Z-buffer ──► ASCII / Native Window
//!       │
//!       └──► Flight Simulator (game-flight-sim + terrain-lod + render3d-gpu-bridge)
//!              ├──► Optional GFDR v1 BlackBoxRecorder
//!              └──► PixelContainer + cockpit-hud-paint ──► paint-vm-ascii / Window
//! ```
//!
//! ## Security & Hygiene Guarantees
//!
//! - `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
//! - Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
//!   `print!`, `println!`, or `eprintln!` in `src/*.rs`.
//! - Non-Unicode `argv` safety via `std::env::args_os().skip(1)` returning
//!   [`CliError::InvalidUtf8Argument`] (exit code `2`, zero panics).
//! - Broken-pipe safety via locked `Write` ignoring `ErrorKind::BrokenPipe` (exit `0`).
//! - Bounded line reading (`MAX_INPUT_LINE_BYTES = 4_096`,
//!   `MAX_LINE_DRAIN_BYTES = 1_048_576`), bounded interactive retries
//!   (`MAX_INVALID_ATTEMPTS = 1_024`), bounded frame counts
//!   (`MAX_DEMO_FRAMES = 60_000`), bounded frame events (`MAX_EVENTS_PER_FRAME = 256`),
//!   and bounded `WCIS` / `GFDR` reads via `.take(cap + 1)`.
//! - Heap-boxed large simulation/scratch/framebuffer structures keeping
//!   `size_of::<ShellHost>()` compact for Windows 1 MiB debug stacks.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod host;
pub mod render;

pub use cli::{
    help_text, help_text_for, parse_cli_args_os, parse_cli_args_os_for, read_line_bounded,
    version_text, version_text_for, write_locked_safe, write_stderr_safe, write_stdout_safe,
    BinaryKind, BoundedReadError, CliAction, CliError, FlightCamera, FlightScenario, GameTitle,
    LabyrinthRenderer, PresentationMode, RunMode, ShellConfig, DEFAULT_DEMO_FRAMES,
    DEFAULT_FRAME_HEIGHT, DEFAULT_FRAME_WIDTH, DEFAULT_REFRESH_HZ, DEFAULT_SEED,
    DEFAULT_TERRAIN_SEED, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES, MAX_PATH_BYTES,
};
pub use host::{
    build_cadence_config, parse_script_command, read_and_verify_wcis_stream_file, read_gfdr_file,
    run_cli_stdio, run_cli_stdio_for, run_shell_session, run_with_window_backend,
    window_event_to_raw_sample, write_gfdr_file, write_report_stdout, write_wcis_stream_file,
    ActiveGameState, FlightSession, LabyrinthSession, RunSummary, ScriptCommand, ShellError,
    ShellHost, BTN_ACTION, BTN_BACKWARD, BTN_BRAKE, BTN_FLAPS, BTN_FORWARD, BTN_GEAR_UP, BTN_QUIT,
    BTN_RUDDER_LEFT, BTN_RUDDER_RIGHT, BTN_STRAFE_LEFT, BTN_STRAFE_RIGHT, BTN_THROTTLE_DOWN,
    BTN_THROTTLE_UP, BTN_TURN_LEFT, BTN_TURN_RIGHT,
};
pub use render::{
    allocate_framebuffer, allocate_zbuffer, downsample_framebuffer_ascii, fnv1a_bytes,
    lower_hud_scene_for_ascii, render_flight_ascii, render_labyrinth_ascii,
    render_paint_scene_ascii, validate_framebuffer, RenderPipelineError, DEFAULT_ASCII_COLS,
    DEFAULT_ASCII_ROWS, MAX_ASCII_COLS, MAX_ASCII_ROWS,
};
