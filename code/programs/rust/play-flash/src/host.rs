//! Atomic `FlashShellHost`, `UI11b` cadence/stream integration, `window-core` session host, and `MUS08` audio metering.

use std::fmt;
use std::fs::File;
use std::io::{BufRead, Write};
use std::path::Path;

use audio_mixer_realtime::PcmRingBuffer;
use flash_player_host::{
    compute_pcm_digest_hex, ElementState, FlashHostSession, FlashPlayer, FlashPlayerConfig,
    FsCommandOutcome, Key, LogicalSize, ModifiersState, NamedKey, PatchKind, PatchOp, PatchSummary,
    PlayerHostError, PlayerTickSummary, PointerButton, SecurityAuditEvent, Window,
    WindowAttributes, WindowBackend, WindowError, WindowEvent, WindowId,
};
use paint_instructions::PaintScene;
use swf_conformance_corpus::{CorpusError, CorpusId, CorpusRunner};
use window_cadence_input::{
    decode_stream_from_bytes, encode_stream_into, replay_stream_verify, CadenceConfig,
    CadenceInputError, CadenceScheduler, CadenceStepOutput, DeadzoneConfig, InputNormalizer,
    InputStreamFrame, InputStreamHeader, InputStreamRecorder, RawInputSample, RefreshRate,
    AXIS_POINTER_POS_X, AXIS_POINTER_POS_Y, DEFAULT_POINTER_POS_SCALE, HARD_MAX_DELTA_NS,
    MAX_POINTER_COORD as CADENCE_MAX_POINTER_COORD, MAX_STREAM_FRAMES,
};
use window_core::{BrowserCanvasRenderTarget, MountTarget, PhysicalSize, RenderTarget};

use crate::cli::{
    help_text, parse_single_script_command, read_bounded_file, read_line_bounded, BoundedReadError,
    CliConfig, CliError, RunAction, ScriptCommand, ShellMode, MAX_INPUT_LINE_BYTES,
    MAX_POINTER_COORD, MAX_STREAM_FILE_BYTES, MAX_SWF_FILE_BYTES,
};
use crate::renderer::{build_audio_meter, render_ascii_frame, AudioMeterSnapshot, RendererError};

/// Type alias naming the `UI11b` deterministic cadence scheduler used by [`FlashShellHost`].
pub type FrameCadenceScheduler = CadenceScheduler;

/// Maximum `WindowEvent` items accepted in a single [`FlashShellHost::step_with_window_events`] batch.
pub const MAX_EVENT_BATCH: usize = 256;

/// Maximum invalid consecutive lines allowed in interactive mode before aborting.
pub const MAX_INTERACTIVE_INVALID_ATTEMPTS: usize = 1_024;

/// Maximum PCM16 samples retained in the ring buffer (`4096` samples).
pub const AUDIO_RING_CAPACITY: usize = 4_096;

/// Default capacity of pre-allocated patch scratch buffer (`4096` ops).
const PATCH_SCRATCH_CAPACITY: usize = 4_096;

/// Default capacity of pre-allocated `InputStreamRecorder` (`4096` frames).
const DEFAULT_STREAM_RECORDER_CAPACITY: usize = 4_096;

/// Maximum stage pixel dimension accepted in `WindowEvent::Resized` (`1..=16384`).
const MAX_WINDOW_DIM_PX: f64 = 16_384.0;

/// Button action bit slot used when encoding primary pointer state in `WCIS` streams.
const POINTER_PRIMARY_BUTTON_BIT: u64 = 1_u64 << 32;

/// Unified runtime error type for `play-flash`.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellError {
    /// CLI flag or command syntax error.
    Cli(CliError),
    /// Bounded file or stream reading error.
    Read(BoundedReadError),
    /// Underlying `flash-player-host` (`SWF07`) error.
    Player(PlayerHostError),
    /// `swf-conformance-corpus` (`SWF08`) error.
    Corpus(CorpusError),
    /// `window-cadence-input` (`UI11b`) error.
    Cadence(CadenceInputError),
    /// `window-core` (`UI11`) backend error.
    Window(WindowError),
    /// ASCII scene lowering or rendering error.
    Renderer(RendererError),
    /// Non-finite or out-of-range pointer/scroll coordinate rejected (`CWE-20`).
    NonFiniteCoordinate,
    /// Invalid window resize bounds (`1..=16384`) rejected (`CWE-20`).
    InvalidStageDimension,
    /// Window event batch exceeded [`MAX_EVENT_BATCH`] (`256`, `CWE-400`).
    EventBatchTooLarge {
        /// Submitted event count.
        len: usize,
        /// Configured batch ceiling.
        max: usize,
    },
    /// Frame delta exceeded `HARD_MAX_DELTA_NS`.
    InvalidDeltaNs(u64),
    /// Checked integer arithmetic overflow.
    ArithmeticOverflow,
    /// Encoded `WCIS` stream exceeded [`MAX_STREAM_FILE_BYTES`] (`4 MiB`).
    StreamFileTooLarge {
        /// Encoded byte size.
        len: usize,
        /// Configured ceiling.
        limit: usize,
    },
    /// Too many consecutive invalid interactive commands.
    TooManyInvalidAttempts {
        /// Configured retry ceiling.
        limit: usize,
    },
    /// Output pipe closed cleanly by downstream reader (`BrokenPipe`).
    BrokenPipe,
    /// Output stream write failure.
    IoWrite(String),
}

impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cli(e) => write!(f, "{e}"),
            Self::Read(e) => write!(f, "{e}"),
            Self::Player(e) => write!(f, "{e}"),
            Self::Corpus(e) => write!(f, "{e}"),
            Self::Cadence(e) => write!(f, "{e}"),
            Self::Window(e) => write!(f, "{e}"),
            Self::Renderer(e) => write!(f, "{e}"),
            Self::NonFiniteCoordinate => {
                write!(f, "non-finite or out-of-range coordinate rejected")
            }
            Self::InvalidStageDimension => {
                write!(f, "window resize dimensions must be in 1..=16384")
            }
            Self::EventBatchTooLarge { len, max } => {
                write!(f, "window event batch length {len} exceeds {max}")
            }
            Self::InvalidDeltaNs(dt) => {
                write!(f, "delta {dt} ns exceeds HARD_MAX_DELTA_NS")
            }
            Self::ArithmeticOverflow => write!(f, "checked integer arithmetic overflow"),
            Self::StreamFileTooLarge { len, limit } => {
                write!(f, "encoded stream length {len} exceeds {limit} bytes")
            }
            Self::TooManyInvalidAttempts { limit } => {
                write!(
                    f,
                    "exceeded {limit} consecutive invalid interactive commands"
                )
            }
            Self::BrokenPipe => write!(f, "broken output pipe"),
            Self::IoWrite(msg) => write!(f, "output write error: {msg}"),
        }
    }
}

impl std::error::Error for ShellError {}

impl From<CliError> for ShellError {
    fn from(e: CliError) -> Self {
        Self::Cli(e)
    }
}

impl From<BoundedReadError> for ShellError {
    fn from(e: BoundedReadError) -> Self {
        Self::Read(e)
    }
}

impl From<PlayerHostError> for ShellError {
    fn from(e: PlayerHostError) -> Self {
        Self::Player(e)
    }
}

impl From<CorpusError> for ShellError {
    fn from(e: CorpusError) -> Self {
        Self::Corpus(e)
    }
}

impl From<CadenceInputError> for ShellError {
    fn from(e: CadenceInputError) -> Self {
        Self::Cadence(e)
    }
}

impl From<WindowError> for ShellError {
    fn from(e: WindowError) -> Self {
        Self::Window(e)
    }
}

impl From<RendererError> for ShellError {
    fn from(e: RendererError) -> Self {
        Self::Renderer(e)
    }
}

/// Summary returned by a single atomic [`FlashShellHost::step_with_window_events`] call.
#[derive(Debug, Clone, PartialEq)]
pub struct HostStepReport {
    /// 1-based host step index.
    pub step_index: u64,
    /// `SWF07` player tick summary.
    pub player_tick: PlayerTickSummary,
    /// `UI11b` cadence step telemetry.
    pub cadence: CadenceStepOutput,
    /// Lowercase hex SHA-256 digest of the lowered `PaintScene`.
    pub scene_digest_hex: String,
    /// Optional mono PCM16 audio meter snapshot for this step.
    pub audio_meter: Option<AudioMeterSnapshot>,
    /// True if a `CloseRequested` or `Destroyed` event closed the session.
    pub close_requested: bool,
}

/// Summary returned by [`run_with_io`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellRunSummary {
    /// Action executed by this invocation.
    pub action: RunAction,
    /// Total frames stepped during the run.
    pub frames_stepped: u64,
    /// Final scene SHA-256 digest, if at least one movie step ran.
    pub final_scene_digest_hex: Option<String>,
    /// Number of security audit events captured.
    pub audit_event_count: usize,
    /// Number of `SWF08` positive corpus cases verified (for `--verify-corpus`).
    pub corpus_cases_verified: usize,
    /// Number of `SWF08` adversarial cases verified (for `--verify-corpus`).
    pub adversarial_cases_verified: usize,
}

/// Compact playable Flash shell host uniting `FlashPlayer`, `FrameCadenceScheduler`,
/// `InputStreamRecorder`, and a heap-backed `PcmRingBuffer<4096>`.
pub struct FlashShellHost {
    player: Box<FlashPlayer>,
    scheduler: FrameCadenceScheduler,
    normalizer: InputNormalizer,
    recorder: InputStreamRecorder,
    audio_ring: Box<PcmRingBuffer<AUDIO_RING_CAPACITY>>,
    patch_scratch: Vec<PatchOp>,
    audio_scratch: Vec<i16>,
    close_requested: bool,
    step_count: u64,
    elapsed_ns: u64,
    last_pointer_x: f64,
    last_pointer_y: f64,
    pointer_buttons_mask: u16,
    audio_enabled: bool,
    last_audio_sample_count: usize,
    last_audio_digest_hex: Option<String>,
    last_tick: Option<PlayerTickSummary>,
    last_cadence: Option<CadenceStepOutput>,
}

// Enforce the <= 8 KiB stack footprint invariant at compile time.
const _: () = assert!(std::mem::size_of::<FlashShellHost>() <= 8 * 1024);

impl FlashShellHost {
    /// Constructs a [`FlashShellHost`] from validated SWF bytes, target FPS (`1..=240`), and audio flag.
    pub fn from_swf_bytes(
        swf_bytes: &[u8],
        fps: u16,
        audio_enabled: bool,
    ) -> Result<Self, ShellError> {
        let player = Box::new(FlashPlayer::player_from_swf_bytes(
            swf_bytes,
            FlashPlayerConfig::cfg_standard(),
        )?);
        let refresh = match fps {
            60 => RefreshRate::Hz60,
            120 => RefreshRate::Hz120,
            240 => RefreshRate::Hz240,
            other => RefreshRate::CustomHz(other),
        };
        let cadence_cfg = CadenceConfig::cadence_config_from_refresh(refresh)?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;
        let deadzone = DeadzoneConfig::deadzone_default();
        let normalizer = InputNormalizer::normalizer_new(0, deadzone)?;
        let header = InputStreamHeader::stream_header_new(&cadence_cfg, deadzone, 0)?;
        let recorder = InputStreamRecorder::stream_recorder_with_capacity(
            header,
            DEFAULT_STREAM_RECORDER_CAPACITY,
        )?;

        Ok(Self {
            player,
            scheduler,
            normalizer,
            recorder,
            audio_ring: Box::new(PcmRingBuffer::empty()),
            patch_scratch: vec![
                PatchOp {
                    kind: PatchKind::Added,
                    old_index: 0,
                    new_index: 0,
                };
                PATCH_SCRATCH_CAPACITY
            ],
            audio_scratch: vec![0_i16; AUDIO_RING_CAPACITY],
            close_requested: false,
            step_count: 0,
            elapsed_ns: 0,
            last_pointer_x: 0.0,
            last_pointer_y: 0.0,
            pointer_buttons_mask: 0,
            audio_enabled,
            last_audio_sample_count: 0,
            last_audio_digest_hex: None,
            last_tick: None,
            last_cadence: None,
        })
    }

    /// Borrows the underlying [`FlashPlayer`].
    #[must_use]
    pub fn player(&self) -> &FlashPlayer {
        &self.player
    }

    /// Borrows the underlying [`FrameCadenceScheduler`].
    #[must_use]
    pub fn scheduler(&self) -> &FrameCadenceScheduler {
        &self.scheduler
    }

    /// Borrows the underlying [`InputStreamRecorder`].
    #[must_use]
    pub fn recorder(&self) -> &InputStreamRecorder {
        &self.recorder
    }

    /// Borrows the `PcmRingBuffer<4096>` audio staging ring.
    #[must_use]
    pub fn audio_ring(&self) -> &PcmRingBuffer<AUDIO_RING_CAPACITY> {
        &self.audio_ring
    }

    /// Returns `true` if a `CloseRequested`, `Destroyed`, or `quit` was committed.
    #[must_use]
    pub fn close_requested(&self) -> bool {
        self.close_requested
    }

    /// Marks the session closed (used by scripted/interactive `quit`).
    pub fn request_close(&mut self) {
        self.close_requested = true;
    }

    /// Returns the number of committed host steps.
    #[must_use]
    pub fn step_count(&self) -> u64 {
        self.step_count
    }

    /// Returns the nominal single-frame duration in nanoseconds for this host's cadence.
    pub fn nominal_dt_ns(&self) -> Result<u64, ShellError> {
        Ok(self
            .scheduler
            .scheduler_config()
            .cadence_frame_interval_ns()?)
    }

    /// Borrows the active `PaintScene` from [`FlashPlayer`].
    #[must_use]
    pub fn last_scene(&self) -> &PaintScene {
        self.player.player_last_scene()
    }

    /// Borrows captured `SecurityAuditEvent` records.
    #[must_use]
    pub fn audit_events(&self) -> &[SecurityAuditEvent] {
        self.player.player_audit_events()
    }

    /// Dispatches `fscommand(command, args)` strictly through `FlashPlayer::player_dispatch_fscommand` (CWE-78).
    pub fn dispatch_fscommand(&mut self, command: &str, args: &str) -> FsCommandOutcome {
        self.player.player_dispatch_fscommand(command, args)
    }

    /// Validates and records `getURL` / `navigateToURL` strictly through `FlashPlayer::player_navigate_url` (CWE-94).
    pub fn navigate_url(&mut self, raw_uri: &str, target: &str) -> Result<String, ShellError> {
        let clean = self.player.player_navigate_url(raw_uri, target)?;
        Ok(clean.to_string())
    }

    /// Atomically validates an entire batch of [`WindowEvent`]s and advances `FrameCadenceScheduler`,
    /// `InputStreamRecorder`, and `FlashPlayer` by `dt_ns`.
    ///
    /// On ANY validation or execution error, `close_requested`, `FrameCadenceScheduler`,
    /// `InputStreamRecorder`, and `FlashPlayer` remain unchanged.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        dt_ns: u64,
    ) -> Result<HostStepReport, ShellError> {
        if events.len() > MAX_EVENT_BATCH {
            return Err(ShellError::EventBatchTooLarge {
                len: events.len(),
                max: MAX_EVENT_BATCH,
            });
        }
        if dt_ns > HARD_MAX_DELTA_NS {
            return Err(ShellError::InvalidDeltaNs(dt_ns));
        }

        // 1. Validate EVERY event in the batch before mutating any state.
        validate_window_event_batch(events)?;

        let next_elapsed_ns = self
            .elapsed_ns
            .checked_add(dt_ns)
            .ok_or(ShellError::ArithmeticOverflow)?;
        let next_step_index = self
            .step_count
            .checked_add(1)
            .ok_or(ShellError::ArithmeticOverflow)?;

        // 2. Compute candidate cadence, input normalization, and WCIS frame on local clones.
        let mut cand_scheduler = self.scheduler;
        let cadence_out = cand_scheduler.scheduler_advance_delta(dt_ns)?;

        let mut cand_normalizer = self.normalizer.clone();
        let mut cand_px = self.last_pointer_x;
        let mut cand_py = self.last_pointer_y;
        let mut cand_buttons = self.pointer_buttons_mask;
        let mut cand_close = false;
        let mut samples = Vec::with_capacity(events.len());

        for (idx, ev) in events.iter().enumerate() {
            let sample_ns = next_elapsed_ns
                .checked_add(idx as u64)
                .ok_or(ShellError::ArithmeticOverflow)?;
            match ev {
                WindowEvent::PointerMoved { x, y, .. } => {
                    cand_px = *x;
                    cand_py = *y;
                    samples.push(RawInputSample::sample_pointer(
                        sample_ns,
                        0,
                        clamp_cadence_coord(*x),
                        clamp_cadence_coord(*y),
                        0.0,
                        0.0,
                        cand_buttons,
                    ));
                }
                WindowEvent::PointerButton { button, state, .. } => {
                    let bit = pointer_button_mask(*button);
                    match state {
                        ElementState::Pressed => cand_buttons |= bit,
                        ElementState::Released => cand_buttons &= !bit,
                    }
                    samples.push(RawInputSample::sample_pointer(
                        sample_ns,
                        0,
                        clamp_cadence_coord(cand_px),
                        clamp_cadence_coord(cand_py),
                        0.0,
                        0.0,
                        cand_buttons,
                    ));
                }
                WindowEvent::Key {
                    key,
                    state,
                    modifiers,
                    ..
                } => {
                    let scancode = key_to_scancode(key);
                    samples.push(RawInputSample::sample_keyboard(
                        sample_ns, 0, scancode, *state, *modifiers,
                    ));
                }
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed { .. } => {
                    cand_close = true;
                }
                _ => {}
            }
        }

        let game_frame = cand_normalizer.normalizer_process_batch(next_step_index, &samples)?;
        let stream_frame = InputStreamFrame::stream_frame_new(
            game_frame,
            cadence_out.sim_ticks_to_run,
            cadence_out.should_present,
            cadence_out.spiral_clamped,
        )?;

        if self.recorder.stream_recorder_is_full()
            || self.recorder.stream_recorder_len() >= MAX_STREAM_FRAMES
        {
            return Err(ShellError::Cadence(CadenceInputError::StreamFull));
        }

        // 3. Snapshot Stage before event dispatch and step FlashPlayer.
        //    Defer CloseRequested/Destroyed until after `player_step_with_clock` succeeds
        //    so a failing step never leaks `player.close_requested = true` or Stage mutations.
        let saved_stage = self.player.player_stage().clone();
        for ev in events {
            if !matches!(
                ev,
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed { .. }
            ) {
                if let Err(err) = self.player.player_dispatch_window_event(ev) {
                    *self.player.player_stage_mut() = saved_stage;
                    return Err(err.into());
                }
            }
        }

        let fps = self.player.player_frame_rate_fps().max(1.0);
        let samples_per_frame = ((self.player.player_audio().engine_output_sample_rate_hz() as f64
            / fps)
            .round() as usize)
            .clamp(1, self.audio_scratch.len());

        let step_result = if self.audio_enabled {
            self.player.player_step_with_clock(
                dt_ns,
                &mut self.patch_scratch,
                Some(&mut self.audio_scratch[..samples_per_frame]),
            )
        } else {
            self.player
                .player_step_with_clock(dt_ns, &mut self.patch_scratch, None)
        };
        let player_tick = match step_result {
            Ok(tick) => tick,
            Err(err) => {
                *self.player.player_stage_mut() = saved_stage;
                return Err(err.into());
            }
        };

        // 4. Commit all remaining state atomically.
        for ev in events {
            if matches!(
                ev,
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed { .. }
            ) {
                let _ = self.player.player_dispatch_window_event(ev)?;
            }
        }

        self.scheduler = cand_scheduler;
        self.normalizer = cand_normalizer;
        self.recorder.stream_recorder_push(stream_frame)?;
        if cand_close {
            self.close_requested = true;
        }
        self.step_count = next_step_index;
        self.elapsed_ns = next_elapsed_ns;
        self.last_pointer_x = cand_px;
        self.last_pointer_y = cand_py;
        self.pointer_buttons_mask = cand_buttons;
        self.last_tick = Some(player_tick);
        self.last_cadence = Some(cadence_out);

        let audio_meter = if self.audio_enabled {
            let rendered = player_tick
                .audio_samples_rendered
                .min(self.audio_scratch.len());
            let slice = &self.audio_scratch[..rendered];
            push_ring_overwrite(&mut self.audio_ring, slice)?;
            let pcm_hex = compute_pcm_digest_hex(slice);
            self.last_audio_sample_count = rendered;
            self.last_audio_digest_hex = Some(pcm_hex.clone());
            Some(build_audio_meter(slice, pcm_hex))
        } else {
            self.last_audio_sample_count = 0;
            self.last_audio_digest_hex = None;
            None
        };

        let scene_digest_hex = self.player.player_scene_digest_hex();

        Ok(HostStepReport {
            step_index: next_step_index,
            player_tick,
            cadence: cadence_out,
            scene_digest_hex,
            audio_meter,
            close_requested: self.close_requested,
        })
    }

    /// Encodes the recorded `UI11b` stream into bytes, enforcing [`MAX_STREAM_FILE_BYTES`] (`4 MiB`).
    pub fn encode_recorded_stream(&self) -> Result<Vec<u8>, ShellError> {
        let len = self.recorder.stream_recorder_encoded_len()?;
        if len > MAX_STREAM_FILE_BYTES {
            return Err(ShellError::StreamFileTooLarge {
                len,
                limit: MAX_STREAM_FILE_BYTES,
            });
        }
        let mut buf = vec![0_u8; len];
        let written = encode_stream_into(&self.recorder, &mut buf)?;
        buf.truncate(written);
        Ok(buf)
    }

    /// Writes the recorded `UI11b` stream to `path` (bounded `<= 4 MiB`).
    pub fn write_recorded_stream(&self, path: &Path) -> Result<usize, ShellError> {
        let bytes = self.encode_recorded_stream()?;
        let mut file = File::create(path).map_err(|e| ShellError::IoWrite(e.to_string()))?;
        file.write_all(&bytes)
            .map_err(|e| ShellError::IoWrite(e.to_string()))?;
        file.flush()
            .map_err(|e| ShellError::IoWrite(e.to_string()))?;
        Ok(bytes.len())
    }
}

fn validate_window_event_batch(events: &[WindowEvent]) -> Result<(), ShellError> {
    for ev in events {
        match ev {
            WindowEvent::PointerMoved { x, y, .. } => {
                if !x.is_finite()
                    || !y.is_finite()
                    || x.abs() > MAX_POINTER_COORD
                    || y.abs() > MAX_POINTER_COORD
                {
                    return Err(ShellError::NonFiniteCoordinate);
                }
            }
            WindowEvent::Scroll {
                delta_x, delta_y, ..
            } => {
                if !delta_x.is_finite()
                    || !delta_y.is_finite()
                    || delta_x.abs() > MAX_POINTER_COORD
                    || delta_y.abs() > MAX_POINTER_COORD
                {
                    return Err(ShellError::NonFiniteCoordinate);
                }
            }
            WindowEvent::Resized {
                logical_size,
                physical_size,
                scale_factor,
                ..
            } if !logical_size.width.is_finite()
                || !logical_size.height.is_finite()
                || logical_size.width < 1.0
                || logical_size.width > MAX_WINDOW_DIM_PX
                || logical_size.height < 1.0
                || logical_size.height > MAX_WINDOW_DIM_PX
                || physical_size.width == 0
                || physical_size.height == 0
                || f64::from(physical_size.width) > MAX_WINDOW_DIM_PX
                || f64::from(physical_size.height) > MAX_WINDOW_DIM_PX
                || !scale_factor.is_finite()
                || *scale_factor <= 0.0 =>
            {
                return Err(ShellError::InvalidStageDimension);
            }
            _ => {}
        }
    }
    Ok(())
}

fn clamp_cadence_coord(v: f64) -> f64 {
    v.clamp(-CADENCE_MAX_POINTER_COORD, CADENCE_MAX_POINTER_COORD)
}

fn pointer_button_mask(button: PointerButton) -> u16 {
    match button {
        PointerButton::Primary => 1_u16 << 0,
        PointerButton::Secondary => 1_u16 << 1,
        PointerButton::Middle => 1_u16 << 2,
        PointerButton::Other(n) => 1_u16 << (3 + (n % 12)),
    }
}

fn key_to_scancode(key: &Key) -> u32 {
    match key {
        Key::Named(NamedKey::Escape) => 1,
        Key::Named(NamedKey::Enter) => 28,
        Key::Named(NamedKey::Tab) => 15,
        Key::Named(NamedKey::Backspace) => 14,
        Key::Named(NamedKey::Space) => 57,
        Key::Named(NamedKey::ArrowLeft) => 75,
        Key::Named(NamedKey::ArrowRight) => 77,
        Key::Named(NamedKey::ArrowUp) => 72,
        Key::Named(NamedKey::ArrowDown) => 80,
        Key::Named(NamedKey::Home) => 71,
        Key::Named(NamedKey::End) => 79,
        Key::Named(NamedKey::PageUp) => 73,
        Key::Named(NamedKey::PageDown) => 81,
        Key::Character(s) => s.chars().next().map_or(0, |c| u32::from(c) & 0xFF),
    }
}

fn push_ring_overwrite(
    ring: &mut PcmRingBuffer<AUDIO_RING_CAPACITY>,
    samples: &[i16],
) -> Result<(), ShellError> {
    if samples.len() >= AUDIO_RING_CAPACITY {
        ring.clear();
        let start = samples.len() - AUDIO_RING_CAPACITY;
        let _ = ring
            .push_slice(&samples[start..])
            .map_err(|_| ShellError::ArithmeticOverflow)?;
        return Ok(());
    }
    let free = ring.capacity().saturating_sub(ring.len());
    if samples.len() > free {
        let to_drop = samples.len() - free;
        for _ in 0..to_drop {
            let _ = ring.pop();
        }
    }
    let _ = ring
        .push_slice(samples)
        .map_err(|_| ShellError::ArithmeticOverflow)?;
    Ok(())
}

/// Headless-safe `window-core::Window` implementation backing `--mode window`.
#[derive(Debug, Clone)]
struct HeadlessHostWindow {
    id: WindowId,
    logical_size: LogicalSize,
    physical_size: PhysicalSize,
    scale_factor: f64,
}

impl Window for HeadlessHostWindow {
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
        self.scale_factor
    }

    fn request_redraw(&self) -> Result<(), WindowError> {
        Ok(())
    }

    fn set_title(&self, _title: &str) -> Result<(), WindowError> {
        Ok(())
    }

    fn set_visible(&self, _visible: bool) -> Result<(), WindowError> {
        Ok(())
    }

    fn render_target(&self) -> RenderTarget {
        RenderTarget::BrowserCanvas(BrowserCanvasRenderTarget {
            mount_target: MountTarget::Native,
            logical_size: self.logical_size,
            physical_size: self.physical_size,
            device_pixel_ratio: self.scale_factor,
        })
    }
}

/// Headless-safe `window-core::WindowBackend` implementation for `--mode window`.
#[derive(Debug, Default)]
struct HeadlessWindowBackend {
    next_id: u64,
    pending_events: Vec<WindowEvent>,
}

impl WindowBackend for HeadlessWindowBackend {
    type Window = HeadlessHostWindow;

    fn backend_name(&self) -> &'static str {
        "window-core-headless"
    }

    fn create_window(&mut self, attributes: WindowAttributes) -> Result<Self::Window, WindowError> {
        attributes.validate()?;
        self.next_id = self.next_id.saturating_add(1);
        let id = WindowId(self.next_id);
        let physical_size = attributes.initial_size.to_physical(1.0)?;
        self.pending_events
            .push(WindowEvent::Created { window_id: id });
        self.pending_events
            .push(WindowEvent::RedrawRequested { window_id: id });
        Ok(HeadlessHostWindow {
            id,
            logical_size: attributes.initial_size,
            physical_size,
            scale_factor: 1.0,
        })
    }

    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        Ok(std::mem::take(&mut self.pending_events))
    }
}

/// Executes `play-flash` cleanly against caller-supplied `BufRead` and `Write` streams.
pub fn run_with_io<R: BufRead, W: Write>(
    config: &CliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<ShellRunSummary, ShellError> {
    let action = config.action();
    match action {
        RunAction::Help => {
            write_flushed(writer, help_text())?;
            Ok(ShellRunSummary {
                action,
                frames_stepped: 0,
                final_scene_digest_hex: None,
                audit_event_count: 0,
                corpus_cases_verified: 0,
                adversarial_cases_verified: 0,
            })
        }
        RunAction::VerifyCorpus => run_verify_corpus(writer),
        RunAction::Demo => run_demo(config, writer),
        RunAction::ReplayStream => run_replay_stream(config, writer),
        RunAction::Scripted => run_scripted(config, writer),
        RunAction::Playback => run_playback(config, writer),
        RunAction::Interactive => run_interactive(config, reader, writer),
    }
}

fn load_selected_swf(
    config: &CliConfig,
    default_corpus: CorpusId,
) -> Result<(&'static str, Vec<u8>), ShellError> {
    if let Some(ref path) = config.swf_path {
        let bytes = read_bounded_file(path, MAX_SWF_FILE_BYTES)?;
        Ok(("external-swf", bytes))
    } else {
        let id = config.movie.unwrap_or(default_corpus);
        let bytes = CorpusRunner::runner_build_swf(id)?;
        Ok((id.corpus_id_slug(), bytes))
    }
}

fn run_verify_corpus<W: Write>(writer: &mut W) -> Result<ShellRunSummary, ShellError> {
    let runner = CorpusRunner::runner_new();
    let positives = runner.runner_execute_all()?;
    let adversarials = runner.runner_execute_all_adversarial()?;

    write_flushed(writer, "=== SWF08 CONFORMANCE & ADVERSARIAL CORPUS ===\n")?;
    for case in &positives {
        let last_scene_hex = case
            .headless_report
            .frames
            .last()
            .map_or("<none>", |f| f.scene_digest_hex.as_str());
        let last_pcm_hex = case
            .headless_report
            .frames
            .last()
            .and_then(|f| f.audio_digest_hex.as_deref())
            .unwrap_or("none");
        write_flushed(
            writer,
            &format!(
                "[PASS] {} frames={} verified={} scene_sha256={} pcm_sha256={}\n",
                case.slug,
                case.case_report_frame_count(),
                case.digests_verified,
                last_scene_hex,
                last_pcm_hex
            ),
        )?;
        if !case.case_report_trace().is_empty() {
            write_flushed(
                writer,
                &format!(
                    "  trace: {}\n",
                    case.case_report_trace().replace('\n', " | ")
                ),
            )?;
        }
    }

    for adv in &adversarials {
        write_flushed(
            writer,
            &format!(
                "[BLOCKED] {} ({}) blocked={} detail={}\n",
                adv.slug, adv.cwe, adv.blocked, adv.detail
            ),
        )?;
    }

    Ok(ShellRunSummary {
        action: RunAction::VerifyCorpus,
        frames_stepped: positives
            .iter()
            .map(|c| c.case_report_frame_count() as u64)
            .sum(),
        final_scene_digest_hex: positives
            .last()
            .and_then(|c| c.headless_report.frames.last())
            .map(|f| f.scene_digest_hex.clone()),
        audit_event_count: 0,
        corpus_cases_verified: positives.len(),
        adversarial_cases_verified: adversarials.len(),
    })
}

fn run_demo<W: Write>(config: &CliConfig, writer: &mut W) -> Result<ShellRunSummary, ShellError> {
    write_flushed(writer, "=== PLAY-FLASH DETERMINISTIC DEMO ===\n")?;

    let demo_targets: Vec<CorpusId> = if let Some(id) = config.movie {
        vec![id]
    } else if config.swf_path.is_some() {
        Vec::new()
    } else {
        vec![
            CorpusId::Shapes,
            CorpusId::Timeline,
            CorpusId::Avm1Math,
            CorpusId::StreamingAudio,
        ]
    };

    let mut total_steps = 0_u64;
    let mut final_digest = None;
    let mut total_audits = 0_usize;

    if config.swf_path.is_some() {
        let (label, swf_bytes) = load_selected_swf(config, CorpusId::Shapes)?;
        let (steps, digest, audits) = execute_movie_demo(
            label,
            &swf_bytes,
            config.frames,
            config.fps,
            config.width,
            config.height,
            config.mode,
            true,
            config.record_stream.as_deref(),
            writer,
        )?;
        total_steps += steps;
        final_digest = digest;
        total_audits += audits;
    } else {
        for id in demo_targets {
            let entry = CorpusRunner::runner_entry(id);
            let swf_bytes = CorpusRunner::runner_build_swf(id)?;
            let frame_count = if config.frames_explicit {
                config.frames
            } else {
                entry.frame_count.max(1)
            };
            let (steps, digest, audits) = execute_movie_demo(
                entry.slug,
                &swf_bytes,
                frame_count,
                config.fps,
                config.width,
                config.height,
                config.mode,
                true,
                None,
                writer,
            )?;
            total_steps += steps;
            final_digest = digest;
            total_audits += audits;
        }
    }

    Ok(ShellRunSummary {
        action: RunAction::Demo,
        frames_stepped: total_steps,
        final_scene_digest_hex: final_digest,
        audit_event_count: total_audits,
        corpus_cases_verified: 0,
        adversarial_cases_verified: 0,
    })
}

#[allow(clippy::too_many_arguments)]
fn execute_movie_demo<W: Write>(
    label: &str,
    swf_bytes: &[u8],
    frames: u32,
    fps: u16,
    width: usize,
    height: usize,
    mode: ShellMode,
    audio_meter: bool,
    record_path: Option<&Path>,
    writer: &mut W,
) -> Result<(u64, Option<String>, usize), ShellError> {
    let mut host = FlashShellHost::from_swf_bytes(swf_bytes, fps, audio_meter)?;
    let dt_ns = host.nominal_dt_ns()?;
    let mut final_digest = None;

    for _ in 0..frames {
        let report = host.step_with_window_events(&[], dt_ns)?;
        final_digest = Some(report.scene_digest_hex.clone());
        emit_step_output(
            writer,
            label,
            &host,
            &report,
            mode,
            width,
            height,
            audio_meter,
        )?;
    }

    let trace = host.player().player_trace_output();
    if !trace.is_empty() {
        write_flushed(
            writer,
            &format!("trace({label}): {}\n", trace.replace('\n', " | ")),
        )?;
    }
    if let Some(path) = record_path {
        let written = host.write_recorded_stream(path)?;
        write_flushed(
            writer,
            &format!(
                "recorded UI11b stream: {} ({written} bytes)\n",
                path.display()
            ),
        )?;
    }

    Ok((host.step_count(), final_digest, host.audit_events().len()))
}

fn run_playback<W: Write>(
    config: &CliConfig,
    writer: &mut W,
) -> Result<ShellRunSummary, ShellError> {
    let (label, swf_bytes) = load_selected_swf(config, CorpusId::Shapes)?;

    if config.mode == ShellMode::Window {
        let player =
            FlashPlayer::player_from_swf_bytes(&swf_bytes, FlashPlayerConfig::cfg_standard())?;
        let backend = HeadlessWindowBackend::default();
        let mut session = FlashHostSession::session_create(player, backend, "play-flash")?;
        let target_kind = session.session_window().render_target().kind();
        let logical = session.session_window().logical_size();
        let mut patch_buf = vec![
            PatchOp {
                kind: PatchKind::Added,
                old_index: 0,
                new_index: 0,
            };
            PATCH_SCRATCH_CAPACITY
        ];
        let mut audio_buf = vec![0_i16; AUDIO_RING_CAPACITY];
        let mut audio_ring: Box<PcmRingBuffer<AUDIO_RING_CAPACITY>> =
            Box::new(PcmRingBuffer::empty());
        let dt_ns = u64::from(config.fps).max(1);
        let step_ns = 1_000_000_000_u64 / dt_ns;
        let mut last_digest = None;

        write_flushed(
            writer,
            &format!(
                "=== WINDOW SESSION ({label}, target={target_kind}, size={}x{}) ===\n",
                logical.width, logical.height
            ),
        )?;

        for step_idx in 1..=config.frames {
            let fps = session.session_player().player_frame_rate_fps().max(1.0);
            let samples_per_frame = ((session
                .session_player()
                .player_audio()
                .engine_output_sample_rate_hz() as f64
                / fps)
                .round() as usize)
                .clamp(1, audio_buf.len());
            let tick = if config.audio_meter {
                session.session_pump_and_step(
                    step_ns,
                    &mut patch_buf,
                    Some(&mut audio_buf[..samples_per_frame]),
                )?
            } else {
                session.session_pump_and_step(step_ns, &mut patch_buf, None)?
            };
            let digest = session.session_player().player_scene_digest_hex();
            let hud = format!(
                "{label} | win={target_kind} | f={step_idx}/{} | tl={} | sha={}",
                config.frames,
                tick.timeline_frame,
                short_hex(&digest)
            );
            let ascii = render_ascii_frame(
                session.session_player().player_last_scene(),
                config.width,
                config.height,
                Some(&hud),
            )?;
            write_flushed(writer, &format!("{ascii}\n"))?;
            write_flushed(
                writer,
                &format!(
                    "step={step_idx} timeline={} patch=(+{} ~{} -{}) scene_sha256={digest}\n",
                    tick.timeline_frame,
                    tick.patch_summary.added,
                    tick.patch_summary.modified,
                    tick.patch_summary.removed
                ),
            )?;
            if config.audio_meter {
                let rendered = tick.audio_samples_rendered.min(samples_per_frame);
                let slice = &audio_buf[..rendered];
                push_ring_overwrite(&mut audio_ring, slice)?;
                let pcm_hex = compute_pcm_digest_hex(slice);
                let meter = build_audio_meter(slice, pcm_hex);
                write_flushed(
                    writer,
                    &format!(
                        "  audio {} samples={} peak={:.3} rms={:.3} ring={}/{} pcm_sha256={}\n",
                        meter.meter_bar,
                        meter.sample_count,
                        meter.peak_norm,
                        meter.rms_norm,
                        audio_ring.len(),
                        audio_ring.capacity(),
                        meter.pcm_digest_hex
                    ),
                )?;
            }
            last_digest = Some(digest);
        }

        return Ok(ShellRunSummary {
            action: RunAction::Playback,
            frames_stepped: u64::from(config.frames),
            final_scene_digest_hex: last_digest,
            audit_event_count: session.session_player().player_audit_events().len(),
            corpus_cases_verified: 0,
            adversarial_cases_verified: 0,
        });
    }

    let (steps, digest, audits) = execute_movie_demo(
        label,
        &swf_bytes,
        config.frames,
        config.fps,
        config.width,
        config.height,
        config.mode,
        config.audio_meter,
        config.record_stream.as_deref(),
        writer,
    )?;

    Ok(ShellRunSummary {
        action: RunAction::Playback,
        frames_stepped: steps,
        final_scene_digest_hex: digest,
        audit_event_count: audits,
        corpus_cases_verified: 0,
        adversarial_cases_verified: 0,
    })
}

fn run_scripted<W: Write>(
    config: &CliConfig,
    writer: &mut W,
) -> Result<ShellRunSummary, ShellError> {
    let (label, swf_bytes) = load_selected_swf(config, CorpusId::Buttons)?;
    let mut host = FlashShellHost::from_swf_bytes(&swf_bytes, config.fps, config.audio_meter)?;
    let cmds = config.scripted.as_deref().unwrap_or(&[]);

    for cmd in cmds {
        if let Some(report) = execute_command(&mut host, cmd)? {
            emit_step_output(
                writer,
                label,
                &host,
                &report,
                config.mode,
                config.width,
                config.height,
                config.audio_meter,
            )?;
        }
        if host.close_requested() {
            break;
        }
    }

    emit_audit_and_trace(writer, label, &host)?;
    if let Some(ref path) = config.record_stream {
        let written = host.write_recorded_stream(path)?;
        write_flushed(
            writer,
            &format!(
                "recorded UI11b stream: {} ({written} bytes)\n",
                path.display()
            ),
        )?;
    }

    let final_digest = if host.step_count() > 0 {
        Some(host.player().player_scene_digest_hex())
    } else {
        None
    };

    Ok(ShellRunSummary {
        action: RunAction::Scripted,
        frames_stepped: host.step_count(),
        final_scene_digest_hex: final_digest,
        audit_event_count: host.audit_events().len(),
        corpus_cases_verified: 0,
        adversarial_cases_verified: 0,
    })
}

fn run_replay_stream<W: Write>(
    config: &CliConfig,
    writer: &mut W,
) -> Result<ShellRunSummary, ShellError> {
    let stream_path = config.replay_stream.as_deref().ok_or_else(|| {
        ShellError::Cli(CliError::MissingFlagValue("--replay-stream".to_string()))
    })?;
    let stream_bytes = read_bounded_file(stream_path, MAX_STREAM_FILE_BYTES)?;
    let recorder = decode_stream_from_bytes(&stream_bytes)?;
    let replay_report = replay_stream_verify(&recorder)?;

    let (label, swf_bytes) = load_selected_swf(config, CorpusId::Buttons)?;
    let mut host = FlashShellHost::from_swf_bytes(&swf_bytes, config.fps, config.audio_meter)?;
    let base_dt_ns = recorder.stream_recorder_header().tick_ns;
    let mut final_digest = None;

    write_flushed(
        writer,
        &format!(
            "replaying UI11b stream ({} frames, fnv1a={:#018x}) on {label}\n",
            replay_report.frames_verified, replay_report.stream_digest_fnv1a
        ),
    )?;

    for entry in recorder.stream_recorder_frames() {
        let mut events = Vec::new();
        let px = f64::from(entry.frame.axes[AXIS_POINTER_POS_X as usize]) / 32_767.0
            * DEFAULT_POINTER_POS_SCALE;
        let py = f64::from(entry.frame.axes[AXIS_POINTER_POS_Y as usize]) / 32_767.0
            * DEFAULT_POINTER_POS_SCALE;
        events.push(WindowEvent::PointerMoved {
            window_id: WindowId(1),
            x: px,
            y: py,
        });
        if (entry.frame.pressed_buttons & POINTER_PRIMARY_BUTTON_BIT) != 0 {
            events.push(WindowEvent::PointerButton {
                window_id: WindowId(1),
                button: PointerButton::Primary,
                state: ElementState::Pressed,
            });
        }
        if (entry.frame.released_buttons & POINTER_PRIMARY_BUTTON_BIT) != 0 {
            events.push(WindowEvent::PointerButton {
                window_id: WindowId(1),
                button: PointerButton::Primary,
                state: ElementState::Released,
            });
        }
        let step_dt = u64::from(entry.sim_steps.max(1)).saturating_mul(base_dt_ns);
        let report = host.step_with_window_events(&events, step_dt)?;
        final_digest = Some(report.scene_digest_hex.clone());
        emit_step_output(
            writer,
            label,
            &host,
            &report,
            config.mode,
            config.width,
            config.height,
            config.audio_meter,
        )?;
    }

    Ok(ShellRunSummary {
        action: RunAction::ReplayStream,
        frames_stepped: host.step_count(),
        final_scene_digest_hex: final_digest,
        audit_event_count: host.audit_events().len(),
        corpus_cases_verified: 0,
        adversarial_cases_verified: 0,
    })
}

fn run_interactive<R: BufRead, W: Write>(
    config: &CliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<ShellRunSummary, ShellError> {
    let (label, swf_bytes) = load_selected_swf(config, CorpusId::Shapes)?;
    let mut host = FlashShellHost::from_swf_bytes(&swf_bytes, config.fps, config.audio_meter)?;
    let mut invalid_attempts = 0_usize;

    write_flushed(
        writer,
        &format!("play-flash interactive ({label}) - enter command or 'quit':\n"),
    )?;

    loop {
        match read_line_bounded(reader, MAX_INPUT_LINE_BYTES) {
            Ok(None) => break,
            Ok(Some(line)) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match parse_single_script_command(trimmed) {
                    Ok(cmd) => {
                        invalid_attempts = 0;
                        if let Some(report) = execute_command(&mut host, &cmd)? {
                            emit_step_output(
                                writer,
                                label,
                                &host,
                                &report,
                                config.mode,
                                config.width,
                                config.height,
                                config.audio_meter,
                            )?;
                        }
                        if host.close_requested() {
                            break;
                        }
                    }
                    Err(err) => {
                        invalid_attempts = invalid_attempts.saturating_add(1);
                        write_flushed(writer, &format!("invalid command: {err}\n"))?;
                        if invalid_attempts >= MAX_INTERACTIVE_INVALID_ATTEMPTS {
                            return Err(ShellError::TooManyInvalidAttempts {
                                limit: MAX_INTERACTIVE_INVALID_ATTEMPTS,
                            });
                        }
                    }
                }
            }
            Err(BoundedReadError::StreamFlood) => {
                return Err(ShellError::Read(BoundedReadError::StreamFlood));
            }
            Err(err) => {
                invalid_attempts = invalid_attempts.saturating_add(1);
                write_flushed(writer, &format!("input error: {err}\n"))?;
                if invalid_attempts >= MAX_INTERACTIVE_INVALID_ATTEMPTS {
                    return Err(ShellError::TooManyInvalidAttempts {
                        limit: MAX_INTERACTIVE_INVALID_ATTEMPTS,
                    });
                }
            }
        }
    }

    emit_audit_and_trace(writer, label, &host)?;
    if let Some(ref path) = config.record_stream {
        let written = host.write_recorded_stream(path)?;
        write_flushed(
            writer,
            &format!(
                "recorded UI11b stream: {} ({written} bytes)\n",
                path.display()
            ),
        )?;
    }

    let final_digest = if host.step_count() > 0 {
        Some(host.player().player_scene_digest_hex())
    } else {
        None
    };

    Ok(ShellRunSummary {
        action: RunAction::Interactive,
        frames_stepped: host.step_count(),
        final_scene_digest_hex: final_digest,
        audit_event_count: host.audit_events().len(),
        corpus_cases_verified: 0,
        adversarial_cases_verified: 0,
    })
}

fn execute_command(
    host: &mut FlashShellHost,
    cmd: &ScriptCommand,
) -> Result<Option<HostStepReport>, ShellError> {
    let dt_ns = host.nominal_dt_ns()?;
    match cmd {
        ScriptCommand::Step => Ok(Some(host.step_with_window_events(&[], dt_ns)?)),
        ScriptCommand::Move { x, y } => {
            let events = [WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: *x,
                y: *y,
            }];
            Ok(Some(host.step_with_window_events(&events, dt_ns)?))
        }
        ScriptCommand::Click { x, y } => {
            let events = [
                WindowEvent::PointerMoved {
                    window_id: WindowId(1),
                    x: *x,
                    y: *y,
                },
                WindowEvent::PointerButton {
                    window_id: WindowId(1),
                    button: PointerButton::Primary,
                    state: ElementState::Pressed,
                },
                WindowEvent::PointerButton {
                    window_id: WindowId(1),
                    button: PointerButton::Primary,
                    state: ElementState::Released,
                },
            ];
            Ok(Some(host.step_with_window_events(&events, dt_ns)?))
        }
        ScriptCommand::Key { name } => {
            let key = parse_window_key(name);
            let events = [
                WindowEvent::Key {
                    window_id: WindowId(1),
                    key: key.clone(),
                    state: ElementState::Pressed,
                    modifiers: ModifiersState::default(),
                    text: None,
                },
                WindowEvent::Key {
                    window_id: WindowId(1),
                    key,
                    state: ElementState::Released,
                    modifiers: ModifiersState::default(),
                    text: None,
                },
            ];
            Ok(Some(host.step_with_window_events(&events, dt_ns)?))
        }
        ScriptCommand::FsCommand { command, args } => {
            let _ = host.dispatch_fscommand(command, args);
            Ok(None)
        }
        ScriptCommand::Url { uri, target } => {
            // CWE-94 / CWE-78 policy blocks return Err and record a SecurityAuditEvent;
            // the scripted host surfaces the audit event without crashing the loop.
            let _ = host.navigate_url(uri, target);
            Ok(None)
        }
        ScriptCommand::Quit => {
            let events = [WindowEvent::CloseRequested {
                window_id: WindowId(1),
            }];
            let report = host.step_with_window_events(&events, 0)?;
            Ok(Some(report))
        }
    }
}

fn parse_window_key(name: &str) -> Key {
    match name {
        "Escape" | "escape" | "Esc" | "esc" => Key::Named(NamedKey::Escape),
        "Enter" | "enter" | "Return" | "return" => Key::Named(NamedKey::Enter),
        "Tab" | "tab" => Key::Named(NamedKey::Tab),
        "Backspace" | "backspace" => Key::Named(NamedKey::Backspace),
        "Space" | "space" => Key::Named(NamedKey::Space),
        "Left" | "ArrowLeft" => Key::Named(NamedKey::ArrowLeft),
        "Right" | "ArrowRight" => Key::Named(NamedKey::ArrowRight),
        "Up" | "ArrowUp" => Key::Named(NamedKey::ArrowUp),
        "Down" | "ArrowDown" => Key::Named(NamedKey::ArrowDown),
        "Home" | "home" => Key::Named(NamedKey::Home),
        "End" | "end" => Key::Named(NamedKey::End),
        "PageUp" => Key::Named(NamedKey::PageUp),
        "PageDown" => Key::Named(NamedKey::PageDown),
        other => Key::Character(other.to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_step_output<W: Write>(
    writer: &mut W,
    label: &str,
    host: &FlashShellHost,
    report: &HostStepReport,
    mode: ShellMode,
    width: usize,
    height: usize,
    audio_meter: bool,
) -> Result<(), ShellError> {
    let PatchSummary {
        added,
        modified,
        removed,
        unchanged,
        ..
    } = report.player_tick.patch_summary;

    if mode != ShellMode::Headless {
        let hud = format!(
            "{label} | step={} tl={} | +{added}~{modified}-{removed}={unchanged} | {}",
            report.step_index,
            report.player_tick.timeline_frame,
            short_hex(&report.scene_digest_hex)
        );
        let ascii = render_ascii_frame(host.last_scene(), width, height, Some(&hud))?;
        write_flushed(writer, &format!("{ascii}\n"))?;
    }

    write_flushed(
        writer,
        &format!(
            "[{label}] step={} timeline={} patch=(+{added} ~{modified} -{removed} ={unchanged}) scene_sha256={}\n",
            report.step_index, report.player_tick.timeline_frame, report.scene_digest_hex
        ),
    )?;

    if audio_meter {
        if let Some(ref meter) = report.audio_meter {
            write_flushed(
                writer,
                &format!(
                    "  audio {} samples={} peak={:.3} rms={:.3} ring={}/{} pcm_sha256={}\n",
                    meter.meter_bar,
                    meter.sample_count,
                    meter.peak_norm,
                    meter.rms_norm,
                    host.audio_ring().len(),
                    host.audio_ring().capacity(),
                    meter.pcm_digest_hex
                ),
            )?;
        }
    }

    Ok(())
}

fn emit_audit_and_trace<W: Write>(
    writer: &mut W,
    label: &str,
    host: &FlashShellHost,
) -> Result<(), ShellError> {
    let trace = host.player().player_trace_output();
    if !trace.is_empty() {
        write_flushed(
            writer,
            &format!("trace({label}): {}\n", trace.replace('\n', " | ")),
        )?;
    }
    for ev in host.audit_events() {
        write_flushed(
            writer,
            &format!(
                "audit frame={} kind={:?} detail={}\n",
                ev.frame, ev.kind, ev.detail
            ),
        )?;
    }
    Ok(())
}

fn short_hex(hex: &str) -> &str {
    hex.get(..12).unwrap_or(hex)
}

fn write_flushed<W: Write>(writer: &mut W, text: &str) -> Result<(), ShellError> {
    let map_err = |err: std::io::Error| {
        if err.kind() == std::io::ErrorKind::BrokenPipe {
            ShellError::BrokenPipe
        } else {
            ShellError::IoWrite(err.to_string())
        }
    };
    writer.write_all(text.as_bytes()).map_err(map_err)?;
    writer.flush().map_err(map_err)
}
