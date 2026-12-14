//! Game Boy console host controller (`GbShellHost`), `WCIS` v1 stream I/O,
//! scripted command driver, and `window-core` presentation loop.

use crate::cli::{
    read_line_bounded, write_locked_safe, BoundedReadError, CliAction, GbCliConfig,
    PresentationMode, RomSource, RunMode, MAX_FRAMES, MAX_GB_FILE_BYTES, MAX_INPUT_LINE_BYTES,
    MAX_LINE_DRAIN_BYTES, MAX_SCRIPT_COMMANDS, MAX_WCIS_FILE_BYTES,
};
use crate::demo_roms::{build_demo_rom, DemoRomError, DemoRomKind};
use crate::renderer::{
    allocate_gb_framebuffer, blit_ppu_and_hash, format_audio_meter_line, format_sha256_hex,
    render_rgba_to_ascii, sanitize_hud_label, HudMetadata, RenderError,
};
use crate::sm83::{
    Sm83Cpu, Sm83Error, GB_BTN_A, GB_BTN_B, GB_BTN_DOWN, GB_BTN_LEFT, GB_BTN_RIGHT, GB_BTN_SELECT,
    GB_BTN_START, GB_BTN_UP,
};
use audio_mixer_realtime::{
    mix_channels_into, MixerError, PcmRingBuffer, RealtimeMixerState, VoiceSlot, UNITY_GAIN_Q16,
};
use coding_adventures_sha256::{Sha256Error, Sha256Hasher};
use pixel_container::PixelContainer;
use sim_gameboy_apu_mbc::{ApuMbcError, GameBoyCartridge, GameBoyConsoleBus, MbcKind};
use sim_gameboy_ppu::{DmgPalettePreset, Palette, CYCLES_PER_FRAME};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use window_cadence_input::{
    decode_stream_from_bytes, encode_stream_into, replay_stream_verify, CadenceConfig,
    CadenceInputError, CadenceScheduler, DeadzoneConfig, GameInputFrame, InputNormalizer,
    InputStreamFrame, InputStreamHeader, InputStreamRecorder, RawInputSample, RefreshRate,
    StreamReplayReport, DEFAULT_60HZ_DT_NS, DEFAULT_MAX_FRAME_DELTA_NS, DEFAULT_MAX_FRAME_STEPS,
    DEFAULT_VSYNC_PHASE_LOCK_NS, HARD_MAX_DELTA_NS, MAX_STREAM_FRAMES, STREAM_FRAME_BYTES,
    STREAM_HEADER_BYTES, STREAM_TRAILER_BYTES,
};
use window_core::{
    BrowserCanvasRenderTarget, ElementState, Key, LogicalSize, ModifiersState, MountTarget,
    NamedKey, PhysicalSize, PointerButton, RenderTarget, Window, WindowAttributes, WindowBackend,
    WindowBuilder, WindowError, WindowEvent, WindowId,
};

/// Maximum `WindowEvent` entries accepted in one `step_with_window_events` batch (`CWE-400`).
pub const MAX_EVENTS_PER_FRAME: usize = 256;

/// Maximum finite pointer/scroll coordinate magnitude accepted (`1e9`).
pub const MAX_EVENT_COORD: f64 = 1_000_000_000.0;

/// Minimum `Resized` width/height dimension in pixels (`1`).
pub const MIN_RESIZE_DIM: u32 = 1;

/// Maximum `Resized` width/height dimension in pixels (`16384`).
pub const MAX_RESIZE_DIM: u32 = 16_384;

/// Maximum SM83 instructions executed per single DMG frame (`CWE-835`).
pub const MAX_FRAME_INSTRUCTIONS: u32 = 20_000;

/// Nominal DMG T-cycles per frame (`70_224`).
pub const DMG_FRAME_T_CYCLES: u64 = CYCLES_PER_FRAME as u64;

/// Upper safety cap on T-cycles per frame (`CWE-835`).
pub const MAX_FRAME_T_CYCLES: u64 = 75_000;

/// Capacity in samples of the staged stereo `PcmRingBuffer` (`8192`).
pub const AUDIO_RING_CAPACITY: usize = 8_192;

/// Maximum `WCIS` v1 frames that fit within the `4 MiB` stream cap.
pub const MAX_WCIS_4MIB_FRAMES: usize =
    (MAX_WCIS_FILE_BYTES - STREAM_HEADER_BYTES - STREAM_TRAILER_BYTES) / STREAM_FRAME_BYTES;

const SLOT_A: u8 = 0;
const SLOT_B: u8 = 1;
const SLOT_SELECT: u8 = 2;
const SLOT_START: u8 = 3;
const SLOT_UP: u8 = 4;
const SLOT_DOWN: u8 = 5;
const SLOT_LEFT: u8 = 6;
const SLOT_RIGHT: u8 = 7;
const SLOT_QUIT: u8 = 8;

const SCANCODE_A: u32 = 1;
const SCANCODE_B: u32 = 2;
const SCANCODE_SELECT: u32 = 3;
const SCANCODE_START: u32 = 4;
const SCANCODE_UP: u32 = 5;
const SCANCODE_DOWN: u32 = 6;
const SCANCODE_LEFT: u32 = 7;
const SCANCODE_RIGHT: u32 = 8;
const SCANCODE_QUIT: u32 = 9;

/// Typed errors returned by [`GbShellHost`] and session runners.
#[derive(Debug, Clone, PartialEq)]
pub enum GbHostError {
    /// Built-in demo ROM assembly error.
    DemoRom(DemoRomError),
    /// Underlying DMG PPU/APU/Timer/Cartridge error.
    ApuMbc(ApuMbcError),
    /// SM83 CPU execution error.
    Cpu(Sm83Error),
    /// Framebuffer or ASCII rendering error.
    Render(RenderError),
    /// `window-cadence-input` error.
    CadenceInput(CadenceInputError),
    /// `window-core` backend or window attribute error.
    Window(WindowError),
    /// `audio-mixer-realtime` error.
    Mixer(MixerError),
    /// SHA-256 streaming error.
    Sha256(Sha256Error),
    /// Bounded stdin read error (`LineTooLong`, `StreamFlood`, `InvalidUtf8`).
    BoundedInput(BoundedReadError),
    /// External `--gb` file exceeded `MAX_GB_FILE_BYTES` (`8 MiB`).
    RomTooLarge,
    /// `WCIS` stream exceeded `MAX_WCIS_FILE_BYTES` (`4 MiB`).
    StreamTooLarge,
    /// `WCIS` stream recorder is already at full capacity.
    RecorderFull,
    /// `WindowEvent` batch exceeded `MAX_EVENTS_PER_FRAME` (`256`).
    TooManyEventsInFrame,
    /// `PointerMoved` or `Scroll` event contained non-finite or oversized coordinates (`|v| > 1e9`).
    InvalidEventCoordinate,
    /// `Resized` event had invalid or out-of-range dimensions (`1..=16384`).
    InvalidResizeDimensions,
    /// Elapsed timestamp delta exceeded `HARD_MAX_DELTA_NS`.
    FrameDeltaTooLarge {
        /// Observed delta in nanoseconds.
        dt_ns: u64,
        /// Hard upper bound (`HARD_MAX_DELTA_NS`).
        max_ns: u64,
    },
    /// Invalid scripted command or button/mask token.
    InvalidScriptCommand(String),
    /// Scripted command step count or total frames exceeded `MAX_FRAMES` (`1024`).
    FramesOutOfRange(u32),
    /// Scripted command count exceeded `MAX_SCRIPT_COMMANDS` (`4096`).
    TooManyScriptCommands,
    /// Filesystem or stdout I/O error (excluding `BrokenPipe`).
    Io(String),
}

impl fmt::Display for GbHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DemoRom(e) => write!(f, "demo ROM error: {e}"),
            Self::ApuMbc(e) => write!(f, "DMG console error: {e}"),
            Self::Cpu(e) => write!(f, "SM83 CPU error: {e}"),
            Self::Render(e) => write!(f, "render error: {e}"),
            Self::CadenceInput(e) => write!(f, "cadence/input error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Mixer(e) => write!(f, "audio mixer error: {e}"),
            Self::Sha256(e) => write!(f, "SHA-256 error: {e}"),
            Self::BoundedInput(e) => write!(f, "input error: {e}"),
            Self::RomTooLarge => write!(f, "DMG ROM exceeded {MAX_GB_FILE_BYTES} bytes (8 MiB)"),
            Self::StreamTooLarge => {
                write!(
                    f,
                    "WCIS stream exceeded {MAX_WCIS_FILE_BYTES} bytes (4 MiB)"
                )
            }
            Self::RecorderFull => write!(f, "WCIS input stream recorder capacity exhausted"),
            Self::TooManyEventsInFrame => {
                write!(
                    f,
                    "WindowEvent batch exceeded {MAX_EVENTS_PER_FRAME} events"
                )
            }
            Self::InvalidEventCoordinate => {
                write!(f, "window event coordinate must be finite with |v| <= 1e9")
            }
            Self::InvalidResizeDimensions => write!(
                f,
                "window Resized dimensions must be within {MIN_RESIZE_DIM}..={MAX_RESIZE_DIM}"
            ),
            Self::FrameDeltaTooLarge { dt_ns, max_ns } => {
                write!(
                    f,
                    "frame delta {dt_ns} ns exceeds HARD_MAX_DELTA_NS ({max_ns} ns)"
                )
            }
            Self::InvalidScriptCommand(cmd) => write!(f, "invalid script command: '{cmd}'"),
            Self::FramesOutOfRange(n) => {
                write!(f, "frame count {n} out of range (1..={MAX_FRAMES})")
            }
            Self::TooManyScriptCommands => {
                write!(f, "scripted command count exceeded {MAX_SCRIPT_COMMANDS}")
            }
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for GbHostError {}

impl From<DemoRomError> for GbHostError {
    fn from(value: DemoRomError) -> Self {
        Self::DemoRom(value)
    }
}
impl From<ApuMbcError> for GbHostError {
    fn from(value: ApuMbcError) -> Self {
        Self::ApuMbc(value)
    }
}
impl From<Sm83Error> for GbHostError {
    fn from(value: Sm83Error) -> Self {
        Self::Cpu(value)
    }
}
impl From<RenderError> for GbHostError {
    fn from(value: RenderError) -> Self {
        Self::Render(value)
    }
}
impl From<CadenceInputError> for GbHostError {
    fn from(value: CadenceInputError) -> Self {
        Self::CadenceInput(value)
    }
}
impl From<WindowError> for GbHostError {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}
impl From<MixerError> for GbHostError {
    fn from(value: MixerError) -> Self {
        Self::Mixer(value)
    }
}
impl From<Sha256Error> for GbHostError {
    fn from(value: Sha256Error) -> Self {
        Self::Sha256(value)
    }
}
impl From<BoundedReadError> for GbHostError {
    fn from(value: BoundedReadError) -> Self {
        Self::BoundedInput(value)
    }
}
impl From<io::Error> for GbHostError {
    fn from(value: io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

/// Canonical lowercase slug for an [`MbcKind`].
pub const fn mbc_kind_slug(kind: MbcKind) -> &'static str {
    match kind {
        MbcKind::RomOnly => "rom-only",
        MbcKind::Mbc1 => "mbc1",
        MbcKind::Mbc2 => "mbc2",
        MbcKind::Mbc3 => "mbc3",
        MbcKind::Mbc5 => "mbc5",
    }
}

/// Summary telemetry emitted after executing a `play-gameboy` session.
#[derive(Debug, Clone, PartialEq)]
pub struct GbRunSummary {
    /// Sanitized ROM display label.
    pub rom_label: String,
    /// Cartridge MBC family.
    pub mbc_kind: MbcKind,
    /// Execution mode (`run`, `demo`, `scripted`, `replay`).
    pub run_mode: RunMode,
    /// Presentation mode (`ascii`, `headless`, `window`).
    pub presentation: PresentationMode,
    /// Frames executed.
    pub frames_rendered: u64,
    /// Total DMG T-cycles elapsed on the console bus.
    pub t_cycles: u64,
    /// Cumulative VBlank (`$0040`) IRQ dispatches.
    pub vblank_count: u64,
    /// Cumulative STAT (`$0048`) IRQ dispatches.
    pub stat_count: u64,
    /// Cumulative Timer (`$0050`) IRQ dispatches.
    pub timer_count: u64,
    /// Final SM83 program counter.
    pub final_pc: u16,
    /// Final Joypad bitmask.
    pub pad_mask: u8,
    /// Configured APU sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Total stereo PCM16 samples mixed (`frames * 2`).
    pub audio_samples_mixed: u64,
    /// Normalized audio peak (`0.0..=1.0`).
    pub audio_peak: f32,
    /// Normalized audio RMS (`0.0..=1.0`).
    pub audio_rms: f32,
    /// Canonical SHA-256 digest of the final `160x144` RGBA8 frame.
    pub frame_sha256: [u8; 32],
    /// Cumulative SHA-256 digest of mixed stereo PCM16 audio samples.
    pub audio_sha256: [u8; 32],
    /// Optional `WCIS` v1 stream FNV-1a digest if recorded or replayed.
    pub stream_digest_fnv1a: Option<u64>,
    /// Final ASCII frame + HUD (populated in `--mode ascii`).
    pub final_ascii: Option<String>,
    /// Formatted `--audio-meter` line when enabled.
    pub audio_meter_line: Option<String>,
}

impl GbRunSummary {
    /// Format the deterministic single-line summary report.
    pub fn format_report_line(&self) -> String {
        let frame_hex = format_sha256_hex(&self.frame_sha256);
        let audio_hex = format_sha256_hex(&self.audio_sha256);
        let safe_label = sanitize_hud_label(&self.rom_label, 32);
        let mut line = format!(
            "play-gameboy rom={} mbc={} run={} mode={} frames={} t_cycles={} vblank={} stat={} timer={} pc=${:04X} pad={:02X} frame_sha256={} audio_samples={} audio_sha256={}",
            safe_label,
            mbc_kind_slug(self.mbc_kind),
            self.run_mode.slug(),
            self.presentation.slug(),
            self.frames_rendered,
            self.t_cycles,
            self.vblank_count,
            self.stat_count,
            self.timer_count,
            self.final_pc,
            self.pad_mask,
            frame_hex,
            self.audio_samples_mixed,
            audio_hex,
        );
        if let Some(digest) = self.stream_digest_fnv1a {
            line.push_str(&format!(" wcis_hash={digest:#018x}"));
        }
        line.push('\n');
        line
    }
}

/// Compact Game Boy console shell host (`size_of::<GbShellHost>() <= 8 KiB`).
///
/// Heap-boxes `GameBoyConsoleBus`, `Sm83Cpu`, `Palette`, `PcmRingBuffer<8192>`,
/// `RealtimeMixerState`, PCM scratch buffers, and streaming `Sha256Hasher` once at
/// construction so per-frame stepping performs **zero heap allocations**.
pub struct GbShellHost {
    bus: Box<GameBoyConsoleBus>,
    cpu: Box<Sm83Cpu>,
    framebuffer: PixelContainer,
    dmg_palette: Box<Palette>,
    audio_ring: Box<PcmRingBuffer<AUDIO_RING_CAPACITY>>,
    audio_mixer: Box<RealtimeMixerState>,
    ring_pop: Box<[i16]>,
    mixed_out: Box<[i16]>,
    sample_rate_hz: u32,
    audio_hasher: Box<Sha256Hasher>,
    audio_samples_total: u64,
    audio_peak_raw: i32,
    audio_sum_sq: f64,
    last_audio_sha256: [u8; 32],
    last_frame_sha256: [u8; 32],
    scheduler: CadenceScheduler,
    normalizer: InputNormalizer,
    recorder: Option<InputStreamRecorder>,
    last_now_ns: Option<u64>,
    rom_label: String,
    frame_index: u64,
    vblank_count: u64,
    stat_count: u64,
    timer_count: u64,
    close_requested: bool,
}

// Compile-time stack footprint invariant (<= 8 KiB).
const _: () = assert!(core::mem::size_of::<GbShellHost>() <= 8_192);

impl GbShellHost {
    /// Construct a new [`GbShellHost`] around `cartridge`.
    pub fn new(
        rom_label: impl Into<String>,
        cartridge: GameBoyCartridge,
        sample_rate_hz: u32,
        palette_preset: DmgPalettePreset,
        record_capacity: Option<usize>,
    ) -> Result<Self, GbHostError> {
        let raw_label: String = rom_label.into();
        let safe_label = sanitize_hud_label(&raw_label, 32);

        let bus = Box::new(GameBoyConsoleBus::new(cartridge, sample_rate_hz)?);
        let cpu = Box::new(Sm83Cpu::new_dmg());
        let mut framebuffer = allocate_gb_framebuffer();
        let dmg_palette = Box::new(palette_preset.build_palette().map_err(RenderError::from)?);
        let initial_sha = blit_ppu_and_hash(&bus.ppu, &dmg_palette, &mut framebuffer)?;

        let cadence_cfg = build_gb_cadence_config()?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;

        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = InputNormalizer::normalizer_new(0, deadzone)?;
        bind_gb_scancodes(&mut normalizer)?;

        let recorder = match record_capacity {
            Some(cap) => {
                let capped = cap.clamp(1, MAX_WCIS_4MIB_FRAMES.min(MAX_STREAM_FRAMES));
                let header = InputStreamHeader::stream_header_new(&cadence_cfg, deadzone, 0)?;
                Some(InputStreamRecorder::stream_recorder_with_capacity(
                    header, capped,
                )?)
            }
            None => None,
        };

        let audio_ring = Box::new(PcmRingBuffer::<AUDIO_RING_CAPACITY>::empty());
        let audio_mixer = Box::new(RealtimeMixerState::new(sample_rate_hz)?);
        let ring_pop = vec![0i16; AUDIO_RING_CAPACITY].into_boxed_slice();
        let mixed_out = vec![0i16; AUDIO_RING_CAPACITY].into_boxed_slice();
        let audio_hasher = Box::new(Sha256Hasher::new());
        let last_audio_sha256 = audio_hasher.digest();

        Ok(Self {
            bus,
            cpu,
            framebuffer,
            dmg_palette,
            audio_ring,
            audio_mixer,
            ring_pop,
            mixed_out,
            sample_rate_hz,
            audio_hasher,
            audio_samples_total: 0,
            audio_peak_raw: 0,
            audio_sum_sq: 0.0,
            last_audio_sha256,
            last_frame_sha256: initial_sha,
            scheduler,
            normalizer,
            recorder,
            last_now_ns: None,
            rom_label: safe_label,
            frame_index: 0,
            vblank_count: 0,
            stat_count: 0,
            timer_count: 0,
            close_requested: false,
        })
    }

    /// Borrow the underlying [`GameBoyConsoleBus`].
    pub fn bus(&self) -> &GameBoyConsoleBus {
        &self.bus
    }

    /// Mutably borrow the underlying [`GameBoyConsoleBus`].
    pub fn bus_mut(&mut self) -> &mut GameBoyConsoleBus {
        &mut self.bus
    }

    /// Borrow the [`Sm83Cpu`] state.
    pub fn cpu(&self) -> &Sm83Cpu {
        &self.cpu
    }

    /// Borrow the `160x144` RGBA8 framebuffer [`PixelContainer`].
    pub fn framebuffer(&self) -> &PixelContainer {
        &self.framebuffer
    }

    /// Borrow the optional `WCIS` v1 [`InputStreamRecorder`].
    pub fn recorder(&self) -> Option<&InputStreamRecorder> {
        self.recorder.as_ref()
    }

    /// Whether a close or quit request has been committed.
    pub const fn close_requested(&self) -> bool {
        self.close_requested
    }

    /// Current live DMG Joypad bitmask (`Start|Sel|B|A|D|U|L|R`).
    pub const fn pad_mask(&self) -> u8 {
        self.cpu.joypad_mask()
    }

    /// Set DMG Joypad bitmask directly (for scripted or demo stepping).
    pub fn set_pad_mask(&mut self, mask: u8) {
        self.cpu.set_joypad_mask(mask);
    }

    /// Perform a hardware reset of the DMG console bus and SM83 CPU in place
    /// (zero heap allocations) and refresh the framebuffer digest.
    pub fn reset_console(&mut self) -> Result<(), GbHostError> {
        let saved_pad = self.cpu.joypad_mask();
        self.bus.hard_reset();
        self.cpu.reset_dmg();
        self.cpu.set_joypad_mask(saved_pad);
        self.last_frame_sha256 =
            blit_ppu_and_hash(&self.bus.ppu, &self.dmg_palette, &mut self.framebuffer)?;
        Ok(())
    }

    /// Atomically validate `events` and `now_ns`, advance cadence/normalizer/WCIS,
    /// execute one DMG frame on `GameBoyConsoleBus`, and commit all host state on success.
    ///
    /// On any `Err`, `close_requested`, `scheduler`, `normalizer`, `recorder`,
    /// `last_now_ns`, `cpu`, and `bus` remain completely unchanged.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        now_ns: u64,
    ) -> Result<(), GbHostError> {
        if events.len() > MAX_EVENTS_PER_FRAME {
            return Err(GbHostError::TooManyEventsInFrame);
        }

        if let Some(prev_ns) = self.last_now_ns {
            if now_ns < prev_ns {
                return Err(GbHostError::CadenceInput(
                    CadenceInputError::NonMonotonicTimestamp,
                ));
            }
            let dt_ns = now_ns - prev_ns;
            if dt_ns > HARD_MAX_DELTA_NS {
                return Err(GbHostError::FrameDeltaTooLarge {
                    dt_ns,
                    max_ns: HARD_MAX_DELTA_NS,
                });
            }
        }

        let mut candidate_close = false;
        let mut samples = Vec::with_capacity(events.len().min(MAX_EVENTS_PER_FRAME));
        for ev in events {
            validate_window_event(ev)?;
            if matches!(ev, WindowEvent::CloseRequested { .. }) {
                candidate_close = true;
            }
            collect_raw_samples(ev, now_ns, &mut samples)?;
        }

        let mut next_scheduler = self.scheduler;
        let cadence_out = next_scheduler.scheduler_step(now_ns)?;

        let mut next_normalizer = self.normalizer.clone();
        let input_frame = next_normalizer.normalizer_process_batch(self.frame_index, &samples)?;

        let pending_entry = match self.recorder.as_ref() {
            Some(rec) => {
                if rec.stream_recorder_is_full() {
                    return Err(GbHostError::RecorderFull);
                }
                let next_len = rec.stream_recorder_len().saturating_add(1);
                let projected_bytes = STREAM_HEADER_BYTES
                    .saturating_add(next_len.saturating_mul(STREAM_FRAME_BYTES))
                    .saturating_add(STREAM_TRAILER_BYTES);
                if projected_bytes > MAX_WCIS_FILE_BYTES {
                    return Err(GbHostError::StreamTooLarge);
                }
                Some(InputStreamFrame::stream_frame_new(
                    input_frame,
                    cadence_out.sim_ticks_to_run,
                    cadence_out.should_present,
                    cadence_out.spiral_clamped,
                )?)
            }
            None => None,
        };

        let quit_from_input = (input_frame.held_buttons & (1_u64 << SLOT_QUIT)) != 0;
        let pad = action_mask_to_gb_pad(input_frame.held_buttons);

        // Execute one DMG frame (SM83 + PPU + APU + Timer + audio staging + blit)
        self.step_gb_frame_with_pad(pad)?;

        // Commit scheduler, normalizer, recorder, and close flag atomically on success
        self.scheduler = next_scheduler;
        self.normalizer = next_normalizer;
        self.last_now_ns = Some(now_ns);
        if candidate_close || quit_from_input {
            self.close_requested = true;
        }
        if let (Some(rec), Some(entry)) = (self.recorder.as_mut(), pending_entry) {
            rec.stream_recorder_push(entry)?;
        }
        Ok(())
    }

    /// Step the host by one DMG frame from a pre-normalized [`GameInputFrame`] (`WCIS` replay).
    pub fn step_with_input_frame(
        &mut self,
        input_frame: &GameInputFrame,
    ) -> Result<(), GbHostError> {
        if let Some(prev_ns) = self.last_now_ns {
            if input_frame.event_ns < prev_ns {
                return Err(GbHostError::CadenceInput(
                    CadenceInputError::NonMonotonicTimestamp,
                ));
            }
            let dt_ns = input_frame.event_ns - prev_ns;
            if dt_ns > HARD_MAX_DELTA_NS {
                return Err(GbHostError::FrameDeltaTooLarge {
                    dt_ns,
                    max_ns: HARD_MAX_DELTA_NS,
                });
            }
        }
        let mut next_scheduler = self.scheduler;
        let _ = next_scheduler.scheduler_step(input_frame.event_ns)?;
        let quit_from_input = (input_frame.held_buttons & (1_u64 << SLOT_QUIT)) != 0;
        let pad = action_mask_to_gb_pad(input_frame.held_buttons);

        self.step_gb_frame_with_pad(pad)?;

        self.scheduler = next_scheduler;
        self.last_now_ns = Some(input_frame.event_ns);
        if quit_from_input {
            self.close_requested = true;
        }
        Ok(())
    }

    /// Step the Game Boy console by one complete DMG frame (`~70,224` T-cycles,
    /// bounded by `<= 20_000` instructions / `<= 75_000` T-cycles) using `pad`,
    /// with **zero heap allocations** and zero PPU/APU double-stepping.
    pub fn step_gb_frame_with_pad(&mut self, pad: u8) -> Result<(), GbHostError> {
        self.cpu.set_joypad_mask(pad);

        let mut instrs = 0u32;
        let mut frame_t_cycles = 0u64;

        while frame_t_cycles < DMG_FRAME_T_CYCLES
            && instrs < MAX_FRAME_INSTRUCTIONS
            && frame_t_cycles < MAX_FRAME_T_CYCLES
        {
            let step_out = self.cpu.step_instruction(&mut self.bus)?;
            instrs = instrs.saturating_add(1);
            frame_t_cycles = frame_t_cycles.saturating_add(u64::from(step_out.t_cycles));
            if step_out.vblank_dispatched {
                self.vblank_count = self.vblank_count.saturating_add(1);
            }
            if step_out.stat_dispatched {
                self.stat_count = self.stat_count.saturating_add(1);
            }
            if step_out.timer_dispatched {
                self.timer_count = self.timer_count.saturating_add(1);
            }
        }

        // Stage stereo DMG APU output through PcmRingBuffer<8192> and RealtimeMixerState (zero alloc)
        let _ = self.bus.apu.drain_into_ring_buffer(&mut self.audio_ring);
        let popped = self.audio_ring.pop_slice(&mut self.ring_pop);
        if popped > 0 {
            self.audio_mixer.slots[0] = VoiceSlot {
                active: true,
                voice_id: 1,
                priority: 255,
                cursor: 0,
                gain_q16: UNITY_GAIN_Q16,
                pan_q16: 0,
                pitch_step_q16: UNITY_GAIN_Q16,
                phase_q16: 0,
                looping: false,
            };
            let mixed = mix_channels_into(
                &mut self.audio_mixer,
                &[&self.ring_pop[..popped]],
                &mut self.mixed_out[..popped],
            )?;
            for &s in &self.mixed_out[..mixed] {
                let le = s.to_le_bytes();
                self.audio_hasher.try_update(&le)?;
                let abs_s = i32::from(s).abs();
                if abs_s > self.audio_peak_raw {
                    self.audio_peak_raw = abs_s;
                }
                let norm = f64::from(s) / 32_768.0;
                self.audio_sum_sq += norm * norm;
                self.audio_samples_total = self.audio_samples_total.saturating_add(1);
            }
            self.last_audio_sha256 = self.audio_hasher.digest();
        }

        // Blit 160x144 DMG shades -> RGBA8 using prebuilt Palette and hash (zero alloc)
        self.last_frame_sha256 =
            blit_ppu_and_hash(&self.bus.ppu, &self.dmg_palette, &mut self.framebuffer)?;
        self.frame_index = self.frame_index.saturating_add(1);
        Ok(())
    }

    /// Render the current `160x144` RGBA8 framebuffer + sanitized HUD strip to ASCII.
    pub fn render_ascii(&self, cols: u16, rows: u16) -> Result<String, GbHostError> {
        let hud = HudMetadata {
            rom_label: &self.rom_label,
            frame: self.frame_index,
            pc: self.cpu.pc,
            vblank_count: self.vblank_count,
            stat_count: self.stat_count,
            timer_count: self.timer_count,
            pad_mask: self.cpu.joypad_mask(),
            frame_sha256: self.last_frame_sha256,
        };
        Ok(render_rgba_to_ascii(
            &self.framebuffer.data,
            cols,
            rows,
            &hud,
        )?)
    }

    /// Build a [`GbRunSummary`] capturing final SM83/PPU/APU/SHA-256 telemetry.
    pub fn summary(
        &self,
        run_mode: RunMode,
        presentation: PresentationMode,
        cols: u16,
        rows: u16,
        audio_meter: bool,
        stream_digest_fnv1a: Option<u64>,
    ) -> Result<GbRunSummary, GbHostError> {
        let final_ascii = if presentation == PresentationMode::Ascii {
            Some(self.render_ascii(cols, rows)?)
        } else {
            None
        };
        let audio_peak = (self.audio_peak_raw as f32 / 32_768.0).clamp(0.0, 1.0);
        let audio_rms = if self.audio_samples_total > 0 {
            ((self.audio_sum_sq / (self.audio_samples_total as f64)).sqrt() as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let audio_meter_line = if audio_meter {
            Some(format_audio_meter_line(
                self.sample_rate_hz,
                self.audio_samples_total,
                audio_peak,
                audio_rms,
                &self.last_audio_sha256,
            ))
        } else {
            None
        };

        Ok(GbRunSummary {
            rom_label: self.rom_label.clone(),
            mbc_kind: self.bus.cartridge.header().mbc_kind,
            run_mode,
            presentation,
            frames_rendered: self.frame_index,
            t_cycles: self.bus.total_cycles(),
            vblank_count: self.vblank_count,
            stat_count: self.stat_count,
            timer_count: self.timer_count,
            final_pc: self.cpu.pc,
            pad_mask: self.cpu.joypad_mask(),
            sample_rate_hz: self.sample_rate_hz,
            audio_samples_mixed: self.audio_samples_total,
            audio_peak,
            audio_rms,
            frame_sha256: self.last_frame_sha256,
            audio_sha256: self.last_audio_sha256,
            stream_digest_fnv1a,
            final_ascii,
            audio_meter_line,
        })
    }
}

/// Build the 60 Hz DMG [`CadenceConfig`] used by `play-gameboy`.
pub fn build_gb_cadence_config() -> Result<CadenceConfig, CadenceInputError> {
    let interval = RefreshRate::Hz60.refresh_interval_ns()?;
    let phase_lock = DEFAULT_VSYNC_PHASE_LOCK_NS.min(interval / 2);
    CadenceConfig::cadence_config_new(
        RefreshRate::Hz60,
        DEFAULT_60HZ_DT_NS,
        DEFAULT_MAX_FRAME_STEPS,
        DEFAULT_MAX_FRAME_DELTA_NS.max(DEFAULT_60HZ_DT_NS),
        phase_lock,
    )
}

fn bind_gb_scancodes(normalizer: &mut InputNormalizer) -> Result<(), CadenceInputError> {
    normalizer.normalizer_bind_scancode(SCANCODE_A, SLOT_A)?;
    normalizer.normalizer_bind_scancode(SCANCODE_B, SLOT_B)?;
    normalizer.normalizer_bind_scancode(SCANCODE_SELECT, SLOT_SELECT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_START, SLOT_START)?;
    normalizer.normalizer_bind_scancode(SCANCODE_UP, SLOT_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_DOWN, SLOT_DOWN)?;
    normalizer.normalizer_bind_scancode(SCANCODE_LEFT, SLOT_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_RIGHT, SLOT_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_QUIT, SLOT_QUIT)?;
    Ok(())
}

/// Convert a 64-bit `InputNormalizer` action mask into the 8-bit DMG Joypad byte.
pub const fn action_mask_to_gb_pad(mask: u64) -> u8 {
    let mut pad = 0u8;
    if (mask & (1_u64 << SLOT_RIGHT)) != 0 {
        pad |= GB_BTN_RIGHT;
    }
    if (mask & (1_u64 << SLOT_LEFT)) != 0 {
        pad |= GB_BTN_LEFT;
    }
    if (mask & (1_u64 << SLOT_UP)) != 0 {
        pad |= GB_BTN_UP;
    }
    if (mask & (1_u64 << SLOT_DOWN)) != 0 {
        pad |= GB_BTN_DOWN;
    }
    if (mask & (1_u64 << SLOT_A)) != 0 {
        pad |= GB_BTN_A;
    }
    if (mask & (1_u64 << SLOT_B)) != 0 {
        pad |= GB_BTN_B;
    }
    if (mask & (1_u64 << SLOT_SELECT)) != 0 {
        pad |= GB_BTN_SELECT;
    }
    if (mask & (1_u64 << SLOT_START)) != 0 {
        pad |= GB_BTN_START;
    }
    pad
}

fn validate_coord_pair(x: f64, y: f64) -> Result<(), GbHostError> {
    if !x.is_finite() || !y.is_finite() || x.abs() > MAX_EVENT_COORD || y.abs() > MAX_EVENT_COORD {
        return Err(GbHostError::InvalidEventCoordinate);
    }
    Ok(())
}

fn validate_window_event(ev: &WindowEvent) -> Result<(), GbHostError> {
    match ev {
        WindowEvent::PointerMoved { x, y, .. } => validate_coord_pair(*x, *y),
        WindowEvent::Scroll {
            delta_x, delta_y, ..
        } => validate_coord_pair(*delta_x, *delta_y),
        WindowEvent::Resized {
            logical_size,
            physical_size,
            scale_factor,
            ..
        } => {
            if logical_size.validate().is_err()
                || !scale_factor.is_finite()
                || *scale_factor <= 0.0
                || *scale_factor > 64.0
            {
                return Err(GbHostError::InvalidResizeDimensions);
            }
            if physical_size.width < MIN_RESIZE_DIM
                || physical_size.width > MAX_RESIZE_DIM
                || physical_size.height < MIN_RESIZE_DIM
                || physical_size.height > MAX_RESIZE_DIM
            {
                return Err(GbHostError::InvalidResizeDimensions);
            }
            if logical_size.width < f64::from(MIN_RESIZE_DIM)
                || logical_size.width > f64::from(MAX_RESIZE_DIM)
                || logical_size.height < f64::from(MIN_RESIZE_DIM)
                || logical_size.height > f64::from(MAX_RESIZE_DIM)
            {
                return Err(GbHostError::InvalidResizeDimensions);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn collect_raw_samples(
    event: &WindowEvent,
    event_ns: u64,
    out: &mut Vec<RawInputSample>,
) -> Result<(), GbHostError> {
    match event {
        WindowEvent::Key {
            key,
            state,
            modifiers,
            ..
        } => {
            if let Some(scancode) = map_key_to_scancode(key) {
                out.push(RawInputSample::sample_keyboard(
                    event_ns, 0, scancode, *state, *modifiers,
                ));
            }
            let key_is_select = matches!(key, Key::Named(NamedKey::Tab))
                || matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("shift"));
            if !key_is_select {
                let shift_state = if modifiers.shift {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                };
                out.push(RawInputSample::sample_keyboard(
                    event_ns,
                    0,
                    SCANCODE_SELECT,
                    shift_state,
                    *modifiers,
                ));
            }
            Ok(())
        }
        WindowEvent::PointerMoved { x, y, .. } => {
            let cx = x.clamp(-1_000_000.0, 1_000_000.0);
            let cy = y.clamp(-1_000_000.0, 1_000_000.0);
            let sample = RawInputSample::sample_pointer(event_ns, 0, cx, cy, 0.0, 0.0, 0);
            sample.sample_validate()?;
            out.push(sample);
            Ok(())
        }
        WindowEvent::PointerButton { button, state, .. } => {
            let mask = match (button, state) {
                (PointerButton::Primary, ElementState::Pressed) => 1_u16,
                (PointerButton::Secondary, ElementState::Pressed) => 2_u16,
                (PointerButton::Middle, ElementState::Pressed) => 4_u16,
                _ => 0_u16,
            };
            let sample = RawInputSample::sample_pointer(event_ns, 0, 0.0, 0.0, 0.0, 0.0, mask);
            sample.sample_validate()?;
            out.push(sample);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn map_key_to_scancode(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::ArrowUp) => Some(SCANCODE_UP),
        Key::Named(NamedKey::ArrowDown) => Some(SCANCODE_DOWN),
        Key::Named(NamedKey::ArrowLeft) => Some(SCANCODE_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SCANCODE_RIGHT),
        Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => Some(SCANCODE_START),
        Key::Named(NamedKey::Tab) => Some(SCANCODE_SELECT),
        Key::Named(NamedKey::Escape) => Some(SCANCODE_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "w" | "W" => Some(SCANCODE_UP),
            "s" | "S" => Some(SCANCODE_DOWN),
            "a" | "A" => Some(SCANCODE_LEFT),
            "d" | "D" => Some(SCANCODE_RIGHT),
            "z" | "Z" => Some(SCANCODE_A),
            "x" | "X" => Some(SCANCODE_B),
            "shift" | "Shift" | "SHIFT" => Some(SCANCODE_SELECT),
            "q" | "Q" => Some(SCANCODE_QUIT),
            _ => None,
        },
        _ => None,
    }
}

/// Scripted command parsed from `--scripted <cmds>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GbScriptCommand {
    /// Advance N frames (`1..=MAX_FRAMES`).
    Step(u32),
    /// Set Joypad bitmask directly (`pad <mask/buttons>`).
    Pad(u8),
    /// Press button(s) into Joypad (`press <btn>`).
    Press(u8),
    /// Release button(s) from Joypad (`release <btn>`).
    Release(u8),
    /// Reset the DMG console (`reset`).
    Reset,
    /// Terminate the session cleanly (`quit`).
    Quit,
}

/// Parse a DMG Joypad mask or `+`/`,`-separated button list (`A|B|Sel|Start|U|D|L|R`).
pub fn parse_pad_mask(spec: &str) -> Result<u8, GbHostError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(GbHostError::InvalidScriptCommand(
            "empty joypad mask".to_string(),
        ));
    }
    if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("clear") {
        return Ok(0);
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .or_else(|| trimmed.strip_prefix('$'))
    {
        return u8::from_str_radix(hex, 16)
            .map_err(|_| GbHostError::InvalidScriptCommand(trimmed.to_string()));
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return trimmed
            .parse::<u8>()
            .map_err(|_| GbHostError::InvalidScriptCommand(trimmed.to_string()));
    }
    let mut mask = 0u8;
    for part in trimmed.split(['+', ',']) {
        let tok = part.trim();
        if tok.is_empty() {
            return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
        }
        let bit = match tok.to_ascii_uppercase().as_str() {
            "A" => GB_BTN_A,
            "B" => GB_BTN_B,
            "SEL" | "SELECT" => GB_BTN_SELECT,
            "START" | "ST" => GB_BTN_START,
            "U" | "UP" => GB_BTN_UP,
            "D" | "DOWN" => GB_BTN_DOWN,
            "L" | "LEFT" => GB_BTN_LEFT,
            "R" | "RIGHT" => GB_BTN_RIGHT,
            "NONE" | "0" => 0,
            _ => return Err(GbHostError::InvalidScriptCommand(trimmed.to_string())),
        };
        mask |= bit;
    }
    Ok(mask)
}

/// Parse one scripted command (`step`, `pad <mask/buttons>`, `press <btn>`, `release <btn>`, `reset`, `quit`).
pub fn parse_script_command(line: &str) -> Result<GbScriptCommand, GbHostError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(GbScriptCommand::Step(1));
    }
    let mut parts = trimmed.split_whitespace();
    let head = parts
        .next()
        .ok_or_else(|| GbHostError::InvalidScriptCommand(trimmed.to_string()))?;
    match head.to_ascii_lowercase().as_str() {
        "step" => {
            if let Some(cnt_str) = parts.next() {
                if parts.next().is_some() {
                    return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
                }
                let n = cnt_str
                    .parse::<u32>()
                    .map_err(|_| GbHostError::InvalidScriptCommand(trimmed.to_string()))?;
                if n == 0 || n > MAX_FRAMES {
                    return Err(GbHostError::FramesOutOfRange(n));
                }
                Ok(GbScriptCommand::Step(n))
            } else {
                Ok(GbScriptCommand::Step(1))
            }
        }
        "pad" => {
            let arg = parts
                .next()
                .ok_or_else(|| GbHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbScriptCommand::Pad(parse_pad_mask(arg)?))
        }
        "press" => {
            let arg = parts
                .next()
                .ok_or_else(|| GbHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbScriptCommand::Press(parse_pad_mask(arg)?))
        }
        "release" => {
            let arg = parts
                .next()
                .ok_or_else(|| GbHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbScriptCommand::Release(parse_pad_mask(arg)?))
        }
        "reset" => {
            if parts.next().is_some() {
                return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbScriptCommand::Reset)
        }
        "quit" | "exit" => {
            if parts.next().is_some() {
                return Err(GbHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbScriptCommand::Quit)
        }
        _ => Err(GbHostError::InvalidScriptCommand(trimmed.to_string())),
    }
}

/// Convert a DMG Joypad byte to `WindowEvent`s matching `map_key_to_scancode` so
/// scripted commands and demo patterns record cleanly into `WCIS` v1 streams.
fn pad_mask_to_window_events(pad: u8, quit: bool) -> Vec<WindowEvent> {
    let id = WindowId(1);
    let mods = ModifiersState {
        shift: (pad & GB_BTN_SELECT) != 0,
        control: false,
        alt: false,
        meta: false,
    };
    let mappings: [(u8, Key); 7] = [
        (GB_BTN_A, Key::Character("z".to_string())),
        (GB_BTN_B, Key::Character("x".to_string())),
        (GB_BTN_START, Key::Named(NamedKey::Enter)),
        (GB_BTN_UP, Key::Named(NamedKey::ArrowUp)),
        (GB_BTN_DOWN, Key::Named(NamedKey::ArrowDown)),
        (GB_BTN_LEFT, Key::Named(NamedKey::ArrowLeft)),
        (GB_BTN_RIGHT, Key::Named(NamedKey::ArrowRight)),
    ];
    let mut events = Vec::with_capacity(9);
    for (bit, key) in mappings {
        let state = if (pad & bit) != 0 {
            ElementState::Pressed
        } else {
            ElementState::Released
        };
        events.push(WindowEvent::Key {
            window_id: id,
            key,
            state,
            modifiers: mods,
            text: None,
        });
    }
    events.push(WindowEvent::Key {
        window_id: id,
        key: Key::Named(NamedKey::Escape),
        state: if quit {
            ElementState::Pressed
        } else {
            ElementState::Released
        },
        modifiers: mods,
        text: None,
    });
    events
}

/// Read an external DMG (`.gb`) file with a strict `Read::take(8 MiB + 1)` cap (`CWE-400`).
pub fn load_cartridge_from_gb_file(path: &Path) -> Result<GameBoyCartridge, GbHostError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_GB_FILE_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_GB_FILE_BYTES {
        return Err(GbHostError::RomTooLarge);
    }
    Ok(GameBoyCartridge::from_rom(&bytes)?)
}

/// Write a `WCIS` v1 input stream to `path` with a strict `4 MiB` cap.
pub fn write_wcis_stream_file(
    recorder: &InputStreamRecorder,
    path: &Path,
) -> Result<u64, GbHostError> {
    let encoded_len = recorder.stream_recorder_encoded_len()?;
    if encoded_len > MAX_WCIS_FILE_BYTES {
        return Err(GbHostError::StreamTooLarge);
    }
    let mut bytes = vec![0u8; encoded_len];
    let written = encode_stream_into(recorder, &mut bytes)?;
    let mut file = File::create(path)?;
    file.write_all(&bytes[..written])?;
    file.flush()?;
    Ok(recorder.stream_recorder_digest_fnv1a()?)
}

/// Read and verify a `WCIS` v1 input stream from `path` with a strict `Read::take(4 MiB + 1)` cap.
pub fn read_and_verify_wcis_stream_file(
    path: &Path,
) -> Result<(InputStreamRecorder, StreamReplayReport), GbHostError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_WCIS_FILE_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_WCIS_FILE_BYTES {
        return Err(GbHostError::StreamTooLarge);
    }
    let recorder = decode_stream_from_bytes(&bytes)?;
    let report = replay_stream_verify(&recorder)?;
    Ok((recorder, report))
}

fn load_rom_source(source: &RomSource) -> Result<(String, GameBoyCartridge), GbHostError> {
    match source {
        RomSource::BuiltIn(kind) => {
            let bytes = build_demo_rom(*kind)?;
            let cart = GameBoyCartridge::from_rom(&bytes)?;
            Ok((kind.slug().to_string(), cart))
        }
        RomSource::ExternalGb(path) => {
            let cart = load_cartridge_from_gb_file(path)?;
            let raw_label = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("gb-rom");
            Ok((sanitize_hud_label(raw_label, 32), cart))
        }
    }
}

/// Deterministic software [`Window`] handle for `--mode window` (zero third-party deps).
#[derive(Debug, Clone)]
pub struct SoftwareWindow {
    id: WindowId,
    logical_size: LogicalSize,
    physical_size: PhysicalSize,
    redraw_count: Cell<u32>,
    visible: Cell<bool>,
    title: RefCell<String>,
}

impl SoftwareWindow {
    /// Total redraw requests issued on this window.
    pub fn redraw_count(&self) -> u32 {
        self.redraw_count.get()
    }
}

impl Window for SoftwareWindow {
    fn id(&self) -> WindowId {
        self.id
    }

    fn logical_size(&self) -> LogicalSize {
        self.logical_size
    }

    fn physical_size(&self) -> PhysicalSize {
        self.physical_size
    }

    fn scale_factor(&self) -> f64 {
        1.0
    }

    fn request_redraw(&self) -> Result<(), WindowError> {
        self.redraw_count
            .set(self.redraw_count.get().saturating_add(1));
        Ok(())
    }

    fn set_title(&self, title: &str) -> Result<(), WindowError> {
        *self.title.borrow_mut() = title.to_string();
        Ok(())
    }

    fn set_visible(&self, visible: bool) -> Result<(), WindowError> {
        self.visible.set(visible);
        Ok(())
    }

    fn render_target(&self) -> RenderTarget {
        RenderTarget::BrowserCanvas(BrowserCanvasRenderTarget {
            mount_target: MountTarget::Native,
            logical_size: self.logical_size,
            physical_size: self.physical_size,
            device_pixel_ratio: 1.0,
        })
    }
}

/// Deterministic software [`WindowBackend`] for headless/cross-platform `--mode window`.
#[derive(Debug, Default)]
pub struct SoftwareWindowBackend {
    next_id: u64,
    created_emitted: bool,
}

impl SoftwareWindowBackend {
    /// Create a new software window backend.
    pub const fn new() -> Self {
        Self {
            next_id: 0,
            created_emitted: false,
        }
    }
}

impl WindowBackend for SoftwareWindowBackend {
    type Window = SoftwareWindow;

    fn backend_name(&self) -> &'static str {
        "gb-software-window"
    }

    fn create_window(&mut self, attributes: WindowAttributes) -> Result<Self::Window, WindowError> {
        attributes.validate()?;
        self.next_id = self.next_id.saturating_add(1);
        self.created_emitted = false;
        Ok(SoftwareWindow {
            id: WindowId(self.next_id),
            logical_size: attributes.initial_size,
            physical_size: attributes.initial_size.to_physical(1.0)?,
            redraw_count: Cell::new(0),
            visible: Cell::new(attributes.visible),
            title: RefCell::new(attributes.title),
        })
    }

    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        if !self.created_emitted && self.next_id > 0 {
            self.created_emitted = true;
            return Ok(vec![WindowEvent::Created {
                window_id: WindowId(self.next_id),
            }]);
        }
        Ok(Vec::new())
    }
}

/// Run the `--demo` showcase across all 3 built-in DMG ROMs (`testcard`, `sprite-mover`, `stat-raster`).
pub fn run_gb_demo_showcase<W: Write>(
    config: &GbCliConfig,
    writer: &mut W,
) -> Result<Vec<GbRunSummary>, GbHostError> {
    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let mut summaries = Vec::with_capacity(3);

    for kind in DemoRomKind::all() {
        let bytes = build_demo_rom(kind)?;
        let cart = GameBoyCartridge::from_rom(&bytes)?;
        let mut host = GbShellHost::new(
            kind.slug(),
            cart,
            config.sample_rate_hz,
            config.palette,
            None,
        )?;
        for frame_idx in 0..u64::from(config.frames) {
            let pad = demo_pad_pattern(kind, frame_idx);
            let events = pad_mask_to_window_events(pad, false);
            let now_ns = frame_idx.saturating_mul(interval_ns);
            host.step_with_window_events(&events, now_ns)?;
        }
        let summary = host.summary(
            RunMode::Demo,
            config.mode,
            config.width,
            config.height,
            config.audio_meter,
            None,
        )?;
        emit_summary_output(&summary, writer)?;
        summaries.push(summary);
    }

    Ok(summaries)
}

/// Execute a validated [`GbCliConfig`] with caller-supplied `reader` and `writer`.
pub fn run_gb_session<R: BufRead, W: Write>(
    config: &GbCliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<GbRunSummary, GbHostError> {
    if config.mode == PresentationMode::Window {
        let mut backend = SoftwareWindowBackend::new();
        return run_with_window_backend(config, &mut backend, writer);
    }

    if config.run_mode == RunMode::Demo {
        let mut summaries = run_gb_demo_showcase(config, writer)?;
        return summaries
            .pop()
            .ok_or_else(|| GbHostError::Io("demo showcase produced no summaries".to_string()));
    }

    let (rom_label, cartridge) = load_rom_source(&config.rom_source)?;
    let record_cap = if config.record_stream.is_some() {
        Some(MAX_FRAMES as usize)
    } else {
        None
    };

    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let mut stream_digest: Option<u64> = None;

    let host = match config.run_mode {
        RunMode::Replay => {
            let path = config
                .replay_stream
                .as_ref()
                .ok_or_else(|| GbHostError::Io("missing --replay-stream path".to_string()))?;
            let (recorder, report) = read_and_verify_wcis_stream_file(path)?;
            stream_digest = Some(report.stream_digest_fnv1a);
            let mut h = GbShellHost::new(
                rom_label,
                cartridge,
                config.sample_rate_hz,
                config.palette,
                None,
            )?;
            let limit = (MAX_FRAMES as usize).min(recorder.stream_recorder_len());
            for entry in recorder.stream_recorder_frames().iter().take(limit) {
                h.step_with_input_frame(&entry.frame)?;
                if h.close_requested() {
                    break;
                }
            }
            h
        }
        RunMode::Demo => unreachable!("handled above"),
        RunMode::Run => {
            let mut h = GbShellHost::new(
                rom_label,
                cartridge,
                config.sample_rate_hz,
                config.palette,
                record_cap,
            )?;
            for frame_idx in 0..u64::from(config.frames) {
                let now_ns = frame_idx.saturating_mul(interval_ns);
                h.step_with_window_events(&[], now_ns)?;
            }
            h
        }
        RunMode::Scripted => {
            let mut h = GbShellHost::new(
                rom_label,
                cartridge,
                config.sample_rate_hz,
                config.palette,
                record_cap,
            )?;
            let script_src = config.scripted.as_deref().unwrap_or("");
            run_scripted_commands(&mut h, script_src, reader, interval_ns)?;
            h
        }
    };

    if let (Some(path), Some(rec)) = (config.record_stream.as_ref(), host.recorder()) {
        stream_digest = Some(write_wcis_stream_file(rec, path)?);
    }

    let summary = host.summary(
        config.run_mode,
        config.mode,
        config.width,
        config.height,
        config.audio_meter,
        stream_digest,
    )?;

    emit_summary_output(&summary, writer)?;
    Ok(summary)
}

/// Execute [`GbCliConfig`] against any [`window_core::WindowBackend`] (`--mode window`).
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &GbCliConfig,
    backend: &mut B,
    writer: &mut W,
) -> Result<GbRunSummary, GbHostError> {
    if config.run_mode != RunMode::Run {
        return Err(GbHostError::InvalidScriptCommand(
            "window mode only supports standard run mode".to_string(),
        ));
    }

    let (rom_label, cartridge) = load_rom_source(&config.rom_source)?;
    let window = WindowBuilder::new()
        .title(format!("play-gameboy: {rom_label}"))
        .initial_size(LogicalSize::new(160.0, 144.0))
        .build_with(backend)?;

    let mut host = GbShellHost::new(
        rom_label,
        cartridge,
        config.sample_rate_hz,
        config.palette,
        None,
    )?;
    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;

    for frame_idx in 0..u64::from(config.frames) {
        let events = backend.pump_events()?;
        let now_ns = frame_idx.saturating_mul(interval_ns);
        host.step_with_window_events(&events, now_ns)?;
        let _ = window.request_redraw();
        if host.close_requested() {
            break;
        }
    }

    let summary = host.summary(
        config.run_mode,
        PresentationMode::Window,
        config.width,
        config.height,
        config.audio_meter,
        None,
    )?;
    emit_summary_output(&summary, writer)?;
    Ok(summary)
}

fn emit_summary_output<W: Write>(summary: &GbRunSummary, writer: &mut W) -> io::Result<()> {
    if let Some(ascii) = summary.final_ascii.as_deref() {
        write_locked_safe(writer, ascii)?;
        write_locked_safe(writer, "\n")?;
    }
    if let Some(meter) = summary.audio_meter_line.as_deref() {
        write_locked_safe(writer, meter)?;
    }
    write_locked_safe(writer, &summary.format_report_line())
}

const fn demo_pad_pattern(kind: DemoRomKind, frame_idx: u64) -> u8 {
    match kind {
        DemoRomKind::Testcard | DemoRomKind::StatRaster => 0,
        DemoRomKind::SpriteMover => match (frame_idx / 2) % 4 {
            0 => GB_BTN_RIGHT,
            1 => GB_BTN_RIGHT | GB_BTN_A,
            2 => GB_BTN_DOWN | GB_BTN_B,
            _ => GB_BTN_LEFT,
        },
    }
}

fn run_scripted_commands<R: BufRead>(
    host: &mut GbShellHost,
    script_src: &str,
    reader: &mut R,
    interval_ns: u64,
) -> Result<(), GbHostError> {
    let mut pad_mask = 0u8;
    let mut frames_executed = 0u32;
    let mut cmd_count = 0usize;

    if script_src == "-" {
        while let Some(line) =
            read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)?
        {
            cmd_count += 1;
            if cmd_count > MAX_SCRIPT_COMMANDS {
                return Err(GbHostError::TooManyScriptCommands);
            }
            let cmd = parse_script_command(&line)?;
            if apply_script_command(host, cmd, &mut pad_mask, &mut frames_executed, interval_ns)? {
                break;
            }
        }
    } else {
        for raw_line in script_src.split([';', '\n']) {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            cmd_count += 1;
            if cmd_count > MAX_SCRIPT_COMMANDS {
                return Err(GbHostError::TooManyScriptCommands);
            }
            let cmd = parse_script_command(trimmed)?;
            if apply_script_command(host, cmd, &mut pad_mask, &mut frames_executed, interval_ns)? {
                break;
            }
        }
    }
    Ok(())
}

fn apply_script_command(
    host: &mut GbShellHost,
    cmd: GbScriptCommand,
    pad_mask: &mut u8,
    frames_executed: &mut u32,
    interval_ns: u64,
) -> Result<bool, GbHostError> {
    match cmd {
        GbScriptCommand::Pad(m) => {
            *pad_mask = m;
            host.set_pad_mask(*pad_mask);
            Ok(false)
        }
        GbScriptCommand::Press(m) => {
            *pad_mask |= m;
            host.set_pad_mask(*pad_mask);
            Ok(false)
        }
        GbScriptCommand::Release(m) => {
            *pad_mask &= !m;
            host.set_pad_mask(*pad_mask);
            Ok(false)
        }
        GbScriptCommand::Reset => {
            host.reset_console()?;
            Ok(false)
        }
        GbScriptCommand::Step(n) => {
            let next_total = frames_executed
                .checked_add(n)
                .ok_or(GbHostError::FramesOutOfRange(MAX_FRAMES))?;
            if next_total > MAX_FRAMES {
                return Err(GbHostError::FramesOutOfRange(next_total));
            }
            let events = pad_mask_to_window_events(*pad_mask, false);
            for _ in 0..n {
                let now_ns = u64::from(*frames_executed).saturating_mul(interval_ns);
                host.step_with_window_events(&events, now_ns)?;
                *frames_executed = frames_executed.saturating_add(1);
            }
            Ok(false)
        }
        GbScriptCommand::Quit => Ok(true),
    }
}

/// Top-level CLI runner with explicit I/O streams, returning process exit code (`0`, `1`, or `2`).
///
/// - Invalid arguments, non-UTF-8 OS args, and conflicting modes exit `2`.
/// - Broken pipes on stdout/stderr are ignored and exit `0`.
/// - Runtime ROM/stream/bus errors exit `1`.
pub fn run_with_io<I, R, W, E>(args: I, reader: &mut R, stdout: &mut W, stderr: &mut E) -> i32
where
    I: IntoIterator<Item = OsString>,
    R: BufRead,
    W: Write,
    E: Write,
{
    let action = match crate::cli::parse_cli_args_os(args) {
        Ok(a) => a,
        Err(err) => {
            let _ = write_locked_safe(stderr, &format!("play-gameboy: {err}\n"));
            return 2;
        }
    };

    match action {
        CliAction::Help => {
            if write_locked_safe(stdout, crate::cli::help_text()).is_err() {
                return 1;
            }
            0
        }
        CliAction::Version => {
            if write_locked_safe(stdout, crate::cli::version_text()).is_err() {
                return 1;
            }
            0
        }
        CliAction::Run(config) => match run_gb_session(&config, reader, stdout) {
            Ok(_) => 0,
            Err(err) => {
                let _ = write_locked_safe(stderr, &format!("play-gameboy: {err}\n"));
                1
            }
        },
    }
}
