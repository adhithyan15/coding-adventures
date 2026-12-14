//! NES console host controller (`NesShellHost`), `WCIS` v1 stream I/O,
//! scripted command driver, and `window-core` presentation loop.

use crate::cli::{
    read_line_bounded, write_locked_safe, BoundedReadError, CliAction, NesCliConfig,
    PresentationMode, RomSource, RunMode, MAX_FRAMES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES,
    MAX_NES_FILE_BYTES, MAX_SCRIPT_COMMANDS, MAX_WCIS_FILE_BYTES,
};
use crate::demo_roms::{build_demo_rom, DemoRomError};
use crate::renderer::{
    allocate_nes_framebuffer, blit_ppu_and_hash, format_audio_meter_line, format_sha256_hex,
    render_rgba_to_ascii, HudMetadata, RenderError,
};
use audio_mixer_realtime::{
    MixerError, PcmRingBuffer, RealtimeMixerState, VoiceSlot, UNITY_GAIN_Q16,
};
use coding_adventures_sha256::{Sha256Error, Sha256Hasher};
use mos6502_simulator::decode::fetch_decode;
use mos6502_simulator::execute::execute;
use mos6502_simulator::opcodes::AddrMode;
use pixel_container::PixelContainer;
use sim_nes_apu_mappers::{
    mix_apu_with_realtime_mixer, push_apu_samples_to_ring_buffer, quantize_f32_to_i16, Cartridge,
    ConsoleInstructionOutcome, DcBlocker, NesApuMapperError, NesConsoleBus, MAX_APU_STEP_CYCLES,
    NTSC_CPU_CLOCK_HZ,
};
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

/// Maximum 6502 instructions executed per single NTSC frame (`CWE-835`).
pub const MAX_FRAME_INSTRUCTIONS: u32 = 15_000;

/// Nominal NTSC CPU cycles per frame (`~29_780`).
pub const NTSC_FRAME_CPU_CYCLES: u32 = 29_780;

/// Upper safety cap on CPU cycles per frame (`CWE-835`).
pub const MAX_FRAME_CPU_CYCLES: u32 = 30_500;

/// Capacity in samples of the staged `PcmRingBuffer` (`4096`).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Maximum `WCIS` v1 frames that fit within the `4 MiB` stream cap.
pub const MAX_WCIS_4MIB_FRAMES: usize =
    (MAX_WCIS_FILE_BYTES - STREAM_HEADER_BYTES - STREAM_TRAILER_BYTES) / STREAM_FRAME_BYTES;

/// NES Joypad 1 bitmask: `A` button (`0x01`).
pub const NES_BTN_A: u8 = 0x01;
/// NES Joypad 1 bitmask: `B` button (`0x02`).
pub const NES_BTN_B: u8 = 0x02;
/// NES Joypad 1 bitmask: `Select` button (`0x04`).
pub const NES_BTN_SELECT: u8 = 0x04;
/// NES Joypad 1 bitmask: `Start` button (`0x08`).
pub const NES_BTN_START: u8 = 0x08;
/// NES Joypad 1 bitmask: `Up` D-pad (`0x10`).
pub const NES_BTN_UP: u8 = 0x10;
/// NES Joypad 1 bitmask: `Down` D-pad (`0x20`).
pub const NES_BTN_DOWN: u8 = 0x20;
/// NES Joypad 1 bitmask: `Left` D-pad (`0x40`).
pub const NES_BTN_LEFT: u8 = 0x40;
/// NES Joypad 1 bitmask: `Right` D-pad (`0x80`).
pub const NES_BTN_RIGHT: u8 = 0x80;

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

/// Typed errors returned by [`NesShellHost`] and session runners.
#[derive(Debug, Clone, PartialEq)]
pub enum NesHostError {
    /// Built-in demo ROM assembly error.
    DemoRom(DemoRomError),
    /// Underlying NES PPU/APU/Mapper/CPU error.
    NesBus(NesApuMapperError),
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
    /// External `--nes` file exceeded `MAX_NES_FILE_BYTES` (`1 MiB`).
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

impl fmt::Display for NesHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DemoRom(e) => write!(f, "demo ROM error: {e}"),
            Self::NesBus(e) => write!(f, "NES console error: {e}"),
            Self::Render(e) => write!(f, "render error: {e}"),
            Self::CadenceInput(e) => write!(f, "cadence/input error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Mixer(e) => write!(f, "audio mixer error: {e}"),
            Self::Sha256(e) => write!(f, "SHA-256 error: {e}"),
            Self::BoundedInput(e) => write!(f, "input error: {e}"),
            Self::RomTooLarge => write!(f, "iNES ROM exceeded {MAX_NES_FILE_BYTES} bytes (1 MiB)"),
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

impl std::error::Error for NesHostError {}

impl From<DemoRomError> for NesHostError {
    fn from(value: DemoRomError) -> Self {
        Self::DemoRom(value)
    }
}
impl From<NesApuMapperError> for NesHostError {
    fn from(value: NesApuMapperError) -> Self {
        Self::NesBus(value)
    }
}
impl From<RenderError> for NesHostError {
    fn from(value: RenderError) -> Self {
        Self::Render(value)
    }
}
impl From<CadenceInputError> for NesHostError {
    fn from(value: CadenceInputError) -> Self {
        Self::CadenceInput(value)
    }
}
impl From<WindowError> for NesHostError {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}
impl From<MixerError> for NesHostError {
    fn from(value: MixerError) -> Self {
        Self::Mixer(value)
    }
}
impl From<Sha256Error> for NesHostError {
    fn from(value: Sha256Error) -> Self {
        Self::Sha256(value)
    }
}
impl From<BoundedReadError> for NesHostError {
    fn from(value: BoundedReadError) -> Self {
        Self::BoundedInput(value)
    }
}
impl From<io::Error> for NesHostError {
    fn from(value: io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

/// Summary telemetry emitted after executing a `play-nes` session.
#[derive(Debug, Clone, PartialEq)]
pub struct NesRunSummary {
    /// ROM display label.
    pub rom_label: String,
    /// Mapper ID (`0`, `1`, or `4`).
    pub mapper_id: u16,
    /// Execution mode (`run`, `demo`, `scripted`, `replay`).
    pub run_mode: RunMode,
    /// Presentation mode (`ascii`, `headless`, `window`).
    pub presentation: PresentationMode,
    /// Frames executed.
    pub frames_rendered: u64,
    /// Total 6502 CPU cycles elapsed on the console bus.
    pub cpu_cycles: u64,
    /// Total PPU dots elapsed (`cpu_cycles * 3`).
    pub ppu_dots: u64,
    /// Cumulative NMI dispatches.
    pub nmi_count: u64,
    /// Cumulative IRQ dispatches.
    pub irq_count: u64,
    /// Whether Sprite 0 hit is asserted on the final frame.
    pub sprite_0_hit: bool,
    /// Final 6502 program counter.
    pub final_pc: u16,
    /// Final Joypad 1 bitmask.
    pub pad1_mask: u8,
    /// Configured APU sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Total PCM16 samples mixed.
    pub audio_samples_mixed: u64,
    /// Normalized audio peak (`0.0..=1.0`).
    pub audio_peak: f32,
    /// Normalized audio RMS (`0.0..=1.0`).
    pub audio_rms: f32,
    /// Canonical SHA-256 digest of the final `256x240` RGBA8 frame.
    pub frame_sha256: [u8; 32],
    /// Cumulative SHA-256 digest of mixed PCM16 audio samples.
    pub audio_sha256: [u8; 32],
    /// Optional `WCIS` v1 stream FNV-1a digest if recorded or replayed.
    pub stream_digest_fnv1a: Option<u64>,
    /// Final ASCII frame + HUD (populated in `--mode ascii`).
    pub final_ascii: Option<String>,
    /// Formatted `--audio-meter` line when enabled.
    pub audio_meter_line: Option<String>,
}

impl NesRunSummary {
    /// Format the deterministic single-line summary report.
    pub fn format_report_line(&self) -> String {
        let frame_hex = format_sha256_hex(&self.frame_sha256);
        let audio_hex = format_sha256_hex(&self.audio_sha256);
        let mut line = format!(
            "play-nes rom={} mapper={} run={} mode={} frames={} cycles={} ppu_dots={} nmi={} irq={} s0={} pc=${:04X} pad={:02X} frame_sha256={} audio_samples={} audio_sha256={}",
            self.rom_label,
            self.mapper_id,
            self.run_mode.slug(),
            self.presentation.slug(),
            self.frames_rendered,
            self.cpu_cycles,
            self.ppu_dots,
            self.nmi_count,
            self.irq_count,
            u8::from(self.sprite_0_hit),
            self.final_pc,
            self.pad1_mask,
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

/// Compact NES console shell host (`size_of::<NesShellHost>() <= 8 KiB`).
///
/// Heap-boxes `NesConsoleBus`, `PcmRingBuffer<4096>`, `RealtimeMixerState`,
/// PCM scratch buffers, and streaming `Sha256Hasher` once at construction.
pub struct NesShellHost {
    bus: Box<NesConsoleBus>,
    framebuffer: PixelContainer,
    audio_ring: Box<PcmRingBuffer<AUDIO_RING_CAPACITY>>,
    audio_mixer: Box<RealtimeMixerState>,
    pcm_scratch: Box<[i16]>,
    ring_pop: Box<[i16]>,
    mixed_out: Box<[i16]>,
    dc_blocker: DcBlocker,
    audio_phase_acc: u64,
    audio_bucket_sum: f64,
    audio_bucket_count: u32,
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
    pad1_mask: u8,
    nmi_count: u64,
    irq_count: u64,
    last_frame_s0_hit: bool,
    close_requested: bool,
}

// Compile-time stack footprint invariant (<= 8 KiB).
const _: () = assert!(core::mem::size_of::<NesShellHost>() <= 8_192);

impl NesShellHost {
    /// Construct a new [`NesShellHost`] around `cartridge`.
    pub fn new(
        rom_label: impl Into<String>,
        cartridge: Cartridge,
        sample_rate_hz: u32,
        record_capacity: Option<usize>,
    ) -> Result<Self, NesHostError> {
        let bus = Box::new(NesConsoleBus::new(cartridge, sample_rate_hz)?);
        let mut framebuffer = allocate_nes_framebuffer();
        let initial_sha = blit_ppu_and_hash(&bus.ppu, &mut framebuffer)?;

        let cadence_cfg = build_nes_cadence_config()?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;

        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = InputNormalizer::normalizer_new(0, deadzone)?;
        bind_nes_scancodes(&mut normalizer)?;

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
            dc_blocker: DcBlocker::new(),
            audio_phase_acc: 0,
            audio_bucket_sum: 0.0,
            audio_bucket_count: 0,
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
            rom_label: rom_label.into(),
            frame_index: 0,
            pad1_mask: 0,
            nmi_count: 0,
            irq_count: 0,
            last_frame_s0_hit: false,
            close_requested: false,
        })
    }

    /// Borrow the underlying [`NesConsoleBus`].
    pub fn bus(&self) -> &NesConsoleBus {
        &self.bus
    }

    /// Mutably borrow the underlying [`NesConsoleBus`].
    pub fn bus_mut(&mut self) -> &mut NesConsoleBus {
        &mut self.bus
    }

    /// Borrow the `256x240` RGBA8 framebuffer [`PixelContainer`].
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

    /// Current live Joypad 1 bitmask (`A|B|Sel|Start|U|D|L|R`).
    pub const fn pad1_mask(&self) -> u8 {
        self.pad1_mask
    }

    /// Set Joypad 1 bitmask directly (for scripted or demo stepping).
    pub fn set_pad1_mask(&mut self, mask: u8) {
        self.pad1_mask = mask;
        self.bus.set_controllers(mask, 0);
    }

    /// Perform a hardware reset of the NES console bus and refresh framebuffer digest.
    pub fn reset_console(&mut self) -> Result<(), NesHostError> {
        self.bus.bus_reset();
        self.bus.set_controllers(self.pad1_mask, 0);
        self.last_frame_sha256 = blit_ppu_and_hash(&self.bus.ppu, &mut self.framebuffer)?;
        Ok(())
    }

    /// Atomically validate `events` and `now_ns`, advance cadence/normalizer/WCIS,
    /// execute one NTSC frame on `NesConsoleBus`, and commit all host state on success.
    ///
    /// On any `Err`, `close_requested`, `scheduler`, `normalizer`, `recorder`,
    /// `last_now_ns`, and `bus` remain completely unchanged.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        now_ns: u64,
    ) -> Result<(), NesHostError> {
        if events.len() > MAX_EVENTS_PER_FRAME {
            return Err(NesHostError::TooManyEventsInFrame);
        }

        if let Some(prev_ns) = self.last_now_ns {
            if now_ns < prev_ns {
                return Err(NesHostError::CadenceInput(
                    CadenceInputError::NonMonotonicTimestamp,
                ));
            }
            let dt_ns = now_ns - prev_ns;
            if dt_ns > HARD_MAX_DELTA_NS {
                return Err(NesHostError::FrameDeltaTooLarge {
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
                    return Err(NesHostError::RecorderFull);
                }
                let next_len = rec.stream_recorder_len().saturating_add(1);
                let projected_bytes = STREAM_HEADER_BYTES
                    .saturating_add(next_len.saturating_mul(STREAM_FRAME_BYTES))
                    .saturating_add(STREAM_TRAILER_BYTES);
                if projected_bytes > MAX_WCIS_FILE_BYTES {
                    return Err(NesHostError::StreamTooLarge);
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
        let pad1 = action_mask_to_nes_pad(input_frame.held_buttons);

        // Execute one NES frame (bus + audio + PPU blit)
        self.step_nes_frame_with_pad(pad1)?;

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

    /// Step the host by one NTSC frame from a pre-normalized [`GameInputFrame`] (`WCIS` replay).
    pub fn step_with_input_frame(
        &mut self,
        input_frame: &GameInputFrame,
    ) -> Result<(), NesHostError> {
        if let Some(prev_ns) = self.last_now_ns {
            if input_frame.event_ns < prev_ns {
                return Err(NesHostError::CadenceInput(
                    CadenceInputError::NonMonotonicTimestamp,
                ));
            }
            let dt_ns = input_frame.event_ns - prev_ns;
            if dt_ns > HARD_MAX_DELTA_NS {
                return Err(NesHostError::FrameDeltaTooLarge {
                    dt_ns,
                    max_ns: HARD_MAX_DELTA_NS,
                });
            }
        }
        let mut next_scheduler = self.scheduler;
        let _ = next_scheduler.scheduler_step(input_frame.event_ns)?;
        let quit_from_input = (input_frame.held_buttons & (1_u64 << SLOT_QUIT)) != 0;
        let pad1 = action_mask_to_nes_pad(input_frame.held_buttons);

        self.step_nes_frame_with_pad(pad1)?;

        self.scheduler = next_scheduler;
        self.last_now_ns = Some(input_frame.event_ns);
        if quit_from_input {
            self.close_requested = true;
        }
        Ok(())
    }

    /// Step the NES console by one complete PPU frame using the current `pad1_mask`
    /// (bounded by `<= 15_000` instructions / `~29_780` CPU cycles, zero double-stepping).
    pub fn step_nes_frame_with_pad(&mut self, pad1: u8) -> Result<(), NesHostError> {
        self.pad1_mask = pad1;
        self.bus.set_controllers(pad1, 0);

        let start_frame = self.bus.ppu.ppu_frame_count();
        let mut instrs = 0u32;
        let mut frame_cycles = 0u32;
        let mut pcm_written = 0usize;
        let mut frame_s0_hit = false;
        let max_pcm = self.pcm_scratch.len();
        let phase_step = u64::from(self.sample_rate_hz);
        let cpu_clock = u64::from(NTSC_CPU_CLOCK_HZ);

        while self.bus.ppu.ppu_frame_count() == start_frame
            && instrs < MAX_FRAME_INSTRUCTIONS
            && frame_cycles < MAX_FRAME_CPU_CYCLES
        {
            if !self.bus.cpu.halted {
                let out = step_bus_instruction_zero_alloc(&mut self.bus)?;
                instrs = instrs.saturating_add(1);
                frame_cycles = frame_cycles.saturating_add(out.cpu_cycles);
                if out.nmi_dispatched {
                    self.nmi_count = self.nmi_count.saturating_add(1);
                }
                if out.irq_dispatched {
                    self.irq_count = self.irq_count.saturating_add(1);
                }
                if self.bus.ppu.ppu_sprite_0_hit() {
                    frame_s0_hit = true;
                }

                // Capture 2A03 audio for the exact elapsed CPU cycles without double-stepping APU/PPU.
                let mix_f32 = f64::from(self.bus.apu.instantaneous_mix_f32());
                for _ in 0..out.cpu_cycles {
                    self.audio_bucket_sum += mix_f32;
                    self.audio_bucket_count = self.audio_bucket_count.saturating_add(1);
                    self.audio_phase_acc = self.audio_phase_acc.saturating_add(phase_step);
                    if self.audio_phase_acc >= cpu_clock {
                        self.audio_phase_acc -= cpu_clock;
                        let avg = if self.audio_bucket_count > 0 {
                            (self.audio_bucket_sum / f64::from(self.audio_bucket_count)) as f32
                        } else {
                            0.0
                        };
                        self.audio_bucket_sum = 0.0;
                        self.audio_bucket_count = 0;
                        let centered = self.dc_blocker.process(avg);
                        let sample_i16 = quantize_f32_to_i16(centered)?;
                        if pcm_written < max_pcm {
                            self.pcm_scratch[pcm_written] = sample_i16;
                            pcm_written += 1;
                        }
                    }
                }
            } else {
                // CPU halted: step remaining PPU+APU cycles directly without double-stepping.
                let rem = NTSC_FRAME_CPU_CYCLES
                    .saturating_sub(frame_cycles)
                    .clamp(1, MAX_APU_STEP_CYCLES);
                let available = max_pcm.saturating_sub(pcm_written);
                let needed = self.bus.apu.projected_sample_count(rem)?;
                if needed <= available {
                    let rep = self
                        .bus
                        .bus_render_audio_i16(rem, &mut self.pcm_scratch[pcm_written..])?;
                    frame_cycles = frame_cycles.saturating_add(rep.cpu_cycles_executed);
                    pcm_written = pcm_written.saturating_add(rep.samples_written);
                } else {
                    let _ = self.bus.bus_step_cpu_cycles(rem)?;
                    frame_cycles = frame_cycles.saturating_add(rem);
                }
            }
        }

        // Stage through PcmRingBuffer<4096> and RealtimeMixerState
        if pcm_written > 0 {
            let current_len = self.audio_ring.len();
            let free = AUDIO_RING_CAPACITY.saturating_sub(current_len);
            if pcm_written > free {
                let to_drop = pcm_written - free;
                let _ = self.audio_ring.pop_slice(&mut self.ring_pop[..to_drop]);
            }
            let _ = push_apu_samples_to_ring_buffer(
                &self.pcm_scratch[..pcm_written],
                &mut self.audio_ring,
            )?;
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
                let mixed = mix_apu_with_realtime_mixer(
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

        // Blit PPU framebuffer to RGBA8 slice and compute canonical SHA-256
        self.last_frame_s0_hit = frame_s0_hit;
        self.last_frame_sha256 = blit_ppu_and_hash(&self.bus.ppu, &mut self.framebuffer)?;
        self.frame_index = self.frame_index.saturating_add(1);
        Ok(())
    }

    /// Render the current RGBA8 framebuffer + sanitized HUD strip to ASCII.
    pub fn render_ascii(&self, cols: u16, rows: u16) -> Result<String, NesHostError> {
        let hud = HudMetadata {
            rom_label: &self.rom_label,
            frame: self.frame_index,
            pc: self.bus.cpu.pc,
            nmi_count: self.nmi_count,
            irq_count: self.irq_count,
            sprite_0_hit: self.last_frame_s0_hit,
            pad1_mask: self.pad1_mask,
            frame_sha256: self.last_frame_sha256,
        };
        Ok(render_rgba_to_ascii(
            &self.framebuffer.data,
            cols,
            rows,
            &hud,
        )?)
    }

    /// Build a [`NesRunSummary`] capturing final CPU/PPU/APU/SHA-256 telemetry.
    pub fn summary(
        &self,
        run_mode: RunMode,
        presentation: PresentationMode,
        cols: u16,
        rows: u16,
        audio_meter: bool,
        stream_digest_fnv1a: Option<u64>,
    ) -> Result<NesRunSummary, NesHostError> {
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

        Ok(NesRunSummary {
            rom_label: self.rom_label.clone(),
            mapper_id: self.bus.cartridge.mapper_id(),
            run_mode,
            presentation,
            frames_rendered: self.frame_index,
            cpu_cycles: self.bus.total_cpu_cycles(),
            ppu_dots: self.bus.ppu.ppu_total_dots(),
            nmi_count: self.nmi_count,
            irq_count: self.irq_count,
            sprite_0_hit: self.last_frame_s0_hit,
            final_pc: self.bus.cpu.pc,
            pad1_mask: self.pad1_mask,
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

/// Build the 60 Hz NTSC [`CadenceConfig`] used by `play-nes`.
pub fn build_nes_cadence_config() -> Result<CadenceConfig, CadenceInputError> {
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

fn bind_nes_scancodes(normalizer: &mut InputNormalizer) -> Result<(), CadenceInputError> {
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

/// Convert a 64-bit `InputNormalizer` action mask into the 8-bit NES Joypad 1 byte.
pub const fn action_mask_to_nes_pad(mask: u64) -> u8 {
    let mut pad = 0u8;
    if (mask & (1_u64 << SLOT_A)) != 0 {
        pad |= NES_BTN_A;
    }
    if (mask & (1_u64 << SLOT_B)) != 0 {
        pad |= NES_BTN_B;
    }
    if (mask & (1_u64 << SLOT_SELECT)) != 0 {
        pad |= NES_BTN_SELECT;
    }
    if (mask & (1_u64 << SLOT_START)) != 0 {
        pad |= NES_BTN_START;
    }
    if (mask & (1_u64 << SLOT_UP)) != 0 {
        pad |= NES_BTN_UP;
    }
    if (mask & (1_u64 << SLOT_DOWN)) != 0 {
        pad |= NES_BTN_DOWN;
    }
    if (mask & (1_u64 << SLOT_LEFT)) != 0 {
        pad |= NES_BTN_LEFT;
    }
    if (mask & (1_u64 << SLOT_RIGHT)) != 0 {
        pad |= NES_BTN_RIGHT;
    }
    pad
}

fn validate_coord_pair(x: f64, y: f64) -> Result<(), NesHostError> {
    if !x.is_finite() || !y.is_finite() || x.abs() > MAX_EVENT_COORD || y.abs() > MAX_EVENT_COORD {
        return Err(NesHostError::InvalidEventCoordinate);
    }
    Ok(())
}

fn validate_window_event(ev: &WindowEvent) -> Result<(), NesHostError> {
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
                return Err(NesHostError::InvalidResizeDimensions);
            }
            if physical_size.width < MIN_RESIZE_DIM
                || physical_size.width > MAX_RESIZE_DIM
                || physical_size.height < MIN_RESIZE_DIM
                || physical_size.height > MAX_RESIZE_DIM
            {
                return Err(NesHostError::InvalidResizeDimensions);
            }
            if logical_size.width < f64::from(MIN_RESIZE_DIM)
                || logical_size.width > f64::from(MAX_RESIZE_DIM)
                || logical_size.height < f64::from(MIN_RESIZE_DIM)
                || logical_size.height > f64::from(MAX_RESIZE_DIM)
            {
                return Err(NesHostError::InvalidResizeDimensions);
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
) -> Result<(), NesHostError> {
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
            // Shift modifier maps to NES Select unless key itself already mapped to Select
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
            // Coordinates already validated to |x|,|y| <= 1e9; clamp to InputNormalizer's 1e6 range.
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
pub enum NesScriptCommand {
    /// Advance N frames (`1..=MAX_FRAMES`).
    Step(u32),
    /// Set Joypad 1 bitmask directly (`pad <mask/buttons>`).
    Pad(u8),
    /// Press button(s) into Joypad 1 (`press <btn>`).
    Press(u8),
    /// Release button(s) from Joypad 1 (`release <btn>`).
    Release(u8),
    /// Reset the NES console (`reset`).
    Reset,
    /// Terminate the session cleanly (`quit`).
    Quit,
}

/// Parse a Joypad 1 mask or `+`/`,`-separated button list (`A|B|Sel|Start|U|D|L|R`).
pub fn parse_pad_mask(spec: &str) -> Result<u8, NesHostError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(NesHostError::InvalidScriptCommand(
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
            .map_err(|_| NesHostError::InvalidScriptCommand(trimmed.to_string()));
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return trimmed
            .parse::<u8>()
            .map_err(|_| NesHostError::InvalidScriptCommand(trimmed.to_string()));
    }
    let mut mask = 0u8;
    for part in trimmed.split(['+', ',']) {
        let tok = part.trim();
        if tok.is_empty() {
            return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
        }
        let bit = match tok.to_ascii_uppercase().as_str() {
            "A" => NES_BTN_A,
            "B" => NES_BTN_B,
            "SEL" | "SELECT" => NES_BTN_SELECT,
            "START" | "ST" => NES_BTN_START,
            "U" | "UP" => NES_BTN_UP,
            "D" | "DOWN" => NES_BTN_DOWN,
            "L" | "LEFT" => NES_BTN_LEFT,
            "R" | "RIGHT" => NES_BTN_RIGHT,
            "NONE" | "0" => 0,
            _ => return Err(NesHostError::InvalidScriptCommand(trimmed.to_string())),
        };
        mask |= bit;
    }
    Ok(mask)
}

/// Parse one scripted command (`step`, `pad <mask/buttons>`, `press <btn>`, `release <btn>`, `reset`, `quit`).
pub fn parse_script_command(line: &str) -> Result<NesScriptCommand, NesHostError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(NesScriptCommand::Step(1));
    }
    let mut parts = trimmed.split_whitespace();
    let head = parts
        .next()
        .ok_or_else(|| NesHostError::InvalidScriptCommand(trimmed.to_string()))?;
    match head.to_ascii_lowercase().as_str() {
        "step" => {
            if let Some(cnt_str) = parts.next() {
                if parts.next().is_some() {
                    return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
                }
                let n = cnt_str
                    .parse::<u32>()
                    .map_err(|_| NesHostError::InvalidScriptCommand(trimmed.to_string()))?;
                if n == 0 || n > MAX_FRAMES {
                    return Err(NesHostError::FramesOutOfRange(n));
                }
                Ok(NesScriptCommand::Step(n))
            } else {
                Ok(NesScriptCommand::Step(1))
            }
        }
        "pad" => {
            let arg = parts
                .next()
                .ok_or_else(|| NesHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(NesScriptCommand::Pad(parse_pad_mask(arg)?))
        }
        "press" => {
            let arg = parts
                .next()
                .ok_or_else(|| NesHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(NesScriptCommand::Press(parse_pad_mask(arg)?))
        }
        "release" => {
            let arg = parts
                .next()
                .ok_or_else(|| NesHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if parts.next().is_some() {
                return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(NesScriptCommand::Release(parse_pad_mask(arg)?))
        }
        "reset" => {
            if parts.next().is_some() {
                return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(NesScriptCommand::Reset)
        }
        "quit" | "exit" => {
            if parts.next().is_some() {
                return Err(NesHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(NesScriptCommand::Quit)
        }
        _ => Err(NesHostError::InvalidScriptCommand(trimmed.to_string())),
    }
}

/// Convert a Joypad 1 byte to `WindowEvent`s matching `map_key_to_scancode` so
/// scripted commands record cleanly into `WCIS` v1 streams.
fn pad_mask_to_window_events(pad: u8, quit: bool) -> Vec<WindowEvent> {
    let id = WindowId(1);
    let mods = ModifiersState {
        shift: (pad & NES_BTN_SELECT) != 0,
        control: false,
        alt: false,
        meta: false,
    };
    let mappings: [(u8, Key); 7] = [
        (NES_BTN_A, Key::Character("z".to_string())),
        (NES_BTN_B, Key::Character("x".to_string())),
        (NES_BTN_START, Key::Named(NamedKey::Enter)),
        (NES_BTN_UP, Key::Named(NamedKey::ArrowUp)),
        (NES_BTN_DOWN, Key::Named(NamedKey::ArrowDown)),
        (NES_BTN_LEFT, Key::Named(NamedKey::ArrowLeft)),
        (NES_BTN_RIGHT, Key::Named(NamedKey::ArrowRight)),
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

/// Read an external iNES (`.nes`) file with a strict `Read::take(1 MiB + 1)` cap (`CWE-400`).
pub fn load_cartridge_from_nes_file(path: &Path) -> Result<Cartridge, NesHostError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_NES_FILE_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_NES_FILE_BYTES {
        return Err(NesHostError::RomTooLarge);
    }
    Ok(Cartridge::from_ines_bytes(&bytes)?)
}

/// Write a `WCIS` v1 input stream to `path` with a strict `4 MiB` cap.
pub fn write_wcis_stream_file(
    recorder: &InputStreamRecorder,
    path: &Path,
) -> Result<u64, NesHostError> {
    let encoded_len = recorder.stream_recorder_encoded_len()?;
    if encoded_len > MAX_WCIS_FILE_BYTES {
        return Err(NesHostError::StreamTooLarge);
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
) -> Result<(InputStreamRecorder, StreamReplayReport), NesHostError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_WCIS_FILE_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_WCIS_FILE_BYTES {
        return Err(NesHostError::StreamTooLarge);
    }
    let recorder = decode_stream_from_bytes(&bytes)?;
    let report = replay_stream_verify(&recorder)?;
    Ok((recorder, report))
}

fn load_rom_source(source: &RomSource) -> Result<(String, Cartridge), NesHostError> {
    match source {
        RomSource::BuiltIn(kind) => {
            let bytes = build_demo_rom(*kind)?;
            let cart = Cartridge::from_ines_bytes(&bytes)?;
            Ok((kind.slug().to_string(), cart))
        }
        RomSource::ExternalNes(path) => {
            let cart = load_cartridge_from_nes_file(path)?;
            let label = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("nes-rom")
                .to_string();
            Ok((label, cart))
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
        "nes-software-window"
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

/// Execute a validated [`NesCliConfig`] with caller-supplied `reader` and `writer`.
pub fn run_nes_session<R: BufRead, W: Write>(
    config: &NesCliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<NesRunSummary, NesHostError> {
    if config.mode == PresentationMode::Window {
        let mut backend = SoftwareWindowBackend::new();
        return run_with_window_backend(config, &mut backend, writer);
    }

    let (rom_label, cartridge) = load_rom_source(&config.rom_source)?;
    let record_cap = if config.record_stream.is_some() {
        Some(MAX_FRAMES as usize)
    } else {
        None
    };

    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let mut stream_digest: Option<u64> = None;

    let mut host = match config.run_mode {
        RunMode::Replay => {
            let path = config
                .replay_stream
                .as_ref()
                .ok_or_else(|| NesHostError::Io("missing --replay-stream path".to_string()))?;
            let (recorder, report) = read_and_verify_wcis_stream_file(path)?;
            stream_digest = Some(report.stream_digest_fnv1a);
            let mut h = NesShellHost::new(rom_label, cartridge, config.sample_rate_hz, None)?;
            let limit = (MAX_FRAMES as usize).min(recorder.stream_recorder_len());
            for entry in recorder.stream_recorder_frames().iter().take(limit) {
                h.step_with_input_frame(&entry.frame)?;
                if h.close_requested() {
                    break;
                }
            }
            h
        }
        RunMode::Demo => {
            let mut h = NesShellHost::new(rom_label, cartridge, config.sample_rate_hz, record_cap)?;
            for frame_idx in 0..u64::from(config.frames) {
                let pad = demo_pad_pattern(frame_idx);
                let events = pad_mask_to_window_events(pad, false);
                let now_ns = frame_idx.saturating_mul(interval_ns);
                h.step_with_window_events(&events, now_ns)?;
            }
            h
        }
        RunMode::Run => {
            let mut h = NesShellHost::new(rom_label, cartridge, config.sample_rate_hz, record_cap)?;
            for frame_idx in 0..u64::from(config.frames) {
                let now_ns = frame_idx.saturating_mul(interval_ns);
                h.step_with_window_events(&[], now_ns)?;
            }
            h
        }
        RunMode::Scripted => {
            let mut h = NesShellHost::new(rom_label, cartridge, config.sample_rate_hz, record_cap)?;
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
    let _ = &mut host;
    Ok(summary)
}

/// Execute [`NesCliConfig`] against any [`window_core::WindowBackend`] (`--mode window`).
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &NesCliConfig,
    backend: &mut B,
    writer: &mut W,
) -> Result<NesRunSummary, NesHostError> {
    if config.run_mode != RunMode::Run {
        return Err(NesHostError::InvalidScriptCommand(
            "window mode only supports standard run mode".to_string(),
        ));
    }

    let (rom_label, cartridge) = load_rom_source(&config.rom_source)?;
    let window = WindowBuilder::new()
        .title(format!("play-nes: {rom_label}"))
        .initial_size(LogicalSize::new(256.0, 240.0))
        .build_with(backend)?;

    let mut host = NesShellHost::new(rom_label, cartridge, config.sample_rate_hz, None)?;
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

fn emit_summary_output<W: Write>(summary: &NesRunSummary, writer: &mut W) -> io::Result<()> {
    if let Some(ascii) = summary.final_ascii.as_deref() {
        write_locked_safe(writer, ascii)?;
        write_locked_safe(writer, "\n")?;
    }
    if let Some(meter) = summary.audio_meter_line.as_deref() {
        write_locked_safe(writer, meter)?;
    }
    write_locked_safe(writer, &summary.format_report_line())
}

const fn demo_pad_pattern(frame_idx: u64) -> u8 {
    match (frame_idx / 2) % 4 {
        0 => NES_BTN_RIGHT,
        1 => NES_BTN_RIGHT | NES_BTN_A,
        2 => NES_BTN_DOWN | NES_BTN_B,
        _ => NES_BTN_LEFT | NES_BTN_SELECT,
    }
}

fn run_scripted_commands<R: BufRead>(
    host: &mut NesShellHost,
    script_src: &str,
    reader: &mut R,
    interval_ns: u64,
) -> Result<(), NesHostError> {
    let mut pad_mask = 0u8;
    let mut frames_executed = 0u32;
    let mut cmd_count = 0usize;

    if script_src == "-" {
        while let Some(line) =
            read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)?
        {
            cmd_count += 1;
            if cmd_count > MAX_SCRIPT_COMMANDS {
                return Err(NesHostError::TooManyScriptCommands);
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
                return Err(NesHostError::TooManyScriptCommands);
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
    host: &mut NesShellHost,
    cmd: NesScriptCommand,
    pad_mask: &mut u8,
    frames_executed: &mut u32,
    interval_ns: u64,
) -> Result<bool, NesHostError> {
    match cmd {
        NesScriptCommand::Pad(m) => {
            *pad_mask = m;
            host.set_pad1_mask(*pad_mask);
            Ok(false)
        }
        NesScriptCommand::Press(m) => {
            *pad_mask |= m;
            host.set_pad1_mask(*pad_mask);
            Ok(false)
        }
        NesScriptCommand::Release(m) => {
            *pad_mask &= !m;
            host.set_pad1_mask(*pad_mask);
            Ok(false)
        }
        NesScriptCommand::Reset => {
            host.reset_console()?;
            Ok(false)
        }
        NesScriptCommand::Step(n) => {
            let next_total = frames_executed
                .checked_add(n)
                .ok_or(NesHostError::FramesOutOfRange(MAX_FRAMES))?;
            if next_total > MAX_FRAMES {
                return Err(NesHostError::FramesOutOfRange(next_total));
            }
            let events = pad_mask_to_window_events(*pad_mask, false);
            for _ in 0..n {
                let now_ns = u64::from(*frames_executed).saturating_mul(interval_ns);
                host.step_with_window_events(&events, now_ns)?;
                *frames_executed = frames_executed.saturating_add(1);
            }
            Ok(false)
        }
        NesScriptCommand::Quit => Ok(true),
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
            let _ = write_locked_safe(stderr, &format!("play-nes: {err}\n"));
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
        CliAction::Run(config) => match run_nes_session(&config, reader, stdout) {
            Ok(_) => 0,
            Err(err) => {
                let _ = write_locked_safe(stderr, &format!("play-nes: {err}\n"));
                1
            }
        },
    }
}

/// Zero-allocation 6502 instruction + console bus step.
///
/// Mirrors [`NesConsoleBus::bus_step_instruction`] without calling
/// `Mos6502Simulator::step()` (which clones 128 KiB of `StepTrace` memory
/// snapshots per instruction).
fn step_bus_instruction_zero_alloc(
    bus: &mut NesConsoleBus,
) -> Result<ConsoleInstructionOutcome, NesApuMapperError> {
    if bus.cpu.halted {
        return Err(NesApuMapperError::CpuBridgeError {
            reason: "CPU is halted",
        });
    }

    let mut peek_pc = bus.cpu.pc;
    let decoded = fetch_decode(&bus.cpu.mem, &mut peek_pc, bus.cpu.x, bus.cpu.y).map_err(|_| {
        NesApuMapperError::CpuBridgeError {
            reason: "unknown 6502 opcode",
        }
    })?;

    let is_mem_operand = !matches!(
        decoded.mode,
        AddrMode::Imp | AddrMode::Acc | AddrMode::Imm | AddrMode::Rel
    );

    if is_mem_operand && is_memory_read_mnemonic(decoded.mnemonic) {
        if let Some(addr) = decoded.addr {
            let val = bus.bus_cpu_read(addr);
            bus.cpu.mem.write_byte(addr as usize, val);
        }
    }

    bus.cpu.pc = peek_pc;
    let _ = execute(&mut bus.cpu, &decoded);

    for s_off in 0x0100u16..=0x01FFu16 {
        let b = bus.cpu.mem.read_byte(s_off as usize);
        if bus.read_ram(s_off) != b {
            bus.write_ram(s_off, b);
        }
    }

    let mut oam_dma_stall_cycles = 0u16;
    if is_mem_operand && is_memory_write_mnemonic(decoded.mnemonic) {
        if let Some(addr) = decoded.addr {
            let val = bus.cpu.mem.read_byte(addr as usize);
            if addr == 0x4014 {
                oam_dma_stall_cycles = bus.bus_oam_dma(val)?;
            } else {
                bus.bus_cpu_write(addr, val);
                if addr >= 0x8000 {
                    bus.bus_sync_prg_view();
                }
            }
        }
    }

    let base_cycles = base_instruction_cycles(decoded.mode, decoded.mnemonic) as u32;
    let step_cycles = base_cycles.saturating_add(u32::from(oam_dma_stall_cycles));
    let step_rep = bus.bus_step_cpu_cycles(step_cycles)?;
    let mut cpu_cycles = step_rep.cpu_cycles_executed;
    let mut ppu_dots = step_rep.ppu_dots_executed;
    let mut dmc_dma_stall_cycles = step_rep.dmc_dma_stall_cycles;

    let mut nmi_dispatched = false;
    let mut irq_dispatched = false;

    if bus.ppu.ppu_take_nmi() && !bus.cpu.halted {
        let _ = bus.bus_trigger_nmi()?;
        nmi_dispatched = true;
        let int_rep = bus.bus_step_cpu_cycles(7)?;
        cpu_cycles = cpu_cycles.saturating_add(int_rep.cpu_cycles_executed);
        ppu_dots = ppu_dots.saturating_add(int_rep.ppu_dots_executed);
        dmc_dma_stall_cycles = dmc_dma_stall_cycles.saturating_add(int_rep.dmc_dma_stall_cycles);
    } else if !bus.cpu.flag_i && bus.bus_irq_pending() && !bus.cpu.halted {
        let _ = bus.bus_trigger_irq()?;
        irq_dispatched = true;
        let int_rep = bus.bus_step_cpu_cycles(7)?;
        cpu_cycles = cpu_cycles.saturating_add(int_rep.cpu_cycles_executed);
        ppu_dots = ppu_dots.saturating_add(int_rep.ppu_dots_executed);
        dmc_dma_stall_cycles = dmc_dma_stall_cycles.saturating_add(int_rep.dmc_dma_stall_cycles);
    }

    Ok(ConsoleInstructionOutcome {
        cpu_cycles,
        ppu_dots,
        oam_dma_stall_cycles,
        dmc_dma_stall_cycles,
        nmi_dispatched,
        irq_dispatched,
    })
}

const fn is_memory_read_mnemonic(mnemonic: &str) -> bool {
    matches!(
        mnemonic.as_bytes(),
        b"LDA"
            | b"LDX"
            | b"LDY"
            | b"BIT"
            | b"CMP"
            | b"CPX"
            | b"CPY"
            | b"ADC"
            | b"SBC"
            | b"AND"
            | b"ORA"
            | b"EOR"
            | b"ASL"
            | b"LSR"
            | b"ROL"
            | b"ROR"
            | b"INC"
            | b"DEC"
    )
}

const fn is_memory_write_mnemonic(mnemonic: &str) -> bool {
    matches!(
        mnemonic.as_bytes(),
        b"STA" | b"STX" | b"STY" | b"ASL" | b"LSR" | b"ROL" | b"ROR" | b"INC" | b"DEC"
    )
}

const fn base_instruction_cycles(mode: AddrMode, mnemonic: &str) -> u16 {
    if matches!(mnemonic.as_bytes(), b"JSR" | b"RTS" | b"RTI") {
        return 6;
    }
    if matches!(mnemonic.as_bytes(), b"PHA" | b"PHP") {
        return 3;
    }
    if matches!(mnemonic.as_bytes(), b"PLA" | b"PLP") {
        return 4;
    }
    if matches!(mnemonic.as_bytes(), b"JMP") {
        return match mode {
            AddrMode::Ind => 5,
            _ => 3,
        };
    }
    let rmw = matches!(
        mnemonic.as_bytes(),
        b"ASL" | b"LSR" | b"ROL" | b"ROR" | b"INC" | b"DEC"
    );
    match mode {
        AddrMode::Imp | AddrMode::Acc | AddrMode::Imm | AddrMode::Rel => 2,
        AddrMode::Zp => {
            if rmw {
                5
            } else {
                3
            }
        }
        AddrMode::Zpx | AddrMode::Zpy | AddrMode::Abs => {
            if rmw {
                6
            } else {
                4
            }
        }
        AddrMode::Abx | AddrMode::Aby => {
            if rmw {
                7
            } else {
                4
            }
        }
        AddrMode::Inx => 6,
        AddrMode::Iny => 5,
        AddrMode::Ind => 5,
    }
}
