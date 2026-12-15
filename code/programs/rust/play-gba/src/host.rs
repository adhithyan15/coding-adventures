//! Game Boy Advance console host controller (`GbaShellHost`), `WCIS` v1 stream I/O,
//! scripted command driver, and `window-core` presentation loop.

use crate::arm7::{
    GbaBusError, GbaCartridge, GbaConsoleBus, GBA_BTN_A, GBA_BTN_B, GBA_BTN_DOWN, GBA_BTN_L,
    GBA_BTN_LEFT, GBA_BTN_R, GBA_BTN_RIGHT, GBA_BTN_SELECT, GBA_BTN_START, GBA_BTN_UP,
    GBA_KEY_MASK,
};
use crate::cli::{
    read_line_bounded, write_locked_safe, BoundedReadError, GbaCliConfig, PresentationMode,
    RomSource, RunMode, MAX_FRAMES, MAX_GBA_FILE_BYTES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES,
    MAX_SCRIPT_COMMANDS, MAX_WCIS_FILE_BYTES,
};
use crate::demo_roms::{build_demo_rom, DemoRomError, DemoRomKind};
use crate::renderer::{
    allocate_gba_framebuffer, blit_ppu_and_hash, format_audio_meter_line, format_sha256_hex,
    render_rgba_to_ascii, sanitize_hud_label, HudMetadata, RenderError,
};
use audio_mixer_realtime::{
    mix_channels_into, MixerError, PcmRingBuffer, RealtimeMixerState, VoiceSlot, UNITY_GAIN_Q16,
};
use coding_adventures_sha256::{Sha256Error, Sha256Hasher};
use core::fmt;
use pixel_container::PixelContainer;
use sim_gba_ppu_dma::{LCD_HEIGHT, LCD_WIDTH};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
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

/// Capacity in samples of the staged stereo `PcmRingBuffer` (`8192`).
pub const AUDIO_RING_CAPACITY: usize = 8_192;

/// Maximum `WCIS` v1 frames that fit within the `4 MiB` stream cap.
pub const MAX_WCIS_4MIB_FRAMES: usize =
    (MAX_WCIS_FILE_BYTES - STREAM_HEADER_BYTES - STREAM_TRAILER_BYTES) / STREAM_FRAME_BYTES;

const SLOT_A: u8 = 0;
const SLOT_B: u8 = 1;
const SLOT_SELECT: u8 = 2;
const SLOT_START: u8 = 3;
const SLOT_RIGHT: u8 = 4;
const SLOT_LEFT: u8 = 5;
const SLOT_UP: u8 = 6;
const SLOT_DOWN: u8 = 7;
const SLOT_R: u8 = 8;
const SLOT_L: u8 = 9;
const SLOT_QUIT: u8 = 10;

const SCANCODE_A: u32 = 1;
const SCANCODE_B: u32 = 2;
const SCANCODE_SELECT: u32 = 3;
const SCANCODE_START: u32 = 4;
const SCANCODE_RIGHT: u32 = 5;
const SCANCODE_LEFT: u32 = 6;
const SCANCODE_UP: u32 = 7;
const SCANCODE_DOWN: u32 = 8;
const SCANCODE_R: u32 = 9;
const SCANCODE_L: u32 = 10;
const SCANCODE_QUIT: u32 = 11;

/// Typed errors returned by [`GbaShellHost`] and session runners.
#[derive(Debug, Clone, PartialEq)]
pub enum GbaHostError {
    /// Built-in demo ROM assembly error.
    DemoRom(DemoRomError),
    /// Underlying GBA bus/CPU/PPU/APU/DMA/Timer error.
    Bus(GbaBusError),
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
    /// External `--gba` file exceeded `MAX_GBA_FILE_BYTES` (`32 MiB`).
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

impl fmt::Display for GbaHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DemoRom(e) => write!(f, "demo ROM error: {e}"),
            Self::Bus(e) => write!(f, "GBA console error: {e}"),
            Self::Render(e) => write!(f, "render error: {e}"),
            Self::CadenceInput(e) => write!(f, "cadence/input error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Mixer(e) => write!(f, "audio mixer error: {e}"),
            Self::Sha256(e) => write!(f, "SHA-256 error: {e}"),
            Self::BoundedInput(e) => write!(f, "input error: {e}"),
            Self::RomTooLarge => write!(f, "GBA ROM exceeded {MAX_GBA_FILE_BYTES} bytes (32 MiB)"),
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

impl std::error::Error for GbaHostError {}

impl From<DemoRomError> for GbaHostError {
    fn from(value: DemoRomError) -> Self {
        Self::DemoRom(value)
    }
}
impl From<GbaBusError> for GbaHostError {
    fn from(value: GbaBusError) -> Self {
        Self::Bus(value)
    }
}
impl From<RenderError> for GbaHostError {
    fn from(value: RenderError) -> Self {
        Self::Render(value)
    }
}
impl From<CadenceInputError> for GbaHostError {
    fn from(value: CadenceInputError) -> Self {
        Self::CadenceInput(value)
    }
}
impl From<WindowError> for GbaHostError {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}
impl From<MixerError> for GbaHostError {
    fn from(value: MixerError) -> Self {
        Self::Mixer(value)
    }
}
impl From<Sha256Error> for GbaHostError {
    fn from(value: Sha256Error) -> Self {
        Self::Sha256(value)
    }
}
impl From<BoundedReadError> for GbaHostError {
    fn from(value: BoundedReadError) -> Self {
        Self::BoundedInput(value)
    }
}
impl From<io::Error> for GbaHostError {
    fn from(value: io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

/// Summary telemetry emitted after executing a `play-gba` session.
#[derive(Debug, Clone, PartialEq)]
pub struct GbaRunSummary {
    /// Sanitized ROM display label.
    pub rom_label: String,
    /// Execution mode (`run`, `demo`, `scripted`, `replay`).
    pub run_mode: RunMode,
    /// Presentation mode (`ascii`, `headless`, `window`).
    pub presentation: PresentationMode,
    /// Frames executed.
    pub frames_rendered: u64,
    /// Total GBA master clock cycles elapsed on the bus.
    pub master_cycles: u64,
    /// Cumulative VBlank IRQ dispatches.
    pub vblank_count: u64,
    /// Cumulative HBlank IRQ dispatches.
    pub hblank_count: u64,
    /// Cumulative Timer 0-3 IRQ dispatches.
    pub timer_count: u64,
    /// Cumulative DMA bytes transferred across all channels.
    pub dma_bytes: u64,
    /// Final ARM7TDMI program counter (`R15`).
    pub final_pc: u32,
    /// Final active-high 10-bit keypad bitmask.
    pub key_mask: u16,
    /// Configured APU sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Total stereo PCM16 samples mixed (`frames * 2`).
    pub audio_samples_mixed: u64,
    /// Normalized audio peak (`0.0..=1.0`).
    pub audio_peak: f32,
    /// Normalized audio RMS (`0.0..=1.0`).
    pub audio_rms: f32,
    /// Canonical SHA-256 digest of the final `240x160` RGBA8 frame.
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

impl GbaRunSummary {
    /// Format the deterministic single-line summary report.
    pub fn format_report_line(&self) -> String {
        let frame_hex = format_sha256_hex(&self.frame_sha256);
        let audio_hex = format_sha256_hex(&self.audio_sha256);
        let safe_label = sanitize_hud_label(&self.rom_label, 32);
        let mut line = format!(
            "play-gba rom={} run={} mode={} frames={} cycles={} vblank={} hblank={} timer={} dma_bytes={} pc=0x{:08X} key=0x{:03X} frame_sha256={} audio_samples={} audio_sha256={}",
            safe_label,
            self.run_mode.slug(),
            self.presentation.slug(),
            self.frames_rendered,
            self.master_cycles,
            self.vblank_count,
            self.hblank_count,
            self.timer_count,
            self.dma_bytes,
            self.final_pc,
            self.key_mask,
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

/// Compact Game Boy Advance console shell host (`size_of::<GbaShellHost>() <= 8 KiB`).
///
/// Heap-boxes [`GbaConsoleBus`], `PcmRingBuffer<8192>`, `RealtimeMixerState`, PCM
/// scratch buffers, and streaming `Sha256Hasher` once at construction so per-frame
/// stepping performs **zero heap allocations**.
pub struct GbaShellHost {
    bus: Box<GbaConsoleBus>,
    framebuffer: PixelContainer,
    audio_ring: Box<PcmRingBuffer<AUDIO_RING_CAPACITY>>,
    audio_mixer: Box<RealtimeMixerState>,
    pcm_scratch: Box<[i16]>,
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
    dma_bytes_total: u64,
    close_requested: bool,
}

// Compile-time stack footprint invariant (<= 8 KiB).
const _: () = assert!(core::mem::size_of::<GbaShellHost>() <= 8_192);

impl GbaShellHost {
    /// Construct a new [`GbaShellHost`] around `cartridge`.
    pub fn new(
        rom_label: impl Into<String>,
        cartridge: GbaCartridge,
        sample_rate_hz: u32,
        record_capacity: Option<usize>,
    ) -> Result<Self, GbaHostError> {
        let raw_label: String = rom_label.into();
        let safe_label = sanitize_hud_label(&raw_label, 32);

        let bus = Box::new(GbaConsoleBus::new(cartridge, sample_rate_hz)?);
        let mut framebuffer = allocate_gba_framebuffer();
        let initial_sha = blit_ppu_and_hash(&bus.mem.sys.ppu, &mut framebuffer)?;

        let cadence_cfg = build_gba_cadence_config()?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;

        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = InputNormalizer::normalizer_new(0, deadzone)?;
        bind_gba_scancodes(&mut normalizer)?;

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
        let pcm_scratch = vec![0i16; AUDIO_RING_CAPACITY].into_boxed_slice();
        let ring_pop = vec![0i16; AUDIO_RING_CAPACITY].into_boxed_slice();
        let mixed_out = vec![0i16; AUDIO_RING_CAPACITY].into_boxed_slice();
        let audio_hasher = Box::new(Sha256Hasher::new());
        let last_audio_sha256 = audio_hasher.digest();

        Ok(Self {
            bus,
            framebuffer,
            audio_ring,
            audio_mixer,
            pcm_scratch,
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
            dma_bytes_total: 0,
            close_requested: false,
        })
    }

    /// Borrow the underlying [`GbaConsoleBus`].
    pub fn bus(&self) -> &GbaConsoleBus {
        &self.bus
    }

    /// Mutably borrow the underlying [`GbaConsoleBus`].
    pub fn bus_mut(&mut self) -> &mut GbaConsoleBus {
        &mut self.bus
    }

    /// Borrow the `240x160` RGBA8 framebuffer [`PixelContainer`].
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

    /// Current live active-high 10-bit GBA keypad bitmask (`GBA_BTN_*`).
    pub const fn key_mask(&self) -> u16 {
        self.bus.key_mask()
    }

    /// Set GBA keypad bitmask directly (for scripted or demo stepping).
    pub fn set_key_mask(&mut self, mask: u16) {
        self.bus.set_key_mask(mask);
    }

    /// Perform a hardware reset of the GBA console bus and ARM7TDMI CPU in place
    /// (zero heap allocations) and refresh the framebuffer digest.
    pub fn reset_console(&mut self) -> Result<(), GbaHostError> {
        let saved_keys = self.bus.key_mask();
        self.bus.hard_reset();
        self.bus.set_key_mask(saved_keys);
        self.last_frame_sha256 = blit_ppu_and_hash(&self.bus.mem.sys.ppu, &mut self.framebuffer)?;
        Ok(())
    }

    /// Atomically validate `events` and `now_ns`, advance cadence/normalizer/WCIS,
    /// execute one GBA frame on [`GbaConsoleBus`], and commit all host state on success.
    ///
    /// On any `Err`, `close_requested`, `scheduler`, `normalizer`, `recorder`,
    /// `last_now_ns`, and `bus` remain completely unchanged.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        now_ns: u64,
    ) -> Result<(), GbaHostError> {
        if events.len() > MAX_EVENTS_PER_FRAME {
            return Err(GbaHostError::TooManyEventsInFrame);
        }

        if let Some(prev_ns) = self.last_now_ns {
            if now_ns < prev_ns {
                return Err(GbaHostError::CadenceInput(
                    CadenceInputError::NonMonotonicTimestamp,
                ));
            }
            let dt_ns = now_ns - prev_ns;
            if dt_ns > HARD_MAX_DELTA_NS {
                return Err(GbaHostError::FrameDeltaTooLarge {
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
                    return Err(GbaHostError::RecorderFull);
                }
                let next_len = rec.stream_recorder_len().saturating_add(1);
                let projected_bytes = STREAM_HEADER_BYTES
                    .saturating_add(next_len.saturating_mul(STREAM_FRAME_BYTES))
                    .saturating_add(STREAM_TRAILER_BYTES);
                if projected_bytes > MAX_WCIS_FILE_BYTES {
                    return Err(GbaHostError::StreamTooLarge);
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
        let key_mask = action_mask_to_gba_keys(input_frame.held_buttons);

        // Execute one GBA frame (ARM7TDMI + PPU + DMA + APU + Timers + audio staging + blit)
        self.step_gba_frame_with_keys(key_mask)?;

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

    /// Step the host by one GBA frame from a pre-normalized [`GameInputFrame`] (`WCIS` replay).
    pub fn step_with_input_frame(
        &mut self,
        input_frame: &GameInputFrame,
    ) -> Result<(), GbaHostError> {
        if let Some(prev_ns) = self.last_now_ns {
            if input_frame.event_ns < prev_ns {
                return Err(GbaHostError::CadenceInput(
                    CadenceInputError::NonMonotonicTimestamp,
                ));
            }
            let dt_ns = input_frame.event_ns - prev_ns;
            if dt_ns > HARD_MAX_DELTA_NS {
                return Err(GbaHostError::FrameDeltaTooLarge {
                    dt_ns,
                    max_ns: HARD_MAX_DELTA_NS,
                });
            }
        }
        let mut next_scheduler = self.scheduler;
        let _ = next_scheduler.scheduler_step(input_frame.event_ns)?;
        let quit_from_input = (input_frame.held_buttons & (1_u64 << SLOT_QUIT)) != 0;
        let key_mask = action_mask_to_gba_keys(input_frame.held_buttons);

        self.step_gba_frame_with_keys(key_mask)?;

        self.scheduler = next_scheduler;
        self.last_now_ns = Some(input_frame.event_ns);
        if quit_from_input {
            self.close_requested = true;
        }
        Ok(())
    }

    /// Step the GBA console by one complete frame (`280_896` cycles, bounded by
    /// `MAX_FRAME_INSTRUCTIONS`) using `key_mask`, with **zero heap allocations**.
    pub fn step_gba_frame_with_keys(&mut self, key_mask: u16) -> Result<(), GbaHostError> {
        self.bus.set_key_mask(key_mask);

        let frame_summary = self.bus.step_frame(&mut self.pcm_scratch)?;
        self.dma_bytes_total = self.dma_bytes_total.saturating_add(frame_summary.dma_bytes);

        let written = frame_summary.audio_i16_written;
        if written > 0 {
            let free = AUDIO_RING_CAPACITY.saturating_sub(self.audio_ring.len());
            if written > free {
                let to_drop = written - free;
                let _ = self.audio_ring.pop_slice(&mut self.ring_pop[..to_drop]);
            }
            let _ = self.audio_ring.push_slice(&self.pcm_scratch[..written])?;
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
        }

        // Blit 240x160 RGB555 -> RGBA8 and compute SHA-256 (zero alloc)
        self.last_frame_sha256 = blit_ppu_and_hash(&self.bus.mem.sys.ppu, &mut self.framebuffer)?;
        self.frame_index = self.frame_index.saturating_add(1);
        Ok(())
    }

    /// Render the current `240x160` RGBA8 framebuffer + sanitized HUD strip to ASCII.
    pub fn render_ascii(&self, cols: u16, rows: u16) -> Result<String, GbaHostError> {
        let hud = HudMetadata {
            rom_label: &self.rom_label,
            frame: self.frame_index,
            pc: self.bus.pc(),
            vblank_count: self.bus.vblank_count(),
            hblank_count: self.bus.hblank_count(),
            timer_count: self.bus.timer_count(),
            key_mask: self.bus.key_mask(),
            frame_sha256: self.last_frame_sha256,
        };
        Ok(render_rgba_to_ascii(
            &self.framebuffer.data,
            cols,
            rows,
            &hud,
        )?)
    }

    /// Build a [`GbaRunSummary`] capturing final ARM7TDMI/PPU/APU/DMA/SHA-256 telemetry.
    pub fn summary(
        &self,
        run_mode: RunMode,
        presentation: PresentationMode,
        cols: u16,
        rows: u16,
        audio_meter: bool,
        stream_digest_fnv1a: Option<u64>,
    ) -> Result<GbaRunSummary, GbaHostError> {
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

        Ok(GbaRunSummary {
            rom_label: self.rom_label.clone(),
            run_mode,
            presentation,
            frames_rendered: self.frame_index,
            master_cycles: self.bus.mem.total_cycles(),
            vblank_count: self.bus.vblank_count(),
            hblank_count: self.bus.hblank_count(),
            timer_count: self.bus.timer_count(),
            dma_bytes: self.dma_bytes_total,
            final_pc: self.bus.pc(),
            key_mask: self.bus.key_mask(),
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

/// Build the 60 Hz GBA [`CadenceConfig`] used by `play-gba`.
pub fn build_gba_cadence_config() -> Result<CadenceConfig, CadenceInputError> {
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

fn bind_gba_scancodes(normalizer: &mut InputNormalizer) -> Result<(), CadenceInputError> {
    normalizer.normalizer_bind_scancode(SCANCODE_A, SLOT_A)?;
    normalizer.normalizer_bind_scancode(SCANCODE_B, SLOT_B)?;
    normalizer.normalizer_bind_scancode(SCANCODE_SELECT, SLOT_SELECT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_START, SLOT_START)?;
    normalizer.normalizer_bind_scancode(SCANCODE_RIGHT, SLOT_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_LEFT, SLOT_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_UP, SLOT_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_DOWN, SLOT_DOWN)?;
    normalizer.normalizer_bind_scancode(SCANCODE_R, SLOT_R)?;
    normalizer.normalizer_bind_scancode(SCANCODE_L, SLOT_L)?;
    normalizer.normalizer_bind_scancode(SCANCODE_QUIT, SLOT_QUIT)?;
    Ok(())
}

/// Convert a 64-bit `InputNormalizer` action mask into the 10-bit GBA keypad mask (`GBA_BTN_*`).
pub const fn action_mask_to_gba_keys(mask: u64) -> u16 {
    let mut keys = 0u16;
    if (mask & (1_u64 << SLOT_A)) != 0 {
        keys |= GBA_BTN_A;
    }
    if (mask & (1_u64 << SLOT_B)) != 0 {
        keys |= GBA_BTN_B;
    }
    if (mask & (1_u64 << SLOT_SELECT)) != 0 {
        keys |= GBA_BTN_SELECT;
    }
    if (mask & (1_u64 << SLOT_START)) != 0 {
        keys |= GBA_BTN_START;
    }
    if (mask & (1_u64 << SLOT_RIGHT)) != 0 {
        keys |= GBA_BTN_RIGHT;
    }
    if (mask & (1_u64 << SLOT_LEFT)) != 0 {
        keys |= GBA_BTN_LEFT;
    }
    if (mask & (1_u64 << SLOT_UP)) != 0 {
        keys |= GBA_BTN_UP;
    }
    if (mask & (1_u64 << SLOT_DOWN)) != 0 {
        keys |= GBA_BTN_DOWN;
    }
    if (mask & (1_u64 << SLOT_R)) != 0 {
        keys |= GBA_BTN_R;
    }
    if (mask & (1_u64 << SLOT_L)) != 0 {
        keys |= GBA_BTN_L;
    }
    keys
}

fn validate_coord_pair(x: f64, y: f64) -> Result<(), GbaHostError> {
    if !x.is_finite() || !y.is_finite() || x.abs() > MAX_EVENT_COORD || y.abs() > MAX_EVENT_COORD {
        return Err(GbaHostError::InvalidEventCoordinate);
    }
    Ok(())
}

fn validate_window_event(ev: &WindowEvent) -> Result<(), GbaHostError> {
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
                return Err(GbaHostError::InvalidResizeDimensions);
            }
            if physical_size.width < MIN_RESIZE_DIM
                || physical_size.width > MAX_RESIZE_DIM
                || physical_size.height < MIN_RESIZE_DIM
                || physical_size.height > MAX_RESIZE_DIM
            {
                return Err(GbaHostError::InvalidResizeDimensions);
            }
            if logical_size.width < f64::from(MIN_RESIZE_DIM)
                || logical_size.width > f64::from(MAX_RESIZE_DIM)
                || logical_size.height < f64::from(MIN_RESIZE_DIM)
                || logical_size.height > f64::from(MAX_RESIZE_DIM)
            {
                return Err(GbaHostError::InvalidResizeDimensions);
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
) -> Result<(), GbaHostError> {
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
            "l" | "L" | "[" => Some(SCANCODE_L),
            "r" | "R" | "]" => Some(SCANCODE_R),
            "shift" | "Shift" | "SHIFT" => Some(SCANCODE_SELECT),
            "q" | "Q" => Some(SCANCODE_QUIT),
            _ => None,
        },
        _ => None,
    }
}

/// Scripted command parsed from `--scripted <cmds>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GbaScriptCommand {
    /// Advance N frames (`1..=MAX_FRAMES`).
    Step(u32),
    /// Set 10-bit keypad bitmask directly (`pad <mask/buttons>`).
    Pad(u16),
    /// Press button(s) into keypad (`press <btn>`).
    Press(u16),
    /// Release button(s) from keypad (`release <btn>`).
    Release(u16),
    /// Reset the GBA console (`reset`).
    Reset,
    /// Terminate the session cleanly (`quit`).
    Quit,
}

/// Parse a GBA keypad mask or `+`/`,`-separated button list (`A|B|Sel|Start|U|D|Left|Right|L|R`).
pub fn parse_pad_mask(spec: &str) -> Result<u16, GbaHostError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(GbaHostError::InvalidScriptCommand(
            "empty keypad mask".to_string(),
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
        let v = u16::from_str_radix(hex, 16)
            .map_err(|_| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
        if (v & !GBA_KEY_MASK) != 0 {
            return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
        }
        return Ok(v);
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        let v = trimmed
            .parse::<u16>()
            .map_err(|_| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
        if (v & !GBA_KEY_MASK) != 0 {
            return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
        }
        return Ok(v);
    }
    let mut mask = 0u16;
    for part in trimmed.split(['+', ',']) {
        let tok = part.trim();
        if tok.is_empty() {
            return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
        }
        let bit = match tok.to_ascii_uppercase().as_str() {
            "A" => GBA_BTN_A,
            "B" => GBA_BTN_B,
            "SEL" | "SELECT" => GBA_BTN_SELECT,
            "START" | "ST" => GBA_BTN_START,
            "U" | "UP" => GBA_BTN_UP,
            "D" | "DOWN" => GBA_BTN_DOWN,
            "LEFT" => GBA_BTN_LEFT,
            "RIGHT" => GBA_BTN_RIGHT,
            "L" | "LB" => GBA_BTN_L,
            "R" | "RB" => GBA_BTN_R,
            "NONE" | "0" => 0,
            _ => return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string())),
        };
        mask |= bit;
    }
    Ok(mask)
}

/// Parse one scripted command (`step`, `pad <mask/buttons>`, `press <btn>`, `release <btn>`, `reset`, `quit`).
pub fn parse_script_command(line: &str) -> Result<GbaScriptCommand, GbaHostError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(GbaScriptCommand::Step(1));
    }
    let mut parts = trimmed.split_whitespace();
    let head = parts
        .next()
        .ok_or_else(|| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
    match head.to_ascii_lowercase().as_str() {
        "step" => {
            if let Some(cnt_str) = parts.next() {
                if parts.next().is_some() {
                    return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
                }
                let n = cnt_str
                    .parse::<u32>()
                    .map_err(|_| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
                if n == 0 || n > MAX_FRAMES {
                    return Err(GbaHostError::FramesOutOfRange(n));
                }
                Ok(GbaScriptCommand::Step(n))
            } else {
                Ok(GbaScriptCommand::Step(1))
            }
        }
        "pad" => {
            let arg = parts
                .next()
                .ok_or_else(|| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbaScriptCommand::Pad(parse_pad_mask(arg)?))
        }
        "press" => {
            let arg = parts
                .next()
                .ok_or_else(|| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbaScriptCommand::Press(parse_pad_mask(arg)?))
        }
        "release" => {
            let arg = parts
                .next()
                .ok_or_else(|| GbaHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbaScriptCommand::Release(parse_pad_mask(arg)?))
        }
        "reset" => {
            if parts.next().is_some() {
                return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbaScriptCommand::Reset)
        }
        "quit" | "exit" => {
            if parts.next().is_some() {
                return Err(GbaHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(GbaScriptCommand::Quit)
        }
        _ => Err(GbaHostError::InvalidScriptCommand(trimmed.to_string())),
    }
}

/// Convert a 10-bit GBA keypad mask to `WindowEvent`s matching `map_key_to_scancode` so
/// scripted commands and demo patterns record cleanly into `WCIS` v1 streams.
fn key_mask_to_window_events(mask: u16, quit: bool) -> Vec<WindowEvent> {
    let id = WindowId(1);
    let mods = ModifiersState {
        shift: (mask & GBA_BTN_SELECT) != 0,
        control: false,
        alt: false,
        meta: false,
    };
    let mappings: [(u16, Key); 9] = [
        (GBA_BTN_A, Key::Character("z".to_string())),
        (GBA_BTN_B, Key::Character("x".to_string())),
        (GBA_BTN_START, Key::Named(NamedKey::Enter)),
        (GBA_BTN_UP, Key::Named(NamedKey::ArrowUp)),
        (GBA_BTN_DOWN, Key::Named(NamedKey::ArrowDown)),
        (GBA_BTN_LEFT, Key::Named(NamedKey::ArrowLeft)),
        (GBA_BTN_RIGHT, Key::Named(NamedKey::ArrowRight)),
        (GBA_BTN_L, Key::Character("l".to_string())),
        (GBA_BTN_R, Key::Character("r".to_string())),
    ];
    let mut events = Vec::with_capacity(11);
    for (bit, key) in mappings {
        let state = if (mask & bit) != 0 {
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

/// Read an external `.gba` file with a strict `Read::take(32 MiB + 1)` cap (`CWE-400`).
pub fn load_cartridge_from_gba_file(path: &Path) -> Result<GbaCartridge, GbaHostError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_GBA_FILE_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_GBA_FILE_BYTES {
        return Err(GbaHostError::RomTooLarge);
    }
    Ok(GbaCartridge::from_rom(&bytes)?)
}

/// Write a `WCIS` v1 input stream to `path` with a strict `4 MiB` cap.
pub fn write_wcis_stream_file(
    recorder: &InputStreamRecorder,
    path: &Path,
) -> Result<u64, GbaHostError> {
    let encoded_len = recorder.stream_recorder_encoded_len()?;
    if encoded_len > MAX_WCIS_FILE_BYTES {
        return Err(GbaHostError::StreamTooLarge);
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
) -> Result<(InputStreamRecorder, StreamReplayReport), GbaHostError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_WCIS_FILE_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_WCIS_FILE_BYTES {
        return Err(GbaHostError::StreamTooLarge);
    }
    let recorder = decode_stream_from_bytes(&bytes)?;
    let report = replay_stream_verify(&recorder)?;
    Ok((recorder, report))
}

fn load_rom_source(source: &RomSource) -> Result<(String, GbaCartridge), GbaHostError> {
    match source {
        RomSource::BuiltIn(kind) => {
            let bytes = build_demo_rom(*kind)?;
            let cart = GbaCartridge::from_rom(&bytes)?;
            Ok((kind.slug().to_string(), cart))
        }
        RomSource::ExternalGba(path) => {
            let cart = load_cartridge_from_gba_file(path)?;
            let raw_label = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("gba-rom");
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
        "gba-software-window"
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

/// Run the `--demo` showcase across all 3 built-in GBA ROMs (`mode3-bars`, `sprite-mover`, `dma-directsound`).
pub fn run_gba_demo_showcase<W: Write>(
    config: &GbaCliConfig,
    writer: &mut W,
) -> Result<Vec<GbaRunSummary>, GbaHostError> {
    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let mut summaries = Vec::with_capacity(3);

    for kind in DemoRomKind::all() {
        let bytes = build_demo_rom(kind)?;
        let cart = GbaCartridge::from_rom(&bytes)?;
        let mut host = GbaShellHost::new(kind.slug(), cart, config.sample_rate_hz, None)?;
        for frame_idx in 0..u64::from(config.frames) {
            let keys = demo_key_pattern(kind, frame_idx);
            let events = key_mask_to_window_events(keys, false);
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

/// Execute a validated [`GbaCliConfig`] with caller-supplied `reader` and `writer`.
pub fn run_gba_session<R: BufRead, W: Write>(
    config: &GbaCliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<GbaRunSummary, GbaHostError> {
    if config.mode == PresentationMode::Window {
        let mut backend = SoftwareWindowBackend::new();
        return run_with_window_backend(config, &mut backend, writer);
    }

    if config.run_mode == RunMode::Demo {
        let mut summaries = run_gba_demo_showcase(config, writer)?;
        return summaries
            .pop()
            .ok_or_else(|| GbaHostError::Io("demo showcase produced no summaries".to_string()));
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
                .ok_or_else(|| GbaHostError::Io("missing --replay-stream path".to_string()))?;
            let (recorder, report) = read_and_verify_wcis_stream_file(path)?;
            stream_digest = Some(report.stream_digest_fnv1a);
            let mut h = GbaShellHost::new(rom_label, cartridge, config.sample_rate_hz, None)?;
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
            let mut h = GbaShellHost::new(rom_label, cartridge, config.sample_rate_hz, record_cap)?;
            for frame_idx in 0..u64::from(config.frames) {
                let now_ns = frame_idx.saturating_mul(interval_ns);
                h.step_with_window_events(&[], now_ns)?;
            }
            h
        }
        RunMode::Scripted => {
            let mut h = GbaShellHost::new(rom_label, cartridge, config.sample_rate_hz, record_cap)?;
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

/// Execute [`GbaCliConfig`] against any [`window_core::WindowBackend`] (`--mode window`).
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &GbaCliConfig,
    backend: &mut B,
    writer: &mut W,
) -> Result<GbaRunSummary, GbaHostError> {
    if config.run_mode != RunMode::Run {
        return Err(GbaHostError::InvalidScriptCommand(
            "window mode only supports standard run mode".to_string(),
        ));
    }

    let (rom_label, cartridge) = load_rom_source(&config.rom_source)?;
    let window = WindowBuilder::new()
        .title(format!("play-gba: {rom_label}"))
        .initial_size(LogicalSize::new(LCD_WIDTH as f64, LCD_HEIGHT as f64))
        .build_with(backend)?;

    let mut host = GbaShellHost::new(rom_label, cartridge, config.sample_rate_hz, None)?;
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

fn emit_summary_output<W: Write>(summary: &GbaRunSummary, writer: &mut W) -> io::Result<()> {
    if let Some(ascii) = summary.final_ascii.as_deref() {
        write_locked_safe(writer, ascii)?;
        write_locked_safe(writer, "\n")?;
    }
    if let Some(meter) = summary.audio_meter_line.as_deref() {
        write_locked_safe(writer, meter)?;
    }
    write_locked_safe(writer, &summary.format_report_line())
}

const fn demo_key_pattern(kind: DemoRomKind, frame_idx: u64) -> u16 {
    match kind {
        DemoRomKind::Mode3Bars | DemoRomKind::DmaDirectSound => 0,
        DemoRomKind::SpriteMover => match (frame_idx / 2) % 4 {
            0 => GBA_BTN_RIGHT,
            1 => GBA_BTN_RIGHT | GBA_BTN_A,
            2 => GBA_BTN_DOWN | GBA_BTN_B,
            _ => GBA_BTN_LEFT | GBA_BTN_R,
        },
    }
}

fn run_scripted_commands<R: BufRead>(
    host: &mut GbaShellHost,
    script_src: &str,
    reader: &mut R,
    interval_ns: u64,
) -> Result<(), GbaHostError> {
    let mut key_mask = 0u16;
    let mut frames_executed = 0u32;
    let mut cmd_count = 0usize;

    if script_src == "-" {
        while let Some(line) =
            read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)?
        {
            cmd_count += 1;
            if cmd_count > MAX_SCRIPT_COMMANDS {
                return Err(GbaHostError::TooManyScriptCommands);
            }
            let cmd = parse_script_command(&line)?;
            if apply_script_command(host, cmd, &mut key_mask, &mut frames_executed, interval_ns)? {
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
                return Err(GbaHostError::TooManyScriptCommands);
            }
            let cmd = parse_script_command(trimmed)?;
            if apply_script_command(host, cmd, &mut key_mask, &mut frames_executed, interval_ns)? {
                break;
            }
        }
    }
    Ok(())
}

fn apply_script_command(
    host: &mut GbaShellHost,
    cmd: GbaScriptCommand,
    key_mask: &mut u16,
    frames_executed: &mut u32,
    interval_ns: u64,
) -> Result<bool, GbaHostError> {
    match cmd {
        GbaScriptCommand::Pad(m) => {
            *key_mask = m;
            host.set_key_mask(*key_mask);
            Ok(false)
        }
        GbaScriptCommand::Press(m) => {
            *key_mask |= m;
            host.set_key_mask(*key_mask);
            Ok(false)
        }
        GbaScriptCommand::Release(m) => {
            *key_mask &= !m;
            host.set_key_mask(*key_mask);
            Ok(false)
        }
        GbaScriptCommand::Reset => {
            host.reset_console()?;
            Ok(false)
        }
        GbaScriptCommand::Step(n) => {
            let next_total = frames_executed
                .checked_add(n)
                .ok_or(GbaHostError::FramesOutOfRange(MAX_FRAMES))?;
            if next_total > MAX_FRAMES {
                return Err(GbaHostError::FramesOutOfRange(next_total));
            }
            let events = key_mask_to_window_events(*key_mask, false);
            for _ in 0..n {
                let now_ns = u64::from(*frames_executed).saturating_mul(interval_ns);
                host.step_with_window_events(&events, now_ns)?;
                *frames_executed = frames_executed.saturating_add(1);
            }
            Ok(false)
        }
        GbaScriptCommand::Quit => Ok(true),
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
            let _ = write_locked_safe(stderr, &format!("play-gba: {err}\n"));
            return 2;
        }
    };

    match action {
        crate::cli::CliAction::Help => {
            if write_locked_safe(stdout, crate::cli::help_text()).is_err() {
                return 1;
            }
            0
        }
        crate::cli::CliAction::Version => {
            if write_locked_safe(stdout, crate::cli::version_text()).is_err() {
                return 1;
            }
            0
        }
        crate::cli::CliAction::Run(config) => match run_gba_session(&config, reader, stdout) {
            Ok(_) => 0,
            Err(err) => {
                let _ = write_locked_safe(stderr, &format!("play-gba: {err}\n"));
                1
            }
        },
    }
}
