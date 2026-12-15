//! # Playable Shell 7: Deterministic Game Boy Advance Console Host (`play-gba`)
//!
//! Integrates the GBA Picture Processing Unit and 4-channel DMA controller
//! (`sim-gba-ppu-dma` / `GAME29a`), DirectSound FIFO A/B, legacy DMG channels
//! 1-4, and cascading Hardware Timers 0-3 (`sim-gba-audio-timer` / `GAME29b`),
//! `arm7tdmi-simulator` types, a zero-allocation 32-bit GBA bus ARM7TDMI core,
//! `pixel-container`, `audio-mixer-realtime`, `window-core`,
//! `window-cadence-input` (`UI11b`), and `coding_adventures_sha256` into a
//! unified deterministic GBA shell across ASCII, headless, and `window-core` modes.
//!
//! ## Security & Hygiene Guarantees
//!
//! - `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
//! - Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
//!   `print!`, `println!`, or `eprintln!` in `src/*.rs`.
//! - Compact stack footprint: `size_of::<GbaShellHost>() <= 8 KiB` enforced at
//!   compile time and in tests.
//! - Zero per-frame heap allocations during console stepping (`tests/no_alloc.rs`).
//! - Bounded file reads (`--gba <= 32 MiB`, `WCIS <= 4 MiB`), bounded frame/CPU
//!   stepping (`<= 1024` frames, `<= 75_000` instructions/frame), non-UTF-8
//!   `argv` exit `2`, and `BrokenPipe` exit `0`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod arm7;
pub mod cli;
pub mod demo_roms;
pub mod host;
pub mod renderer;

pub use arm7::{
    compute_gba_header_checksum, parse_gba_header, GbaBusError, GbaBusMemory, GbaCartridge,
    GbaConsoleBus, GbaFrameSummary, GbaInstructionSet, GbaRomHeader, BIOS_INTR_FLAGS_ADDR,
    BIOS_IRQ_HANDLER_ADDR, BIOS_SIZE, EWRAM_SIZE, GBA_BTN_A, GBA_BTN_B, GBA_BTN_DOWN, GBA_BTN_L,
    GBA_BTN_LEFT, GBA_BTN_R, GBA_BTN_RIGHT, GBA_BTN_SELECT, GBA_BTN_START, GBA_BTN_UP,
    GBA_FRAME_CYCLES, GBA_KEY_MASK, HEADER_CHECKSUM_ADDR, HEADER_FIXED_UNIT_ADDR, IRQ_KEYPAD,
    IWRAM_SIZE, MAX_FRAME_INSTRUCTIONS, MAX_GBA_ROM_BYTES, MIN_GBA_ROM_BYTES, REG_HALTCNT,
    REG_KEYCNT, REG_KEYINPUT, REG_WAITCNT, ROM_BASE, SRAM_SIZE,
};
pub use cli::{
    help_text, parse_cli_args_os, read_line_bounded, version_text, write_locked_safe,
    BoundedReadError, CliAction, CliError, GbaCliConfig, PresentationMode, RomSource, RunMode,
    DEFAULT_FRAMES, MAX_FRAMES, MAX_GBA_FILE_BYTES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES,
    MAX_PATH_BYTES, MAX_SCRIPT_BYTES, MAX_SCRIPT_COMMANDS, MAX_WCIS_FILE_BYTES, MIN_FRAMES,
};
pub use demo_roms::{build_demo_rom, rom_entry_address, DemoRomError, DemoRomKind};
pub use host::{
    action_mask_to_gba_keys, build_gba_cadence_config, load_cartridge_from_gba_file,
    parse_pad_mask, parse_script_command, read_and_verify_wcis_stream_file, run_gba_demo_showcase,
    run_gba_session, run_with_io, run_with_window_backend, write_wcis_stream_file, GbaHostError,
    GbaRunSummary, GbaScriptCommand, GbaShellHost, SoftwareWindow, SoftwareWindowBackend,
    AUDIO_RING_CAPACITY, MAX_EVENTS_PER_FRAME, MAX_EVENT_COORD, MAX_RESIZE_DIM,
    MAX_WCIS_4MIB_FRAMES, MIN_RESIZE_DIM,
};
pub use renderer::{
    allocate_gba_framebuffer, blit_ppu_and_hash, format_audio_meter_line, format_hud_strip,
    format_sha256_hex, render_rgba_to_ascii, sanitize_hud_label, validate_ascii_dimensions,
    HudMetadata, RenderError, DEFAULT_ASCII_HEIGHT, DEFAULT_ASCII_WIDTH, GBA_FRAME_RGBA_BYTES,
    MAX_ASCII_HEIGHT, MAX_ASCII_WIDTH, MIN_ASCII_HEIGHT, MIN_ASCII_WIDTH,
};
