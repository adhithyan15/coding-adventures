//! # play-flash
//!
//! Playable Flash SWF shell (**Playable Shell 4**) uniting:
//! - `flash-player-host` (`SWF07`) + `swf-conformance-corpus` (`SWF08`) + `swf-container` (`SWF01`)
//! - `paint-vm-ascii` (`P2D02`) + `paint-instructions` (`P2D00`) via depth-bounded `lower_flash_scene_to_ascii_scene`
//! - `window-core` (`UI11`) + `window-cadence-input` (`UI11b`) atomic batch dispatch & `WCIS` stream round-trip
//! - `audio-mixer-realtime` (`MUS08`) mono PCM16 ring-buffer metering

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod host;
pub mod renderer;

pub use cli::{
    help_text, parse_cli_args, parse_cli_args_os, parse_movie_slug, parse_script_commands,
    parse_single_script_command, read_bounded_file, read_line_bounded, BoundedReadError, CliConfig,
    CliError, RunAction, ScriptCommand, ShellMode, DEFAULT_ASCII_HEIGHT, DEFAULT_ASCII_WIDTH,
    DEFAULT_FPS, DEFAULT_FRAMES, MAX_ASCII_HEIGHT, MAX_ASCII_WIDTH, MAX_FPS, MAX_FRAMES,
    MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES, MAX_POINTER_COORD, MAX_SCRIPTED_BYTES,
    MAX_SCRIPTED_COMMANDS, MAX_STREAM_FILE_BYTES, MAX_SWF_FILE_BYTES, MIN_ASCII_HEIGHT,
    MIN_ASCII_WIDTH, MIN_FPS, MIN_FRAMES,
};
pub use host::{
    run_with_io, FlashShellHost, FrameCadenceScheduler, HostStepReport, ShellError,
    ShellRunSummary, AUDIO_RING_CAPACITY, MAX_EVENT_BATCH, MAX_INTERACTIVE_INVALID_ATTEMPTS,
};
pub use renderer::{
    build_audio_meter, lower_flash_scene_to_ascii_scene, lower_flash_scene_to_ascii_scene_with_hud,
    render_ascii_frame, AudioMeterSnapshot, RendererError, MAX_LOWERED_INSTRUCTIONS,
    MAX_LOWER_DEPTH,
};
