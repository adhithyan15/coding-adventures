//! # Unified Arcade Host Controller (`play-arcade`)
//!
//! Connects `window-core` events, `window-cadence-input` (`UI11b`) sub-ms input
//! normalization, cadence scheduling (`60`/`120`/`240` Hz), and `WCIS` v1
//! input-stream recording/replay to the three deterministic game cores:
//!
//! - `game-pong` (`step_pong_with_clock`, `build_pong_sprites`, `render_pong_audio_into`)
//! - `game-breakout` (`step_breakout_with_clock`, `build_breakout_sprites`, `render_breakout_audio_into`)
//! - `game-monster-rpg` (`step_rpg_with_clock`, `build_rpg_sprites`, `render_rpg_audio_into`)

use crate::cli::{
    read_line_bounded, write_stdout_safe, ArcadeConfig, ArcadeTitle, BoundedReadError,
    PresentationMode, RunMode, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES,
    MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES,
};
use crate::render::{
    allocate_framebuffer, rasterize_scene_into_framebuffer, render_scene_ascii,
    title_viewport_spec, AudioPipeline, RenderPipelineError, DEFAULT_AUDIO_SAMPLE_RATE_HZ,
};
use arcade_sfx::SfxBank;
use game_breakout::{
    build_breakout_sprites, default_config as default_breakout_config,
    new_game as new_breakout_game, render_breakout_audio_into, step_breakout_with_clock,
    BreakoutError, BreakoutInput, BreakoutState, PaddleMove,
};
use game_clock::{
    new_clock, GameClockConfig, GameClockState, DEFAULT_60HZ_DT_NS, DEFAULT_MAX_FRAME_DELTA_NS,
    DEFAULT_MAX_FRAME_STEPS,
};
use game_monster_rpg::{
    build_rpg_sprites, default_rpg_config, init_rpg_game, render_rpg_audio_into,
    step_rpg_with_clock, GameMode as RpgMode, RpgError, RpgGame, RpgInput, WalkDirection,
};
use game_pong::{
    build_pong_sprites, default_config as default_pong_config, new_game as new_pong_game,
    render_pong_audio_into, step_pong_with_clock, PaddleAction, PaddleControl, PongError,
    PongInput, PongState,
};
use paint_batch_tiles::{lower_sprites_to_paint_scene, PaintBatchError, SpriteQuad};
use paint_vm_ascii::AsciiOptions;
use pixel_container::PixelContainer;
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use window_cadence_input::{
    decode_stream_from_bytes, encode_stream_into, replay_stream_verify, CadenceConfig,
    CadenceInputError, CadenceScheduler, DeadzoneConfig, GameInputFrame, InputNormalizer,
    InputStreamFrame, InputStreamHeader, InputStreamRecorder, RawInputSample, RefreshRate,
    StreamReplayReport, DEFAULT_VSYNC_PHASE_LOCK_NS, MAX_STREAM_BYTES, MAX_STREAM_FRAMES,
};
use window_core::{
    ElementState, Key, LogicalSize, ModifiersState, NamedKey, PointerButton, Window, WindowBackend,
    WindowBuilder, WindowError, WindowEvent,
};

/// Fixed stack sprite scratch capacity (`>= MAX_BREAKOUT_SPRITES = 256`).
pub const MAX_SPRITE_SCRATCH: usize = 256;

/// Button action slot 0: Player 1 Up.
pub const BTN_P1_UP: u8 = 0;
/// Button action slot 1: Player 1 Down.
pub const BTN_P1_DOWN: u8 = 1;
/// Button action slot 2: Player 1 Left.
pub const BTN_P1_LEFT: u8 = 2;
/// Button action slot 3: Player 1 Right.
pub const BTN_P1_RIGHT: u8 = 3;
/// Button action slot 4: Player 2 Up.
pub const BTN_P2_UP: u8 = 4;
/// Button action slot 5: Player 2 Down.
pub const BTN_P2_DOWN: u8 = 5;
/// Button action slot 6: Primary Action / Launch.
pub const BTN_ACTION: u8 = 6;
/// Button action slot 7: Cancel / Run.
pub const BTN_CANCEL: u8 = 7;
/// Button action slot 8: Quit session.
pub const BTN_QUIT: u8 = 8;

const SCANCODE_UP: u32 = 1;
const SCANCODE_DOWN: u32 = 2;
const SCANCODE_LEFT: u32 = 3;
const SCANCODE_RIGHT: u32 = 4;
const SCANCODE_P2_UP: u32 = 5;
const SCANCODE_P2_DOWN: u32 = 6;
const SCANCODE_ACTION: u32 = 7;
const SCANCODE_CANCEL: u32 = 8;
const SCANCODE_QUIT: u32 = 9;

/// Typed errors returned by the arcade host controller and session runners.
#[derive(Debug, Clone, PartialEq)]
pub enum ArcadeError {
    /// Underlying Pong simulation error.
    Pong(PongError),
    /// Underlying Breakout simulation error.
    Breakout(BreakoutError),
    /// Underlying Monster RPG simulation error.
    Rpg(RpgError),
    /// `window-cadence-input` error.
    CadenceInput(CadenceInputError),
    /// `window-core` backend error.
    Window(WindowError),
    /// Presentation or audio mixing pipeline error.
    Render(RenderPipelineError),
    /// `paint-batch-tiles` scene lowering error.
    PaintBatch(PaintBatchError),
    /// `game-clock` configuration or advancement error.
    Clock(game_clock::ClockError),
    /// `arcade-sfx` bank initialization error.
    Sfx(arcade_sfx::SfxError),
    /// Bounded stdin read error (`LineTooLong`, `StreamFlood`, `InvalidUtf8`).
    BoundedInput(BoundedReadError),
    /// Invalid scripted command syntax or frame step count.
    InvalidScriptCommand(String),
    /// Exceeded `MAX_INVALID_ATTEMPTS` consecutive invalid interactive inputs (`CWE-835`).
    TooManyInvalidAttempts,
    /// Single-frame `WindowEvent` batch exceeded `MAX_EVENTS_PER_FRAME` (`CWE-400`).
    TooManyEventsInFrame,
    /// `WCIS` stream file exceeded `MAX_STREAM_BYTES` (`CWE-400`).
    StreamTooLarge,
    /// Requested `--frames` exceeded `MAX_DEMO_FRAMES` (`CWE-400`).
    FramesOutOfRange(u32),
    /// `--mode window` requested on a headless/unsupported platform (e.g., Linux CI).
    UnsupportedWindowPlatform,
    /// `--mode window` was combined with an incompatible run mode (`Scripted` or `Replay`).
    UnsupportedWindowRunMode(RunMode),
    /// Filesystem or stdout I/O error (excluding `BrokenPipe`).
    Io(String),
}

impl fmt::Display for ArcadeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pong(e) => write!(f, "pong error: {e}"),
            Self::Breakout(e) => write!(f, "breakout error: {e}"),
            Self::Rpg(e) => write!(f, "monster rpg error: {e:?}"),
            Self::CadenceInput(e) => write!(f, "cadence/input error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Render(e) => write!(f, "render pipeline error: {e}"),
            Self::PaintBatch(e) => write!(f, "paint batch error: {e}"),
            Self::Clock(e) => write!(f, "game clock error: {e}"),
            Self::Sfx(e) => write!(f, "sfx bank error: {e}"),
            Self::BoundedInput(e) => write!(f, "input stream error: {e}"),
            Self::InvalidScriptCommand(cmd) => write!(f, "invalid script command: '{cmd}'"),
            Self::TooManyInvalidAttempts => {
                write!(
                    f,
                    "exceeded {MAX_INVALID_ATTEMPTS} consecutive invalid inputs"
                )
            }
            Self::TooManyEventsInFrame => {
                write!(f, "frame event count exceeded {MAX_EVENTS_PER_FRAME}")
            }
            Self::StreamTooLarge => {
                write!(
                    f,
                    "WCIS stream exceeded MAX_STREAM_BYTES ({MAX_STREAM_BYTES})"
                )
            }
            Self::FramesOutOfRange(n) => {
                write!(
                    f,
                    "frame count {n} exceeds MAX_DEMO_FRAMES ({MAX_DEMO_FRAMES})"
                )
            }
            Self::UnsupportedWindowPlatform => {
                write!(
                    f,
                    "--mode window is supported only on Windows and macOS hosts"
                )
            }
            Self::UnsupportedWindowRunMode(mode) => {
                write!(
                    f,
                    "--mode window does not support run mode '{}'",
                    mode.slug()
                )
            }
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for ArcadeError {}

impl From<PongError> for ArcadeError {
    fn from(value: PongError) -> Self {
        Self::Pong(value)
    }
}

impl From<BreakoutError> for ArcadeError {
    fn from(value: BreakoutError) -> Self {
        Self::Breakout(value)
    }
}

impl From<RpgError> for ArcadeError {
    fn from(value: RpgError) -> Self {
        Self::Rpg(value)
    }
}

impl From<CadenceInputError> for ArcadeError {
    fn from(value: CadenceInputError) -> Self {
        Self::CadenceInput(value)
    }
}

impl From<WindowError> for ArcadeError {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}

impl From<RenderPipelineError> for ArcadeError {
    fn from(value: RenderPipelineError) -> Self {
        Self::Render(value)
    }
}

impl From<PaintBatchError> for ArcadeError {
    fn from(value: PaintBatchError) -> Self {
        Self::PaintBatch(value)
    }
}

impl From<game_clock::ClockError> for ArcadeError {
    fn from(value: game_clock::ClockError) -> Self {
        Self::Clock(value)
    }
}

impl From<arcade_sfx::SfxError> for ArcadeError {
    fn from(value: arcade_sfx::SfxError) -> Self {
        Self::Sfx(value)
    }
}

impl From<BoundedReadError> for ArcadeError {
    fn from(value: BoundedReadError) -> Self {
        Self::BoundedInput(value)
    }
}

impl From<io::Error> for ArcadeError {
    fn from(value: io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

/// Active game state owned by [`ArcadeHost`].
pub enum ActiveGameState {
    /// Classic 2-player / AI Pong state.
    Pong(PongState),
    /// Boxed classic Breakout state.
    Breakout(Box<BreakoutState>),
    /// Boxed Monster RPG state (boxed to keep host stack size compact).
    MonsterRpg(Box<RpgGame>),
}

/// Summary telemetry produced after executing an arcade session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    /// Title executed.
    pub title: ArcadeTitle,
    /// Execution mode used.
    pub run_mode: RunMode,
    /// Presentation mode used.
    pub presentation: PresentationMode,
    /// Configured refresh rate in Hz.
    pub refresh_hz: u16,
    /// Total display frames processed.
    pub frames_rendered: u64,
    /// Total fixed simulation ticks executed.
    pub sim_ticks: u64,
    /// Total audio samples mixed through `AudioPipeline`.
    pub audio_samples_mixed: u64,
    /// FNV-1a digest of the final software RGBA framebuffer.
    pub final_framebuffer_digest: u64,
    /// Cumulative FNV-1a digest of mixed PCM16 audio samples.
    pub audio_digest_fnv1a: u64,
    /// Number of sprites emitted on the final frame.
    pub final_sprite_count: usize,
    /// Optional `WCIS` stream verification digest if recorded or replayed.
    pub stream_digest_fnv1a: Option<u64>,
    /// Concise title-specific score / progression summary string.
    pub game_status: String,
    /// Final ASCII viewport (populated when `mode == PresentationMode::Ascii`).
    pub final_ascii: Option<String>,
}

impl RunSummary {
    /// Format a deterministic, single-line status report suitable for stdout.
    pub fn format_report_line(&self) -> String {
        let mut line = format!(
            "play-arcade game={} run={} mode={} hz={} frames={} sim_ticks={} sprites={} fb_hash={:#018x} audio_samples={} audio_hash={:#018x} {}",
            self.title,
            self.run_mode.slug(),
            self.presentation,
            self.refresh_hz,
            self.frames_rendered,
            self.sim_ticks,
            self.final_sprite_count,
            self.final_framebuffer_digest,
            self.audio_samples_mixed,
            self.audio_digest_fnv1a,
            self.game_status,
        );
        if let Some(digest) = self.stream_digest_fnv1a {
            line.push_str(&format!(" wcis_hash={digest:#018x}"));
        }
        line.push('\n');
        line
    }
}

/// Unified deterministic arcade host controller wiring input, cadence, simulation,
/// presentation (`paint-vm-ascii` + `PixelContainer`), audio mixing, and `WCIS` v1 streams.
pub struct ArcadeHost {
    title: ArcadeTitle,
    refresh_rate: RefreshRate,
    game: ActiveGameState,
    sfx: SfxBank<4>,
    game_clock: GameClockState,
    scheduler: CadenceScheduler,
    normalizer: InputNormalizer,
    recorder: Option<InputStreamRecorder>,
    framebuffer: PixelContainer,
    ascii_options: AsciiOptions,
    audio: AudioPipeline,
    sprites: [SpriteQuad; MAX_SPRITE_SCRATCH],
    frame_index: u64,
    sim_ticks_total: u64,
    last_framebuffer_digest: u64,
    last_sprite_count: usize,
    last_ascii_frame: Option<String>,
    quit_requested: bool,
}

impl ArcadeHost {
    /// Construct a new [`ArcadeHost`] for the specified configuration.
    pub fn new(
        title: ArcadeTitle,
        seed: u64,
        refresh_rate: RefreshRate,
        record_capacity: Option<usize>,
    ) -> Result<Self, ArcadeError> {
        let cadence_cfg = build_cadence_config(refresh_rate)?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;

        let clock_cfg = GameClockConfig::new(
            DEFAULT_60HZ_DT_NS,
            DEFAULT_MAX_FRAME_STEPS,
            DEFAULT_MAX_FRAME_DELTA_NS,
        )?;
        let game_clock = new_clock(clock_cfg)?;

        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = InputNormalizer::normalizer_new(0, deadzone)?;
        bind_default_scancodes(&mut normalizer)?;

        let recorder = match record_capacity {
            Some(cap) => {
                let capped = cap.min(MAX_STREAM_FRAMES);
                let header = InputStreamHeader::stream_header_new(&cadence_cfg, deadzone, 0)?;
                Some(InputStreamRecorder::stream_recorder_with_capacity(
                    header, capped,
                )?)
            }
            None => None,
        };

        let (fb_w, fb_h, ascii_options) = title_viewport_spec(title);
        let framebuffer = allocate_framebuffer(fb_w, fb_h)?;
        let audio = AudioPipeline::new(DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;
        let sfx = SfxBank::<4>::empty(DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;

        let game = match title {
            ArcadeTitle::Pong => ActiveGameState::Pong(new_pong_game(default_pong_config(), seed)?),
            ArcadeTitle::Breakout => ActiveGameState::Breakout(Box::new(new_breakout_game(
                default_breakout_config(),
                seed,
            )?)),
            ArcadeTitle::MonsterRpg => {
                ActiveGameState::MonsterRpg(Box::new(init_rpg_game(default_rpg_config(), seed)?))
            }
        };

        let mut host = Self {
            title,
            refresh_rate,
            game,
            sfx,
            game_clock,
            scheduler,
            normalizer,
            recorder,
            framebuffer,
            ascii_options,
            audio,
            sprites: [SpriteQuad::new(0, 0.0, 0.0, 0.0, 0.0); MAX_SPRITE_SCRATCH],
            frame_index: 0,
            sim_ticks_total: 0,
            last_framebuffer_digest: 0,
            last_sprite_count: 0,
            last_ascii_frame: None,
            quit_requested: false,
        };

        // Render initial frame 0 presentation state so even 0-step runs have a valid digest.
        host.refresh_presentation(false)?;
        Ok(host)
    }

    /// Borrow the active game state.
    pub fn game(&self) -> &ActiveGameState {
        &self.game
    }

    /// Borrow the software RGBA8 framebuffer (`PixelContainer`).
    pub fn framebuffer(&self) -> &PixelContainer {
        &self.framebuffer
    }

    /// Borrow the audio mixing pipeline.
    pub fn audio(&self) -> &AudioPipeline {
        &self.audio
    }

    /// Borrow the optional `WCIS` v1 [`InputStreamRecorder`].
    pub fn recorder(&self) -> Option<&InputStreamRecorder> {
        self.recorder.as_ref()
    }

    /// Whether a quit event (`Escape`/`Q`/`CloseRequested`) has been observed.
    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// Step the host by one cadence frame using `window_core::WindowEvent`s.
    ///
    /// Atomic on `Err`: validates all events, cadence timestamp monotonicity,
    /// input normalization, and optional stream entry before mutating host state.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        now_ns: u64,
        demo_ai: bool,
        render_ascii_flag: bool,
    ) -> Result<(), ArcadeError> {
        if events.len() > MAX_EVENTS_PER_FRAME {
            return Err(ArcadeError::TooManyEventsInFrame);
        }

        let mut close_requested = false;
        let mut samples = Vec::with_capacity(events.len().min(MAX_EVENTS_PER_FRAME));
        for ev in events {
            if matches!(ev, WindowEvent::CloseRequested { .. }) {
                close_requested = true;
            }
            if let Some(sample) = window_event_to_raw_sample(ev, now_ns, 0)? {
                samples.push(sample);
            }
        }

        let mut next_scheduler = self.scheduler;
        let cadence_out = next_scheduler.scheduler_step(now_ns)?;

        let mut next_normalizer = self.normalizer.clone();
        let input_frame = next_normalizer.normalizer_process_batch(self.frame_index, &samples)?;

        let pending_entry = match self.recorder.as_ref() {
            Some(rec) if !rec.stream_recorder_is_full() => {
                Some(InputStreamFrame::stream_frame_new(
                    input_frame,
                    cadence_out.sim_ticks_to_run,
                    cadence_out.should_present,
                    cadence_out.spiral_clamped,
                )?)
            }
            _ => None,
        };

        let quit_from_input = (input_frame.held_buttons & (1_u64 << BTN_QUIT)) != 0;

        self.step_simulation_and_present(
            &input_frame,
            cadence_out.effective_delta_ns,
            demo_ai,
            render_ascii_flag,
        )?;

        self.scheduler = next_scheduler;
        self.normalizer = next_normalizer;
        if close_requested || quit_from_input {
            self.quit_requested = true;
        }
        if let (Some(rec), Some(entry)) = (self.recorder.as_mut(), pending_entry) {
            rec.stream_recorder_push(entry)?;
        }

        Ok(())
    }

    /// Step the host directly from a pre-normalized [`GameInputFrame`] (used by `WCIS` replay).
    ///
    /// Atomic on `Err`: validates cadence and simulation step before committing
    /// scheduler or quit state.
    pub fn step_with_input_frame(
        &mut self,
        input_frame: &GameInputFrame,
        render_ascii_flag: bool,
    ) -> Result<(), ArcadeError> {
        let mut next_scheduler = self.scheduler;
        let cadence_out = next_scheduler.scheduler_step(input_frame.event_ns)?;
        let quit_from_input = (input_frame.held_buttons & (1_u64 << BTN_QUIT)) != 0;

        self.step_simulation_and_present(
            input_frame,
            cadence_out.effective_delta_ns,
            false,
            render_ascii_flag,
        )?;

        self.scheduler = next_scheduler;
        if quit_from_input {
            self.quit_requested = true;
        }
        Ok(())
    }

    fn step_simulation_and_present(
        &mut self,
        input_frame: &GameInputFrame,
        delta_ns: u64,
        demo_ai: bool,
        render_ascii_flag: bool,
    ) -> Result<(), ArcadeError> {
        let frame_num = self.frame_index;
        let sample_count = self
            .audio
            .samples_for_refresh_hz(self.refresh_rate.refresh_hz());

        match &mut self.game {
            ActiveGameState::Pong(state) => {
                let input = frame_to_pong_input(input_frame, demo_ai);
                let step_res = step_pong_with_clock(
                    &mut self.game_clock,
                    delta_ns,
                    state,
                    &input,
                    &mut self.sfx,
                )?;
                self.sim_ticks_total = self
                    .sim_ticks_total
                    .saturating_add(u64::from(step_res.steps_simulated));
                let (ring, scratch) = self.audio.split_ring_and_scratch(sample_count);
                let _ = render_pong_audio_into(&mut self.sfx, ring, scratch)?;
            }
            ActiveGameState::Breakout(state) => {
                let input = frame_to_breakout_input(input_frame, state, demo_ai);
                let step_res = step_breakout_with_clock(
                    &mut self.game_clock,
                    delta_ns,
                    state,
                    &input,
                    &mut self.sfx,
                )?;
                self.sim_ticks_total = self
                    .sim_ticks_total
                    .saturating_add(u64::from(step_res.steps_simulated));
                let (ring, scratch) = self.audio.split_ring_and_scratch(sample_count);
                let _ = render_breakout_audio_into(&mut self.sfx, ring, scratch)?;
            }
            ActiveGameState::MonsterRpg(game) => {
                let input = frame_to_rpg_input(input_frame, game, frame_num, demo_ai);
                let step_res = step_rpg_with_clock(
                    &mut self.game_clock,
                    delta_ns,
                    game,
                    &input,
                    &mut self.sfx,
                )?;
                self.sim_ticks_total = self
                    .sim_ticks_total
                    .saturating_add(u64::from(step_res.steps_run));
                let (ring, scratch) = self.audio.split_ring_and_scratch(sample_count);
                let _ = render_rpg_audio_into(&mut self.sfx, ring, scratch)?;
            }
        }

        let _ = self.audio.drain_and_mix_frame()?;
        self.refresh_presentation(render_ascii_flag)?;
        self.frame_index = self.frame_index.saturating_add(1);
        Ok(())
    }

    fn refresh_presentation(&mut self, render_ascii_flag: bool) -> Result<(), ArcadeError> {
        let (sprite_count, width, height, bg_hex) = match &self.game {
            ActiveGameState::Pong(state) => {
                let count = build_pong_sprites(state, &mut self.sprites);
                (
                    count,
                    state.config.court_width,
                    state.config.court_height,
                    "#000000",
                )
            }
            ActiveGameState::Breakout(state) => {
                let count = build_breakout_sprites(state, &mut self.sprites);
                (
                    count,
                    state.config.arena_width,
                    state.config.arena_height,
                    "#000000",
                )
            }
            ActiveGameState::MonsterRpg(game) => {
                let count = build_rpg_sprites(game, &mut self.sprites)?;
                let bg = match game.mode {
                    RpgMode::Overworld => "#58a058",
                    RpgMode::Dialogue => "#489048",
                    RpgMode::Battle => "#e0e8c8",
                    RpgMode::BattleTransitionIn { .. } | RpgMode::BattleTransitionOut { .. } => {
                        "#101010"
                    }
                };
                (
                    count,
                    f64::from(game.config.screen_width),
                    f64::from(game.config.screen_height),
                    bg,
                )
            }
        };

        let scene =
            lower_sprites_to_paint_scene(width, height, bg_hex, &self.sprites[..sprite_count])?;
        self.last_sprite_count = sprite_count;
        self.last_framebuffer_digest =
            rasterize_scene_into_framebuffer(&scene, &mut self.framebuffer)?;

        if render_ascii_flag {
            self.last_ascii_frame = Some(render_scene_ascii(&scene, self.ascii_options)?);
        }
        Ok(())
    }

    /// Build a [`RunSummary`] reflecting the current host state.
    pub fn summary(
        &self,
        run_mode: RunMode,
        presentation: PresentationMode,
        stream_digest_fnv1a: Option<u64>,
    ) -> RunSummary {
        let game_status = match &self.game {
            ActiveGameState::Pong(s) => {
                format!(
                    "score={}:{} rally={}",
                    s.left_score, s.right_score, s.rally_counter
                )
            }
            ActiveGameState::Breakout(s) => {
                format!("score={} lives={} level={}", s.score, s.lives, s.level)
            }
            ActiveGameState::MonsterRpg(g) => {
                format!(
                    "map={} pos=({},{}) steps={}",
                    g.current_map, g.player_x, g.player_y, g.step_counter
                )
            }
        };

        RunSummary {
            title: self.title,
            run_mode,
            presentation,
            refresh_hz: self.refresh_rate.refresh_hz(),
            frames_rendered: self.frame_index,
            sim_ticks: self.sim_ticks_total,
            audio_samples_mixed: self.audio.total_samples_mixed,
            final_framebuffer_digest: self.last_framebuffer_digest,
            audio_digest_fnv1a: self.audio.audio_digest_fnv1a,
            final_sprite_count: self.last_sprite_count,
            stream_digest_fnv1a,
            game_status,
            final_ascii: self.last_ascii_frame.clone(),
        }
    }
}

/// Build a validated [`CadenceConfig`] for `refresh_rate` at 60 Hz fixed sim ticks.
pub fn build_cadence_config(refresh_rate: RefreshRate) -> Result<CadenceConfig, CadenceInputError> {
    let interval = refresh_rate.refresh_interval_ns()?;
    let half_interval = interval / 2;
    let phase_lock = DEFAULT_VSYNC_PHASE_LOCK_NS.min(half_interval);
    CadenceConfig::cadence_config_new(
        refresh_rate,
        DEFAULT_60HZ_DT_NS,
        DEFAULT_MAX_FRAME_STEPS,
        DEFAULT_MAX_FRAME_DELTA_NS.max(DEFAULT_60HZ_DT_NS),
        phase_lock,
    )
}

fn bind_default_scancodes(normalizer: &mut InputNormalizer) -> Result<(), CadenceInputError> {
    normalizer.normalizer_bind_scancode(SCANCODE_UP, BTN_P1_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_DOWN, BTN_P1_DOWN)?;
    normalizer.normalizer_bind_scancode(SCANCODE_LEFT, BTN_P1_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_RIGHT, BTN_P1_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_P2_UP, BTN_P2_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_P2_DOWN, BTN_P2_DOWN)?;
    normalizer.normalizer_bind_scancode(SCANCODE_ACTION, BTN_ACTION)?;
    normalizer.normalizer_bind_scancode(SCANCODE_CANCEL, BTN_CANCEL)?;
    normalizer.normalizer_bind_scancode(SCANCODE_QUIT, BTN_QUIT)?;
    Ok(())
}

/// Translate one `window_core::WindowEvent` into an optional [`RawInputSample`].
pub fn window_event_to_raw_sample(
    event: &WindowEvent,
    event_ns: u64,
    player: u16,
) -> Result<Option<RawInputSample>, ArcadeError> {
    match event {
        WindowEvent::Key {
            key,
            state,
            modifiers,
            ..
        } => {
            if let Some(scancode) = map_key_to_scancode(key) {
                Ok(Some(RawInputSample::sample_keyboard(
                    event_ns, player, scancode, *state, *modifiers,
                )))
            } else {
                Ok(None)
            }
        }
        WindowEvent::PointerMoved { x, y, .. } => {
            if !x.is_finite() || !y.is_finite() {
                return Err(ArcadeError::CadenceInput(CadenceInputError::NonFiniteInput));
            }
            let sample = RawInputSample::sample_pointer(event_ns, player, *x, *y, 0.0, 0.0, 0);
            sample.sample_validate()?;
            Ok(Some(sample))
        }
        WindowEvent::PointerButton { button, state, .. } => {
            let mask = match (button, state) {
                (PointerButton::Primary, ElementState::Pressed) => 1_u16,
                (PointerButton::Secondary, ElementState::Pressed) => 2_u16,
                (PointerButton::Middle, ElementState::Pressed) => 4_u16,
                _ => 0_u16,
            };
            let sample = RawInputSample::sample_pointer(event_ns, player, 0.0, 0.0, 0.0, 0.0, mask);
            Ok(Some(sample))
        }
        _ => Ok(None),
    }
}

fn map_key_to_scancode(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::ArrowUp) => Some(SCANCODE_UP),
        Key::Named(NamedKey::ArrowDown) => Some(SCANCODE_DOWN),
        Key::Named(NamedKey::ArrowLeft) => Some(SCANCODE_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SCANCODE_RIGHT),
        Key::Named(NamedKey::Space) | Key::Named(NamedKey::Enter) => Some(SCANCODE_ACTION),
        Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Backspace) => Some(SCANCODE_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "w" | "W" => Some(SCANCODE_UP),
            "s" | "S" => Some(SCANCODE_DOWN),
            "a" | "A" => Some(SCANCODE_LEFT),
            "d" | "D" => Some(SCANCODE_RIGHT),
            "i" | "I" => Some(SCANCODE_P2_UP),
            "k" | "K" => Some(SCANCODE_P2_DOWN),
            "z" | "Z" => Some(SCANCODE_ACTION),
            "x" | "X" => Some(SCANCODE_CANCEL),
            "q" | "Q" => Some(SCANCODE_QUIT),
            _ => None,
        },
        _ => None,
    }
}

fn button_held(frame: &GameInputFrame, slot: u8) -> bool {
    (frame.held_buttons & (1_u64 << slot)) != 0
}

fn frame_to_pong_input(frame: &GameInputFrame, demo_ai: bool) -> PongInput {
    if demo_ai {
        return PongInput::ai_vs_ai();
    }
    let left_action = if button_held(frame, BTN_P1_UP) {
        PaddleAction::Up
    } else if button_held(frame, BTN_P1_DOWN) {
        PaddleAction::Down
    } else {
        PaddleAction::Hold
    };
    let right_ctrl = if button_held(frame, BTN_P2_UP) {
        PaddleControl::Manual(PaddleAction::Up)
    } else if button_held(frame, BTN_P2_DOWN) {
        PaddleControl::Manual(PaddleAction::Down)
    } else {
        PaddleControl::Ai
    };
    PongInput {
        left: PaddleControl::Manual(left_action),
        right: right_ctrl,
    }
}

fn frame_to_breakout_input(
    frame: &GameInputFrame,
    state: &BreakoutState,
    demo_ai: bool,
) -> BreakoutInput {
    if demo_ai {
        let paddle_center = state.paddle_x + state.config.paddle_width * 0.5;
        let deadband = 6.0;
        let movement = if state.ball_pos.x < paddle_center - deadband {
            PaddleMove::Left
        } else if state.ball_pos.x > paddle_center + deadband {
            PaddleMove::Right
        } else {
            PaddleMove::Hold
        };
        return BreakoutInput {
            movement,
            launch: state.ball_attached,
        };
    }

    let movement = if button_held(frame, BTN_P1_LEFT) {
        PaddleMove::Left
    } else if button_held(frame, BTN_P1_RIGHT) {
        PaddleMove::Right
    } else {
        PaddleMove::Hold
    };
    let launch = button_held(frame, BTN_ACTION);
    BreakoutInput { movement, launch }
}

fn frame_to_rpg_input(
    frame: &GameInputFrame,
    game: &RpgGame,
    frame_num: u64,
    demo_ai: bool,
) -> RpgInput {
    if demo_ai {
        return match game.mode {
            RpgMode::Battle => RpgInput::battle_fight(0),
            RpgMode::Dialogue => RpgInput::interact_button(),
            _ => {
                let phase = (frame_num / 16) % 4;
                match phase {
                    0 => RpgInput::walk_up(),
                    1 => RpgInput::walk_right(),
                    2 => RpgInput::walk_down(),
                    _ => RpgInput::walk_left(),
                }
            }
        };
    }

    if game.mode == RpgMode::Battle {
        if button_held(frame, BTN_CANCEL) {
            return RpgInput::battle_run();
        }
        if button_held(frame, BTN_ACTION) {
            return RpgInput::battle_fight(0);
        }
    }

    let walk = if button_held(frame, BTN_P1_UP) {
        WalkDirection::Up
    } else if button_held(frame, BTN_P1_DOWN) {
        WalkDirection::Down
    } else if button_held(frame, BTN_P1_LEFT) {
        WalkDirection::Left
    } else if button_held(frame, BTN_P1_RIGHT) {
        WalkDirection::Right
    } else {
        WalkDirection::None
    };

    RpgInput {
        walk,
        action: button_held(frame, BTN_ACTION),
        cancel: button_held(frame, BTN_CANCEL),
        battle_command: None,
    }
}

/// Parsed command for `--scripted` or interactive execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptCommand {
    /// Hold directional Up for 1 frame.
    Up,
    /// Hold directional Down for 1 frame.
    Down,
    /// Hold directional Left for 1 frame.
    Left,
    /// Hold directional Right for 1 frame.
    Right,
    /// Press Action / Launch for 1 frame.
    Action,
    /// Press Cancel / Run for 1 frame.
    Cancel,
    /// Player 2 Up for 1 frame.
    P2Up,
    /// Player 2 Down for 1 frame.
    P2Down,
    /// Step N idle frames (`1..=MAX_DEMO_FRAMES`).
    Idle(u32),
    /// Terminate session cleanly.
    Quit,
}

/// Parse a single trimmed command line for `--scripted` or interactive mode.
pub fn parse_script_command(line: &str) -> Result<ScriptCommand, ArcadeError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(ScriptCommand::Idle(1));
    }
    let mut parts = trimmed.split_whitespace();
    let head = parts
        .next()
        .ok_or_else(|| ArcadeError::InvalidScriptCommand(trimmed.to_string()))?;
    let upper = head.to_ascii_uppercase();

    match upper.as_str() {
        "UP" | "U" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Up)
        }
        "DOWN" | "D" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Down)
        }
        "LEFT" | "L" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Left)
        }
        "RIGHT" | "R" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Right)
        }
        "ACTION" | "A" | "LAUNCH" | "FIRE" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Action)
        }
        "CANCEL" | "B" | "RUN" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Cancel)
        }
        "P2_UP" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::P2Up)
        }
        "P2_DOWN" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::P2Down)
        }
        "IDLE" | "HOLD" | "NOOP" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Idle(1))
        }
        "STEP" | "WAIT" => {
            let count_str = parts
                .next()
                .ok_or_else(|| ArcadeError::InvalidScriptCommand(trimmed.to_string()))?;
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            let count = count_str
                .parse::<u32>()
                .map_err(|_| ArcadeError::InvalidScriptCommand(trimmed.to_string()))?;
            if count == 0 || count > MAX_DEMO_FRAMES {
                return Err(ArcadeError::FramesOutOfRange(count));
            }
            Ok(ScriptCommand::Idle(count))
        }
        "QUIT" | "EXIT" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Quit)
        }
        _ => Err(ArcadeError::InvalidScriptCommand(trimmed.to_string())),
    }
}

fn ensure_no_extra_tokens<'a, I>(parts: &mut I, original: &str) -> Result<(), ArcadeError>
where
    I: Iterator<Item = &'a str>,
{
    if parts.next().is_some() {
        return Err(ArcadeError::InvalidScriptCommand(original.to_string()));
    }
    Ok(())
}

fn command_to_window_events(cmd: ScriptCommand) -> Vec<WindowEvent> {
    let id = window_core::WindowId(1);
    let mods = ModifiersState::default();
    let release_all = [
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::Space,
        NamedKey::Escape,
    ];

    let mut events = Vec::with_capacity(8);
    for k in release_all {
        events.push(WindowEvent::Key {
            window_id: id,
            key: Key::Named(k),
            state: ElementState::Released,
            modifiers: mods,
            text: None,
        });
    }
    for ch in ["x", "i", "k"] {
        events.push(WindowEvent::Key {
            window_id: id,
            key: Key::Character(ch.to_string()),
            state: ElementState::Released,
            modifiers: mods,
            text: None,
        });
    }

    let press_key = match cmd {
        ScriptCommand::Up => Some(Key::Named(NamedKey::ArrowUp)),
        ScriptCommand::Down => Some(Key::Named(NamedKey::ArrowDown)),
        ScriptCommand::Left => Some(Key::Named(NamedKey::ArrowLeft)),
        ScriptCommand::Right => Some(Key::Named(NamedKey::ArrowRight)),
        ScriptCommand::Action => Some(Key::Named(NamedKey::Space)),
        ScriptCommand::Cancel => Some(Key::Character("x".to_string())),
        ScriptCommand::P2Up => Some(Key::Character("i".to_string())),
        ScriptCommand::P2Down => Some(Key::Character("k".to_string())),
        ScriptCommand::Idle(_) => None,
        ScriptCommand::Quit => Some(Key::Named(NamedKey::Escape)),
    };

    if let Some(key) = press_key {
        events.push(WindowEvent::Key {
            window_id: id,
            key,
            state: ElementState::Pressed,
            modifiers: mods,
            text: None,
        });
    }
    events
}

/// Write an [`InputStreamRecorder`] to `path` as a `WCIS` v1 binary blob.
pub fn write_wcis_stream_file(
    recorder: &InputStreamRecorder,
    path: &Path,
) -> Result<u64, ArcadeError> {
    let encoded_len = recorder.stream_recorder_encoded_len()?;
    if encoded_len > MAX_STREAM_BYTES {
        return Err(ArcadeError::StreamTooLarge);
    }
    let mut bytes = vec![0u8; encoded_len];
    let written = encode_stream_into(recorder, &mut bytes)?;
    let mut file = File::create(path)?;
    file.write_all(&bytes[..written])?;
    file.flush()?;
    Ok(recorder.stream_recorder_digest_fnv1a()?)
}

/// Read and verify a `WCIS` v1 binary input stream from `path` with strict byte bounds (`CWE-400`).
pub fn read_and_verify_wcis_stream_file(
    path: &Path,
) -> Result<(InputStreamRecorder, StreamReplayReport), ArcadeError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_STREAM_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_STREAM_BYTES {
        return Err(ArcadeError::StreamTooLarge);
    }
    let recorder = decode_stream_from_bytes(&bytes)?;
    let report = replay_stream_verify(&recorder)?;
    Ok((recorder, report))
}

/// Execute an [`ArcadeConfig`] end-to-end using caller-supplied `reader` and `writer`.
pub fn run_arcade_session<R: BufRead, W: Write>(
    config: &ArcadeConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<RunSummary, ArcadeError> {
    if config.frames > MAX_DEMO_FRAMES {
        return Err(ArcadeError::FramesOutOfRange(config.frames));
    }

    if config.mode == PresentationMode::Window {
        return run_window_mode_platform(config, writer);
    }

    let render_ascii = config.mode == PresentationMode::Ascii;
    let record_cap = if config.record_stream.is_some() {
        Some((config.frames as usize).clamp(1, MAX_STREAM_FRAMES))
    } else {
        None
    };

    let mut stream_digest: Option<u64> = None;

    let host = match config.run_mode {
        RunMode::Replay => {
            let path = config
                .replay_stream
                .as_ref()
                .ok_or_else(|| ArcadeError::Io("missing --replay-stream path".to_string()))?;
            let (recorder, report) = read_and_verify_wcis_stream_file(path)?;
            stream_digest = Some(report.stream_digest_fnv1a);
            let stream_hz = recorder.stream_recorder_header().refresh_rate;
            let mut replay_host = ArcadeHost::new(config.title, config.seed, stream_hz, None)?;
            let limit = (config.frames as usize).min(recorder.stream_recorder_len());
            for entry in recorder.stream_recorder_frames().iter().take(limit) {
                replay_host.step_with_input_frame(&entry.frame, render_ascii)?;
                if replay_host.quit_requested() {
                    break;
                }
            }
            replay_host
        }
        RunMode::Demo => {
            let mut h =
                ArcadeHost::new(config.title, config.seed, config.refresh_rate, record_cap)?;
            let interval_ns = config.refresh_rate.refresh_interval_ns()?;
            for frame_idx in 0..u64::from(config.frames) {
                let now_ns = frame_idx.saturating_mul(interval_ns);
                h.step_with_window_events(&[], now_ns, true, render_ascii)?;
            }
            h
        }
        RunMode::Scripted => {
            let mut h =
                ArcadeHost::new(config.title, config.seed, config.refresh_rate, record_cap)?;
            let interval_ns = config.refresh_rate.refresh_interval_ns()?;
            let mut executed: u32 = 0;

            while executed < config.frames {
                let Some(line) =
                    read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)?
                else {
                    break;
                };
                let cmd = parse_script_command(&line)?;
                if execute_script_command(
                    &mut h,
                    cmd,
                    config.frames,
                    &mut executed,
                    interval_ns,
                    render_ascii,
                )? {
                    break;
                }
            }
            h
        }
        RunMode::Interactive => {
            let mut h =
                ArcadeHost::new(config.title, config.seed, config.refresh_rate, record_cap)?;
            let interval_ns = config.refresh_rate.refresh_interval_ns()?;
            let mut executed: u32 = 0;
            let mut invalid_streak: usize = 0;

            while executed < config.frames {
                let line_res =
                    read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES);
                let line = match line_res {
                    Ok(Some(l)) => l,
                    Ok(None) => break,
                    Err(BoundedReadError::StreamFlood) => {
                        return Err(ArcadeError::BoundedInput(BoundedReadError::StreamFlood));
                    }
                    Err(BoundedReadError::LineTooLong | BoundedReadError::InvalidUtf8) => {
                        invalid_streak = invalid_streak.saturating_add(1);
                        if invalid_streak >= MAX_INVALID_ATTEMPTS {
                            return Err(ArcadeError::TooManyInvalidAttempts);
                        }
                        continue;
                    }
                    Err(other) => return Err(ArcadeError::BoundedInput(other)),
                };

                let cmd = match parse_script_command(&line) {
                    Ok(c) => {
                        invalid_streak = 0;
                        c
                    }
                    Err(_) => {
                        invalid_streak = invalid_streak.saturating_add(1);
                        if invalid_streak >= MAX_INVALID_ATTEMPTS {
                            return Err(ArcadeError::TooManyInvalidAttempts);
                        }
                        continue;
                    }
                };

                if execute_script_command(
                    &mut h,
                    cmd,
                    config.frames,
                    &mut executed,
                    interval_ns,
                    render_ascii,
                )? {
                    break;
                }
            }
            h
        }
    };

    if let (Some(path), Some(rec)) = (config.record_stream.as_ref(), host.recorder()) {
        stream_digest = Some(write_wcis_stream_file(rec, path)?);
    }

    let summary = host.summary(config.run_mode, config.mode, stream_digest);
    if render_ascii {
        if let Some(ascii) = summary.final_ascii.as_deref() {
            crate::cli::write_locked_safe(writer, ascii)?;
            crate::cli::write_locked_safe(writer, "\n")?;
        }
    }
    crate::cli::write_locked_safe(writer, &summary.format_report_line())?;
    Ok(summary)
}

fn execute_script_command(
    host: &mut ArcadeHost,
    cmd: ScriptCommand,
    max_frames: u32,
    executed: &mut u32,
    interval_ns: u64,
    render_ascii: bool,
) -> Result<bool, ArcadeError> {
    match cmd {
        ScriptCommand::Quit => {
            let events = command_to_window_events(cmd);
            let now_ns = u64::from(*executed).saturating_mul(interval_ns);
            host.step_with_window_events(&events, now_ns, false, render_ascii)?;
            Ok(true)
        }
        ScriptCommand::Idle(steps) => {
            let remaining = max_frames.saturating_sub(*executed);
            let run_steps = steps.min(remaining);
            let events = command_to_window_events(ScriptCommand::Idle(1));
            for _ in 0..run_steps {
                let now_ns = u64::from(*executed).saturating_mul(interval_ns);
                host.step_with_window_events(&events, now_ns, false, render_ascii)?;
                *executed = executed.saturating_add(1);
            }
            Ok(false)
        }
        _ => {
            let events = command_to_window_events(cmd);
            let now_ns = u64::from(*executed).saturating_mul(interval_ns);
            host.step_with_window_events(&events, now_ns, false, render_ascii)?;
            *executed = executed.saturating_add(1);
            Ok(false)
        }
    }
}

/// Execute an [`ArcadeConfig`] against a generic `window_core::WindowBackend` host.
///
/// This is testable headlessly with a mock [`WindowBackend`] on every OS, and
/// connects to [`window_win32::Win32Backend`] on Windows or
/// [`window_appkit::AppKitBackend`] on macOS.
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &ArcadeConfig,
    backend: &mut B,
    writer: &mut W,
) -> Result<RunSummary, ArcadeError> {
    if config.frames > MAX_DEMO_FRAMES {
        return Err(ArcadeError::FramesOutOfRange(config.frames));
    }
    if matches!(config.run_mode, RunMode::Scripted | RunMode::Replay) {
        return Err(ArcadeError::UnsupportedWindowRunMode(config.run_mode));
    }

    let (w, h, _) = title_viewport_spec(config.title);
    let window = WindowBuilder::new()
        .title(config.title.display_name())
        .initial_size(LogicalSize::new(f64::from(w), f64::from(h)))
        .build_with(backend)?;

    let record_cap = if config.record_stream.is_some() {
        Some((config.frames as usize).clamp(1, MAX_STREAM_FRAMES))
    } else {
        None
    };

    let mut host = ArcadeHost::new(config.title, config.seed, config.refresh_rate, record_cap)?;
    let interval_ns = config.refresh_rate.refresh_interval_ns()?;
    let demo_ai = config.run_mode == RunMode::Demo;

    for frame_idx in 0..u64::from(config.frames) {
        let events = backend.pump_events()?;
        let capped = if events.len() > MAX_EVENTS_PER_FRAME {
            &events[..MAX_EVENTS_PER_FRAME]
        } else {
            &events[..]
        };
        let now_ns = frame_idx.saturating_mul(interval_ns);
        host.step_with_window_events(capped, now_ns, demo_ai, false)?;
        let _ = window.request_redraw();
        if host.quit_requested() {
            break;
        }
    }

    let stream_digest =
        if let (Some(path), Some(rec)) = (config.record_stream.as_ref(), host.recorder()) {
            Some(write_wcis_stream_file(rec, path)?)
        } else {
            None
        };

    let summary = host.summary(config.run_mode, PresentationMode::Window, stream_digest);
    crate::cli::write_locked_safe(writer, &summary.format_report_line())?;
    Ok(summary)
}

#[cfg(target_os = "windows")]
fn run_window_mode_platform<W: Write>(
    config: &ArcadeConfig,
    writer: &mut W,
) -> Result<RunSummary, ArcadeError> {
    let mut backend = window_win32::Win32Backend::new();
    run_with_window_backend(config, &mut backend, writer)
}

#[cfg(target_os = "macos")]
fn run_window_mode_platform<W: Write>(
    config: &ArcadeConfig,
    writer: &mut W,
) -> Result<RunSummary, ArcadeError> {
    let mut backend = window_appkit::AppKitBackend::new();
    run_with_window_backend(config, &mut backend, writer)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn run_window_mode_platform<W: Write>(
    _config: &ArcadeConfig,
    _writer: &mut W,
) -> Result<RunSummary, ArcadeError> {
    Err(ArcadeError::UnsupportedWindowPlatform)
}

/// Top-level binary entry helper using stdio, returning the process exit code.
pub fn run_cli_stdio<I>(args: I) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let action = match crate::cli::parse_cli_args_os(args) {
        Ok(a) => a,
        Err(err) => {
            let _ = crate::cli::write_stderr_safe(&format!("play-arcade: {err}\n"));
            return 2;
        }
    };

    match action {
        crate::cli::CliAction::Help => {
            if crate::cli::write_stdout_safe(crate::cli::help_text()).is_err() {
                return 1;
            }
            0
        }
        crate::cli::CliAction::Version => {
            if crate::cli::write_stdout_safe(crate::cli::version_text()).is_err() {
                return 1;
            }
            0
        }
        crate::cli::CliAction::Run(config) => {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let stdout = io::stdout();
            let mut writer = stdout.lock();
            match run_arcade_session(&config, &mut reader, &mut writer) {
                Ok(_) => 0,
                Err(err) => {
                    let _ = crate::cli::write_stderr_safe(&format!("play-arcade: {err}\n"));
                    1
                }
            }
        }
    }
}

/// Convenience helper invoking [`write_stdout_safe`] directly from tests or callers.
pub fn write_report_stdout(summary: &RunSummary) -> io::Result<()> {
    write_stdout_safe(&summary.format_report_line())
}
