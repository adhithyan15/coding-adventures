//! # Playable Shell 6: Deterministic Game Boy Console Host (`play-gameboy`)
//!
//! Integrates the DMG Pixel Processing Unit (`sim-gameboy-ppu`), 4-channel APU,
//! hardware timers, and `ROM-only`/`MBC1`/`MBC2`/`MBC3`/`MBC5` cartridge mappers
//! (`sim-gameboy-apu-mbc`), a zero-allocation Sharp SM83 (LR35902) CPU core,
//! `pixel-container`, `audio-mixer-realtime`, `window-core`,
//! `window-cadence-input` (`UI11b`), and `coding_adventures_sha256` into a unified
//! deterministic Game Boy shell across ASCII, headless, and `window-core` modes.
//!
//! ## Security & Hygiene Guarantees
//!
//! - `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
//! - Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
//!   `print!`, `println!`, or `eprintln!` in `src/*.rs`.
//! - Compact stack footprint: `size_of::<GbShellHost>() <= 8 KiB` enforced at
//!   compile time and in tests.
//! - Zero per-frame heap allocations during console stepping.
//! - Bounded file reads (`--gb <= 8 MiB`, `WCIS <= 4 MiB`), bounded frame/CPU
//!   stepping (`<= 1024` frames, `<= 20_000` instructions/frame), non-UTF-8
//!   `argv` exit `2`, and `BrokenPipe` exit `0`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod demo_roms;
pub mod host;
pub mod renderer;
pub mod sm83;

pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, version_text, write_locked_safe,
    BoundedReadError, CliAction, CliError, GbCliConfig, PresentationMode, RomSource, RunMode,
    DEFAULT_FRAMES, MAX_FRAMES, MAX_GB_FILE_BYTES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES,
    MAX_PATH_BYTES, MAX_SCRIPT_BYTES, MAX_SCRIPT_COMMANDS, MAX_WCIS_FILE_BYTES, MIN_FRAMES,
};
pub use demo_roms::{build_demo_rom, DemoRomError, DemoRomKind};
pub use host::{
    action_mask_to_gb_pad, build_gb_cadence_config, load_cartridge_from_gb_file, mbc_kind_slug,
    parse_pad_mask, parse_script_command, read_and_verify_wcis_stream_file, run_gb_demo_showcase,
    run_gb_session, run_with_io, run_with_window_backend, write_wcis_stream_file, GbHostError,
    GbRunSummary, GbScriptCommand, GbShellHost, SoftwareWindow, SoftwareWindowBackend,
    AUDIO_RING_CAPACITY, DMG_FRAME_T_CYCLES, MAX_EVENTS_PER_FRAME, MAX_EVENT_COORD,
    MAX_FRAME_INSTRUCTIONS, MAX_FRAME_T_CYCLES, MAX_RESIZE_DIM, MAX_WCIS_4MIB_FRAMES,
    MIN_RESIZE_DIM,
};
pub use renderer::{
    allocate_gb_framebuffer, blit_ppu_and_hash, format_audio_meter_line, format_hud_strip,
    format_sha256_hex, render_rgba_to_ascii, sanitize_hud_label, validate_ascii_dimensions,
    HudMetadata, RenderError, DEFAULT_ASCII_HEIGHT, DEFAULT_ASCII_WIDTH, FRAME_RGBA_BYTES,
    MAX_ASCII_HEIGHT, MAX_ASCII_WIDTH, MIN_ASCII_HEIGHT, MIN_ASCII_WIDTH,
};
pub use sm83::{
    Sm83Cpu, Sm83Error, Sm83StepOutcome, GB_BTN_A, GB_BTN_B, GB_BTN_DOWN, GB_BTN_LEFT,
    GB_BTN_RIGHT, GB_BTN_SELECT, GB_BTN_START, GB_BTN_UP,
};
