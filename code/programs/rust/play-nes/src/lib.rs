//! # Playable Shell 5: Deterministic NES Console Host (`play-nes`)
//!
//! Integrates the cycle-accurate Ricoh 2C02 PPU (`sim-nes-ppu`), Ricoh 2A03
//! APU & `NROM`/`MMC1`/`MMC3` cartridge mappers (`sim-nes-apu-mappers`),
//! MOS 6502 CPU simulator (`mos6502-simulator`), `pixel-container`,
//! `audio-mixer-realtime`, `window-core`, `window-cadence-input` (`UI11b`),
//! and `coding_adventures_sha256` into a unified deterministic NES shell across
//! ASCII, headless, and `window-core` modes.
//!
//! ## Security & Hygiene Guarantees
//!
//! - `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
//! - Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
//!   `.chunks_exact`, `print!`, `println!`, or `eprintln!` in `src/*.rs`.
//! - Compact stack footprint: `size_of::<NesShellHost>() <= 8 KiB` enforced at
//!   compile time and in tests.
//! - Bounded file reads (`--nes <= 1 MiB`, `WCIS <= 4 MiB`), bounded frame/CPU
//!   stepping (`<= 1024` frames, `<= 15_000` instructions/frame), non-UTF-8
//!   `argv` exit `2`, and `BrokenPipe` exit `0`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cli;
pub mod demo_roms;
pub mod host;
pub mod renderer;

pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, version_text, write_locked_safe,
    BoundedReadError, CliAction, CliError, NesCliConfig, PresentationMode, RomSource, RunMode,
    DEFAULT_FRAMES, MAX_FRAMES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES, MAX_NES_FILE_BYTES,
    MAX_PATH_BYTES, MAX_SCRIPT_BYTES, MAX_SCRIPT_COMMANDS, MAX_WCIS_FILE_BYTES, MIN_FRAMES,
};
pub use demo_roms::{build_demo_rom, DemoRomError, DemoRomKind};
pub use host::{
    action_mask_to_nes_pad, build_nes_cadence_config, load_cartridge_from_nes_file, parse_pad_mask,
    parse_script_command, read_and_verify_wcis_stream_file, run_nes_session, run_with_io,
    run_with_window_backend, write_wcis_stream_file, NesHostError, NesRunSummary, NesScriptCommand,
    NesShellHost, SoftwareWindow, SoftwareWindowBackend, AUDIO_RING_CAPACITY, MAX_EVENTS_PER_FRAME,
    MAX_EVENT_COORD, MAX_FRAME_CPU_CYCLES, MAX_FRAME_INSTRUCTIONS, MAX_RESIZE_DIM,
    MAX_WCIS_4MIB_FRAMES, MIN_RESIZE_DIM, NES_BTN_A, NES_BTN_B, NES_BTN_DOWN, NES_BTN_LEFT,
    NES_BTN_RIGHT, NES_BTN_SELECT, NES_BTN_START, NES_BTN_UP, NTSC_FRAME_CPU_CYCLES,
};
pub use renderer::{
    allocate_nes_framebuffer, blit_ppu_and_hash, format_audio_meter_line, format_hud_strip,
    format_sha256_hex, render_rgba_to_ascii, sanitize_hud_label, validate_ascii_dimensions,
    HudMetadata, RenderError, DEFAULT_ASCII_HEIGHT, DEFAULT_ASCII_WIDTH, MAX_ASCII_HEIGHT,
    MAX_ASCII_WIDTH, MIN_ASCII_HEIGHT, MIN_ASCII_WIDTH,
};
