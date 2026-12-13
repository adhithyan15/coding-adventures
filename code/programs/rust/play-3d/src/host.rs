//! # Unified 3D Host Controller (`play-3d`)
//!
//! Connects `window-core` events, `window-cadence-input` (`UI11b`) sub-ms input
//! normalization, cadence scheduling (`60`/`120`/`240` Hz), `WCIS` v1 input
//! stream recording/replay, and `GFDR` v1 black-box flight recording/replay to:
//!
//! - `game-labyrinth3d` (`RenderMode::Raycast25D` & `RenderMode::Software3D`)
//! - `game-flight-sim` (`sim_init_on_runway` & `sim_init_level_flight`,
//!   `terrain-lod`, `render3d-gpu-bridge`, `cockpit-hud-paint`, `BlackBoxRecorder`)

use crate::cli::{
    read_line_bounded, BinaryKind, BoundedReadError, FlightCamera, FlightScenario, GameTitle,
    LabyrinthRenderer, PresentationMode, RunMode, ShellConfig, MAX_DEMO_FRAMES,
    MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES,
};
use crate::render::{
    allocate_framebuffer, allocate_zbuffer, render_flight_ascii, render_labyrinth_ascii,
    RenderPipelineError,
};
use cockpit_hud_paint::{prepare_paint_scene, HudConfig, HudError};
use game_clock::{DEFAULT_60HZ_DT_NS, DEFAULT_MAX_FRAME_DELTA_NS, DEFAULT_MAX_FRAME_STEPS};
use game_flight_sim::{
    decode_black_box_from_bytes, encode_black_box_into, render_frame_into as render_flight_into,
    replay_black_box_verify, sim_init_from_black_box_header, sim_init_level_flight,
    sim_init_on_runway, state_digest_fnv1a as flight_state_digest,
    step_in_place as step_flight_in_place, BlackBoxHeader, BlackBoxRecorder, FlightFrameReport,
    FlightInputFrame, FlightPhase, FlightRenderScratch, FlightSimConfig, FlightSimError,
    FlightSimState, MAX_BLACK_BOX_BYTES, MAX_BLACK_BOX_FRAMES, MAX_STEP_DT_NS,
};
use game_labyrinth3d::{
    frame_digest_fnv1a as labyrinth_frame_digest, render_frame_into as render_labyrinth_into,
    state_digest_fnv1a as labyrinth_state_digest, step_in_place as step_labyrinth_in_place,
    LabyrinthAssets, LabyrinthError, LabyrinthInput, LabyrinthRenderScratch, LabyrinthState,
    RenderReport as LabyrinthRenderReport, MAX_DT_NS as LABYRINTH_MAX_DT_NS,
};
use paint_instructions::PaintScene;
use pixel_container::PixelContainer;
use render3d_gpu_bridge::{
    BackendPreference, ClipSpace, DepthBufferMut, PostProcessMode, RenderTargetSpec,
};
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use terrain_lod::{
    Heightfield, HeightfieldMut, HeightfieldSpec, LodParams, RunwaySpec, TerrainError,
};
use window_cadence_input::{
    decode_stream_from_bytes, encode_stream_into, replay_stream_verify, CadenceConfig,
    CadenceInputError, CadenceScheduler, DeadzoneConfig, GameInputFrame, InputNormalizer,
    InputStreamFrame, InputStreamHeader, InputStreamRecorder, RawInputSample, RefreshRate,
    StreamReplayReport, AXIS_POINTER_DELTA_X, DEFAULT_VSYNC_PHASE_LOCK_NS, MAX_STREAM_BYTES,
    MAX_STREAM_FRAMES,
};
use window_core::{
    ElementState, Key, LogicalSize, ModifiersState, NamedKey, PointerButton, Window, WindowBackend,
    WindowBuilder, WindowError, WindowEvent,
};

/// Button action slot 0: Forward / Pitch Nose Down.
pub const BTN_FORWARD: u8 = 0;
/// Button action slot 1: Backward / Pitch Nose Up.
pub const BTN_BACKWARD: u8 = 1;
/// Button action slot 2: Strafe Left / Roll Left.
pub const BTN_STRAFE_LEFT: u8 = 2;
/// Button action slot 3: Strafe Right / Roll Right.
pub const BTN_STRAFE_RIGHT: u8 = 3;
/// Button action slot 4: Turn Left / Yaw Left.
pub const BTN_TURN_LEFT: u8 = 4;
/// Button action slot 5: Turn Right / Yaw Right.
pub const BTN_TURN_RIGHT: u8 = 5;
/// Button action slot 6: Primary Action / Interact / Boost.
pub const BTN_ACTION: u8 = 6;
/// Button action slot 7: Throttle Up (Flight Simulator).
pub const BTN_THROTTLE_UP: u8 = 7;
/// Button action slot 8: Throttle Down (Flight Simulator).
pub const BTN_THROTTLE_DOWN: u8 = 8;
/// Button action slot 9: Rudder Left (Flight Simulator).
pub const BTN_RUDDER_LEFT: u8 = 9;
/// Button action slot 10: Rudder Right (Flight Simulator).
pub const BTN_RUDDER_RIGHT: u8 = 10;
/// Button action slot 11: Flaps Toggle (Flight Simulator).
pub const BTN_FLAPS: u8 = 11;
/// Button action slot 12: Wheel Brake (Flight Simulator).
pub const BTN_BRAKE: u8 = 12;
/// Button action slot 13: Gear Retract (Flight Simulator).
pub const BTN_GEAR_UP: u8 = 13;
/// Button action slot 14: Quit Session.
pub const BTN_QUIT: u8 = 14;

const SCANCODE_FORWARD: u32 = 1;
const SCANCODE_BACKWARD: u32 = 2;
const SCANCODE_STRAFE_LEFT: u32 = 3;
const SCANCODE_STRAFE_RIGHT: u32 = 4;
const SCANCODE_TURN_LEFT: u32 = 5;
const SCANCODE_TURN_RIGHT: u32 = 6;
const SCANCODE_ACTION: u32 = 7;
const SCANCODE_THROTTLE_UP: u32 = 8;
const SCANCODE_THROTTLE_DOWN: u32 = 9;
const SCANCODE_RUDDER_LEFT: u32 = 10;
const SCANCODE_RUDDER_RIGHT: u32 = 11;
const SCANCODE_FLAPS: u32 = 12;
const SCANCODE_BRAKE: u32 = 13;
const SCANCODE_GEAR_UP: u32 = 14;
const SCANCODE_QUIT: u32 = 15;

/// Typed errors returned by the 3D shell host controller and session runners.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellError {
    /// Underlying Labyrinth 3D simulation or render error.
    Labyrinth(LabyrinthError),
    /// Underlying Flight Simulator simulation or render error.
    FlightSim(FlightSimError),
    /// Terrain heightfield construction error.
    Terrain(TerrainError),
    /// Cockpit HUD paint scene construction error.
    Hud(HudError),
    /// `window-cadence-input` error.
    CadenceInput(CadenceInputError),
    /// `window-core` backend error.
    Window(WindowError),
    /// Presentation or ASCII lowering pipeline error.
    Render(RenderPipelineError),
    /// `game-clock` configuration error.
    Clock(game_clock::ClockError),
    /// Bounded stdin read error (`LineTooLong`, `StreamFlood`, `InvalidUtf8`).
    BoundedInput(BoundedReadError),
    /// Invalid scripted command syntax.
    InvalidScriptCommand(String),
    /// Exceeded `MAX_INVALID_ATTEMPTS` consecutive invalid interactive inputs (`CWE-835`).
    TooManyInvalidAttempts,
    /// Single-frame `WindowEvent` batch exceeded `MAX_EVENTS_PER_FRAME` (`CWE-400`).
    TooManyEventsInFrame,
    /// `WCIS` stream file exceeded `MAX_STREAM_BYTES` (`CWE-400`).
    StreamTooLarge,
    /// `GFDR` black-box file exceeded `MAX_BLACK_BOX_BYTES` (`CWE-400`).
    FdrTooLarge,
    /// Requested `--frames` exceeded `MAX_DEMO_FRAMES` (`CWE-400`).
    FramesOutOfRange(u32),
    /// `--mode window` requested on a headless/unsupported platform (e.g., Linux CI).
    UnsupportedWindowPlatform,
    /// `--mode window` combined with an incompatible run mode (`Scripted`, `ReplayStream`, or `ReplayFdr`).
    UnsupportedWindowRunMode(RunMode),
    /// `GFDR` black-box operation requested for non-Flight title.
    UnsupportedFdrTitle(GameTitle),
    /// Filesystem or stdout I/O error (excluding `BrokenPipe`).
    Io(String),
}

impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Labyrinth(e) => write!(f, "labyrinth3d error: {e}"),
            Self::FlightSim(e) => write!(f, "flight-sim error: {e:?}"),
            Self::Terrain(e) => write!(f, "terrain-lod error: {e}"),
            Self::Hud(e) => write!(f, "cockpit-hud error: {e}"),
            Self::CadenceInput(e) => write!(f, "cadence/input error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Render(e) => write!(f, "render pipeline error: {e}"),
            Self::Clock(e) => write!(f, "game clock error: {e}"),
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
            Self::FdrTooLarge => {
                write!(
                    f,
                    "GFDR black-box file exceeded MAX_BLACK_BOX_BYTES ({MAX_BLACK_BOX_BYTES})"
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
            Self::UnsupportedFdrTitle(title) => {
                write!(f, "GFDR black-box recording is unsupported for '{title}'")
            }
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for ShellError {}

impl From<LabyrinthError> for ShellError {
    fn from(value: LabyrinthError) -> Self {
        Self::Labyrinth(value)
    }
}

impl From<FlightSimError> for ShellError {
    fn from(value: FlightSimError) -> Self {
        Self::FlightSim(value)
    }
}

impl From<TerrainError> for ShellError {
    fn from(value: TerrainError) -> Self {
        Self::Terrain(value)
    }
}

impl From<HudError> for ShellError {
    fn from(value: HudError) -> Self {
        Self::Hud(value)
    }
}

impl From<CadenceInputError> for ShellError {
    fn from(value: CadenceInputError) -> Self {
        Self::CadenceInput(value)
    }
}

impl From<WindowError> for ShellError {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}

impl From<RenderPipelineError> for ShellError {
    fn from(value: RenderPipelineError) -> Self {
        Self::Render(value)
    }
}

impl From<game_clock::ClockError> for ShellError {
    fn from(value: game_clock::ClockError) -> Self {
        Self::Clock(value)
    }
}

impl From<BoundedReadError> for ShellError {
    fn from(value: BoundedReadError) -> Self {
        Self::BoundedInput(value)
    }
}

impl From<io::Error> for ShellError {
    fn from(value: io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

/// Heap-owned state, assets, and render scratch for `game-labyrinth3d`.
pub struct LabyrinthSession {
    /// Deterministic labyrinth state.
    pub state: LabyrinthState,
    /// Default texture & FOV asset pack.
    pub assets: LabyrinthAssets,
    /// Pre-allocated dual-renderer scratch buffers.
    pub scratch: LabyrinthRenderScratch,
    /// Most recent render report.
    pub last_report: Option<LabyrinthRenderReport>,
}

/// Heap-owned state, terrain, HUD scene, FDR recorder, and scratch for `game-flight-sim`.
pub struct FlightSession {
    /// Initial flight scenario (`Runway` or `Level`).
    pub scenario: FlightScenario,
    /// Deterministic 6-DOF flight simulator state.
    pub state: FlightSimState,
    /// Heightfield specification.
    pub spec: HeightfieldSpec,
    /// Owned terrain height samples (`spec.spec_vertex_count()`).
    pub heights: Vec<f64>,
    /// Runway geometry specification.
    pub runway: RunwaySpec,
    /// Cockpit HUD configuration.
    pub hud_config: HudConfig,
    /// Pre-allocated terrain LOD + 3D bridge + HUD scratch buffers.
    pub scratch: FlightRenderScratch,
    /// Pre-allocated retained `PaintScene` updated by `game-flight-sim`.
    pub hud_scene: PaintScene,
    /// Optional black-box `GFDR` recorder.
    pub fdr_recorder: Option<BlackBoxRecorder>,
    /// Most recent terrain + HUD frame report.
    pub last_report: Option<FlightFrameReport>,
}

impl FlightSession {
    fn build_terrain(
        terrain_seed: u64,
    ) -> Result<(HeightfieldSpec, Vec<f64>, RunwaySpec), ShellError> {
        let spec = HeightfieldSpec::spec_new(4, 250.0, -2000.0, -2000.0)?;
        let vcount = spec.spec_vertex_count()?;
        let mut heights = vec![0.0_f64; vcount];
        let runway = RunwaySpec::runway_new(0.0, 0.0, 0.0, 2000.0, 80.0, 30.0, 0.0)?;
        {
            let mut hmut = HeightfieldMut::from_heights_mut(spec, &mut heights)?;
            hmut.synthesize_fbm(terrain_seed, 0.0, 80.0, 0.0008, 4, 0.5, 2.0)?;
            hmut.place_runway(&runway)?;
        }
        Ok((spec, heights, runway))
    }

    fn new(
        seed: u64,
        terrain_seed: u64,
        scenario: FlightScenario,
        width: u32,
        height: u32,
        fdr_capacity: Option<usize>,
    ) -> Result<Self, ShellError> {
        let (spec, heights, runway) = Self::build_terrain(terrain_seed)?;
        let cfg = FlightSimConfig::sim_config_default(seed, terrain_seed);
        let state = match scenario {
            FlightScenario::Runway => sim_init_on_runway(cfg, &runway)?,
            FlightScenario::Level => sim_init_level_flight(cfg, 400.0, 55.0)?,
        };
        let fdr_recorder = match fdr_capacity {
            Some(cap) => {
                let capped = cap.min(MAX_BLACK_BOX_FRAMES);
                let header = state.sim_state_black_box_header()?;
                Some(BlackBoxRecorder::recorder_with_capacity(header, capped)?)
            }
            None => None,
        };

        let hud_config =
            HudConfig::hud_config_default(f64::from(width.max(64)), f64::from(height.max(64)))?;
        let scratch = FlightRenderScratch::flight_scratch_with_capacity(
            256,
            spec.spec_vertex_count()?,
            1024,
            width,
            height,
            2048,
        )?;
        let hud_scene = prepare_paint_scene(&hud_config)?;

        Ok(Self {
            scenario,
            state,
            spec,
            heights,
            runway,
            hud_config,
            scratch,
            hud_scene,
            fdr_recorder,
            last_report: None,
        })
    }

    fn from_black_box_header(
        header: &BlackBoxHeader,
        width: u32,
        height: u32,
    ) -> Result<Self, ShellError> {
        let (spec, heights, runway) = Self::build_terrain(header.terrain_seed)?;
        let state = sim_init_from_black_box_header(header, &runway)?;
        let scenario = match header.initial_mode {
            game_flight_sim::InitialFlightMode::OnRunway => FlightScenario::Runway,
            game_flight_sim::InitialFlightMode::LevelTrim => FlightScenario::Level,
        };
        let hud_config =
            HudConfig::hud_config_default(f64::from(width.max(64)), f64::from(height.max(64)))?;
        let scratch = FlightRenderScratch::flight_scratch_with_capacity(
            256,
            spec.spec_vertex_count()?,
            1024,
            width,
            height,
            2048,
        )?;
        let hud_scene = prepare_paint_scene(&hud_config)?;

        Ok(Self {
            scenario,
            state,
            spec,
            heights,
            runway,
            hud_config,
            scratch,
            hud_scene,
            fdr_recorder: None,
            last_report: None,
        })
    }
}

/// Active boxed 3D simulation session owned by [`ShellHost`].
pub enum ActiveGameState {
    /// Boxed Labyrinth 3D session.
    Labyrinth3d(Box<LabyrinthSession>),
    /// Boxed 6-DOF Flight Simulator session.
    FlightSim(Box<FlightSession>),
}

/// Summary telemetry produced after executing a 3D shell session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    /// Title executed.
    pub title: GameTitle,
    /// Execution mode used.
    pub run_mode: RunMode,
    /// Presentation mode used.
    pub presentation: PresentationMode,
    /// Configured refresh rate in Hz.
    pub refresh_hz: u16,
    /// Framebuffer width in pixels.
    pub width: u32,
    /// Framebuffer height in pixels.
    pub height: u32,
    /// Total display frames rendered.
    pub frames_rendered: u64,
    /// Total fixed simulation ticks executed.
    pub sim_ticks: u64,
    /// FNV-1a digest of the final software RGBA8 framebuffer.
    pub final_framebuffer_digest: u64,
    /// FNV-1a digest of the final simulation state.
    pub final_state_digest: u64,
    /// Optional `WCIS` stream verification digest if recorded or replayed.
    pub stream_digest_fnv1a: Option<u64>,
    /// Optional `GFDR` black-box verification digest if recorded or replayed.
    pub fdr_digest_fnv1a: Option<u64>,
    /// Concise title-specific score / flight telemetry status string.
    pub game_status: String,
    /// Final ASCII viewport (populated when `mode == PresentationMode::Ascii`).
    pub final_ascii: Option<String>,
}

impl RunSummary {
    /// Format a deterministic, single-line status report suitable for stdout.
    pub fn format_report_line(&self) -> String {
        let mut line = format!(
            "play-3d game={} run={} mode={} hz={} res={}x{} frames={} sim_ticks={} fb_hash={:#018x} state_hash={:#018x} {}",
            self.title,
            self.run_mode.slug(),
            self.presentation,
            self.refresh_hz,
            self.width,
            self.height,
            self.frames_rendered,
            self.sim_ticks,
            self.final_framebuffer_digest,
            self.final_state_digest,
            self.game_status,
        );
        if let Some(digest) = self.stream_digest_fnv1a {
            line.push_str(&format!(" wcis_hash={digest:#018x}"));
        }
        if let Some(digest) = self.fdr_digest_fnv1a {
            line.push_str(&format!(" gfdr_hash={digest:#018x}"));
        }
        line.push('\n');
        line
    }
}

/// Unified deterministic 3D host controller wiring `window-core`,
/// `window-cadence-input` (`UI11b`), simulation, software 3D rendering,
/// `paint-vm-ascii` / luminance ASCII presentation, and `WCIS` / `GFDR` streams.
pub struct ShellHost {
    title: GameTitle,
    refresh_rate: RefreshRate,
    labyrinth_renderer: LabyrinthRenderer,
    flight_camera: FlightCamera,
    game: ActiveGameState,
    scheduler: CadenceScheduler,
    normalizer: Box<InputNormalizer>,
    recorder: Option<Box<InputStreamRecorder>>,
    framebuffer: Box<PixelContainer>,
    zbuffer: Vec<f64>,
    frame_index: u64,
    sim_ticks_total: u64,
    last_framebuffer_digest: u64,
    last_state_digest: u64,
    last_ascii_frame: Option<String>,
    quit_requested: bool,
}

impl ShellHost {
    /// Construct a new [`ShellHost`] from a validated [`ShellConfig`].
    pub fn new(
        config: &ShellConfig,
        record_stream_cap: Option<usize>,
        record_fdr_cap: Option<usize>,
    ) -> Result<Self, ShellError> {
        let cadence_cfg = build_cadence_config(config.refresh_rate)?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;

        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = Box::new(InputNormalizer::normalizer_new(0, deadzone)?);
        bind_default_scancodes(&mut normalizer)?;

        let recorder = match record_stream_cap {
            Some(cap) => {
                let capped = cap.min(MAX_STREAM_FRAMES);
                let header = InputStreamHeader::stream_header_new(&cadence_cfg, deadzone, 0)?;
                Some(Box::new(
                    InputStreamRecorder::stream_recorder_with_capacity(header, capped)?,
                ))
            }
            None => None,
        };

        let framebuffer = Box::new(allocate_framebuffer(config.width, config.height)?);
        let zbuffer = allocate_zbuffer(config.width, config.height)?;

        let game = match config.title {
            GameTitle::Labyrinth3d => {
                if record_fdr_cap.is_some() {
                    return Err(ShellError::UnsupportedFdrTitle(config.title));
                }
                let state = LabyrinthState::state_build_demo(config.seed)?;
                let assets = LabyrinthAssets::assets_default()?;
                let scratch = LabyrinthRenderScratch::rscratch_for_state(&state)?;
                ActiveGameState::Labyrinth3d(Box::new(LabyrinthSession {
                    state,
                    assets,
                    scratch,
                    last_report: None,
                }))
            }
            GameTitle::FlightSim => ActiveGameState::FlightSim(Box::new(FlightSession::new(
                config.seed,
                config.terrain_seed,
                config.scenario,
                config.width,
                config.height,
                record_fdr_cap,
            )?)),
        };

        Self::finish_init(
            config.title,
            config.refresh_rate,
            config.renderer,
            config.camera,
            game,
            scheduler,
            normalizer,
            recorder,
            framebuffer,
            zbuffer,
        )
    }

    fn from_flight_session(
        config: &ShellConfig,
        session: FlightSession,
    ) -> Result<Self, ShellError> {
        let cadence_cfg = build_cadence_config(config.refresh_rate)?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;
        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = Box::new(InputNormalizer::normalizer_new(0, deadzone)?);
        bind_default_scancodes(&mut normalizer)?;
        let framebuffer = Box::new(allocate_framebuffer(config.width, config.height)?);
        let zbuffer = allocate_zbuffer(config.width, config.height)?;

        Self::finish_init(
            GameTitle::FlightSim,
            config.refresh_rate,
            config.renderer,
            config.camera,
            ActiveGameState::FlightSim(Box::new(session)),
            scheduler,
            normalizer,
            None,
            framebuffer,
            zbuffer,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_init(
        title: GameTitle,
        refresh_rate: RefreshRate,
        labyrinth_renderer: LabyrinthRenderer,
        flight_camera: FlightCamera,
        game: ActiveGameState,
        scheduler: CadenceScheduler,
        normalizer: Box<InputNormalizer>,
        recorder: Option<Box<InputStreamRecorder>>,
        framebuffer: Box<PixelContainer>,
        zbuffer: Vec<f64>,
    ) -> Result<Self, ShellError> {
        let initial_state_digest = match &game {
            ActiveGameState::Labyrinth3d(s) => labyrinth_state_digest(&s.state),
            ActiveGameState::FlightSim(s) => flight_state_digest(&s.state)?,
        };

        let mut host = Self {
            title,
            refresh_rate,
            labyrinth_renderer,
            flight_camera,
            game,
            scheduler,
            normalizer,
            recorder,
            framebuffer,
            zbuffer,
            frame_index: 0,
            sim_ticks_total: 0,
            last_framebuffer_digest: 0,
            last_state_digest: initial_state_digest,
            last_ascii_frame: None,
            quit_requested: false,
        };
        host.refresh_presentation(false)?;
        Ok(host)
    }

    /// Borrow the active game session state.
    pub fn game(&self) -> &ActiveGameState {
        &self.game
    }

    /// Borrow the software RGBA8 framebuffer (`PixelContainer`).
    pub fn framebuffer(&self) -> &PixelContainer {
        &self.framebuffer
    }

    /// Borrow the optional `WCIS` v1 [`InputStreamRecorder`].
    pub fn stream_recorder(&self) -> Option<&InputStreamRecorder> {
        self.recorder.as_deref()
    }

    /// Borrow the optional `GFDR` v1 [`BlackBoxRecorder`] (Flight Simulator only).
    pub fn fdr_recorder(&self) -> Option<&BlackBoxRecorder> {
        match &self.game {
            ActiveGameState::FlightSim(s) => s.fdr_recorder.as_ref(),
            ActiveGameState::Labyrinth3d(_) => None,
        }
    }

    /// Whether a quit event (`Escape`/`Q`/`CloseRequested`) has been observed.
    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// Step the host by one cadence frame using `window_core::WindowEvent`s.
    ///
    /// Strictly atomic on `Err`: validates all events (including finite
    /// `PointerMoved` coordinates), cadence timestamp monotonicity, input
    /// normalization, and simulation step before mutating `quit_requested`,
    /// `scheduler`, `normalizer`, or `recorder`.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        now_ns: u64,
        demo_ai: bool,
        render_ascii_flag: bool,
    ) -> Result<(), ShellError> {
        if events.len() > MAX_EVENTS_PER_FRAME {
            return Err(ShellError::TooManyEventsInFrame);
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

        let pending_entry = match self.recorder.as_deref() {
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
        if let (Some(rec), Some(entry)) = (self.recorder.as_deref_mut(), pending_entry) {
            rec.stream_recorder_push(entry)?;
        }

        Ok(())
    }

    /// Step the host directly from a pre-normalized [`GameInputFrame`] (used by `WCIS` replay).
    ///
    /// Strictly atomic on `Err`: validates cadence and simulation step before
    /// committing `scheduler` or `quit_requested`.
    pub fn step_with_input_frame(
        &mut self,
        input_frame: &GameInputFrame,
        render_ascii_flag: bool,
    ) -> Result<(), ShellError> {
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

    fn step_flight_with_explicit_input(
        &mut self,
        input: &FlightInputFrame,
        render_ascii_flag: bool,
    ) -> Result<(), ShellError> {
        if let ActiveGameState::FlightSim(session) = &mut self.game {
            let hf = Heightfield::from_heights(session.spec, &session.heights)?;
            let rep = step_flight_in_place(&mut session.state, &hf, &session.runway, input, None)?;
            self.sim_ticks_total = self
                .sim_ticks_total
                .saturating_add(u64::from(rep.substeps_run));
            self.last_state_digest = rep.state_digest_fnv1a;
            self.refresh_presentation(render_ascii_flag)?;
            self.frame_index = self.frame_index.saturating_add(1);
            Ok(())
        } else {
            Err(ShellError::UnsupportedFdrTitle(self.title))
        }
    }

    fn step_simulation_and_present(
        &mut self,
        input_frame: &GameInputFrame,
        delta_ns: u64,
        demo_ai: bool,
        render_ascii_flag: bool,
    ) -> Result<(), ShellError> {
        let frame_num = self.frame_index;
        match &mut self.game {
            ActiveGameState::Labyrinth3d(session) => {
                let input = frame_to_labyrinth_input(
                    input_frame,
                    &session.state,
                    frame_num,
                    demo_ai,
                    delta_ns,
                )?;
                let outcome = step_labyrinth_in_place(&mut session.state, input)?;
                self.sim_ticks_total = self
                    .sim_ticks_total
                    .saturating_add(u64::from(outcome.ticks_simulated));
                self.last_state_digest = outcome.state_digest;
            }
            ActiveGameState::FlightSim(session) => {
                if delta_ns > 0 {
                    let dt_ns = delta_ns.min(MAX_STEP_DT_NS);
                    let input = frame_to_flight_input(
                        input_frame,
                        &session.state,
                        session.scenario,
                        frame_num,
                        demo_ai,
                        dt_ns,
                    );
                    let hf = Heightfield::from_heights(session.spec, &session.heights)?;
                    let rep = step_flight_in_place(
                        &mut session.state,
                        &hf,
                        &session.runway,
                        &input,
                        session.fdr_recorder.as_mut(),
                    )?;
                    self.sim_ticks_total = self
                        .sim_ticks_total
                        .saturating_add(u64::from(rep.substeps_run));
                    self.last_state_digest = rep.state_digest_fnv1a;
                }
            }
        }

        self.refresh_presentation(render_ascii_flag)?;
        self.frame_index = self.frame_index.saturating_add(1);
        Ok(())
    }

    fn refresh_presentation(&mut self, render_ascii_flag: bool) -> Result<(), ShellError> {
        match &mut self.game {
            ActiveGameState::Labyrinth3d(session) => {
                let mode = self.labyrinth_renderer.to_render_mode();
                let report = render_labyrinth_into(
                    &session.state,
                    &session.assets,
                    mode,
                    &mut session.scratch,
                    &mut self.zbuffer,
                    &mut self.framebuffer,
                )?;
                self.last_framebuffer_digest = labyrinth_frame_digest(&self.framebuffer);
                session.last_report = Some(report);
                if render_ascii_flag {
                    self.last_ascii_frame = Some(render_labyrinth_ascii(
                        &self.framebuffer,
                        &session.state,
                        mode,
                    )?);
                }
            }
            ActiveGameState::FlightSim(session) => {
                let hf = Heightfield::from_heights(session.spec, &session.heights)?;
                let target = RenderTargetSpec {
                    width: self.framebuffer.width,
                    height: self.framebuffer.height,
                    clear_color: [110, 170, 228, 255],
                    clear_depth: 1.0,
                    clip_space: ClipSpace::OpenGl,
                    post_process: PostProcessMode::Identity,
                };
                let proj_scale = f64::from(target.height).max(32.0) * 0.5;
                let lod_params = LodParams::lod_params_new(
                    session.state.body.position,
                    2.0,
                    proj_scale,
                    4,
                    256,
                    1024,
                    None,
                )?;
                let pixel_count = (target.width as usize) * (target.height as usize);
                let report = render_flight_into(
                    &session.state,
                    &hf,
                    &lod_params,
                    &session.hud_config,
                    &target,
                    BackendPreference::ForceSoftware,
                    self.flight_camera.to_camera_mode(),
                    &mut self.framebuffer,
                    DepthBufferMut::F64(&mut self.zbuffer[..pixel_count]),
                    &mut session.scratch,
                    Some(&mut session.hud_scene),
                )?;
                self.last_framebuffer_digest = report.combined_digest_fnv1a;
                session.last_report = Some(report);
                if render_ascii_flag {
                    self.last_ascii_frame = Some(render_flight_ascii(
                        &self.framebuffer,
                        &session.hud_scene,
                        &session.state,
                    )?);
                }
            }
        }
        Ok(())
    }

    /// Build a [`RunSummary`] reflecting the current host state.
    pub fn summary(
        &self,
        run_mode: RunMode,
        presentation: PresentationMode,
        stream_digest_fnv1a: Option<u64>,
        fdr_digest_fnv1a: Option<u64>,
    ) -> RunSummary {
        let game_status = match &self.game {
            ActiveGameState::Labyrinth3d(s) => {
                format!(
                    "renderer={} status={:?} hp={}/{} score={} keys={:#04x}",
                    self.labyrinth_renderer,
                    s.state.status,
                    s.state.player.hp,
                    s.state.player.max_hp,
                    s.state.player.score,
                    s.state.player.key_mask,
                )
            }
            ActiveGameState::FlightSim(s) => {
                format!(
                    "scenario={} camera={} phase={:?} agl_m={:.2} fuel_kg={:.3} tas_mps={:.2}",
                    s.scenario,
                    self.flight_camera,
                    s.state.phase,
                    s.state.last_agl_m,
                    s.state.fuel_kg,
                    s.state.last_air_data.true_airspeed_mps,
                )
            }
        };

        RunSummary {
            title: self.title,
            run_mode,
            presentation,
            refresh_hz: self.refresh_rate.refresh_hz(),
            width: self.framebuffer.width,
            height: self.framebuffer.height,
            frames_rendered: self.frame_index,
            sim_ticks: self.sim_ticks_total,
            final_framebuffer_digest: self.last_framebuffer_digest,
            final_state_digest: self.last_state_digest,
            stream_digest_fnv1a,
            fdr_digest_fnv1a,
            game_status,
            final_ascii: self.last_ascii_frame.clone(),
        }
    }
}

/// Build a validated [`CadenceConfig`] for `refresh_rate` at 60 Hz fixed simulation ticks.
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
    normalizer.normalizer_bind_scancode(SCANCODE_FORWARD, BTN_FORWARD)?;
    normalizer.normalizer_bind_scancode(SCANCODE_BACKWARD, BTN_BACKWARD)?;
    normalizer.normalizer_bind_scancode(SCANCODE_STRAFE_LEFT, BTN_STRAFE_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_STRAFE_RIGHT, BTN_STRAFE_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_TURN_LEFT, BTN_TURN_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_TURN_RIGHT, BTN_TURN_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_ACTION, BTN_ACTION)?;
    normalizer.normalizer_bind_scancode(SCANCODE_THROTTLE_UP, BTN_THROTTLE_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_THROTTLE_DOWN, BTN_THROTTLE_DOWN)?;
    normalizer.normalizer_bind_scancode(SCANCODE_RUDDER_LEFT, BTN_RUDDER_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_RUDDER_RIGHT, BTN_RUDDER_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_FLAPS, BTN_FLAPS)?;
    normalizer.normalizer_bind_scancode(SCANCODE_BRAKE, BTN_BRAKE)?;
    normalizer.normalizer_bind_scancode(SCANCODE_GEAR_UP, BTN_GEAR_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_QUIT, BTN_QUIT)?;
    Ok(())
}

/// Translate one `window_core::WindowEvent` into an optional [`RawInputSample`].
pub fn window_event_to_raw_sample(
    event: &WindowEvent,
    event_ns: u64,
    player: u16,
) -> Result<Option<RawInputSample>, ShellError> {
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
                return Err(ShellError::CadenceInput(CadenceInputError::NonFiniteInput));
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
        Key::Named(NamedKey::ArrowUp) => Some(SCANCODE_FORWARD),
        Key::Named(NamedKey::ArrowDown) => Some(SCANCODE_BACKWARD),
        Key::Named(NamedKey::ArrowLeft) => Some(SCANCODE_TURN_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SCANCODE_TURN_RIGHT),
        Key::Named(NamedKey::Space) | Key::Named(NamedKey::Enter) => Some(SCANCODE_ACTION),
        Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Backspace) => Some(SCANCODE_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "w" | "W" => Some(SCANCODE_FORWARD),
            "s" | "S" => Some(SCANCODE_BACKWARD),
            "a" | "A" => Some(SCANCODE_STRAFE_LEFT),
            "d" | "D" => Some(SCANCODE_STRAFE_RIGHT),
            "j" | "J" => Some(SCANCODE_TURN_LEFT),
            "l" | "L" => Some(SCANCODE_TURN_RIGHT),
            "e" | "E" => Some(SCANCODE_ACTION),
            "i" | "I" => Some(SCANCODE_THROTTLE_UP),
            "k" | "K" => Some(SCANCODE_THROTTLE_DOWN),
            "z" | "Z" => Some(SCANCODE_RUDDER_LEFT),
            "c" | "C" => Some(SCANCODE_RUDDER_RIGHT),
            "f" | "F" => Some(SCANCODE_FLAPS),
            "b" | "B" => Some(SCANCODE_BRAKE),
            "g" | "G" => Some(SCANCODE_GEAR_UP),
            "q" | "Q" => Some(SCANCODE_QUIT),
            _ => None,
        },
        _ => None,
    }
}

fn button_held(frame: &GameInputFrame, slot: u8) -> bool {
    (frame.held_buttons & (1_u64 << slot)) != 0
}

fn frame_to_labyrinth_input(
    frame: &GameInputFrame,
    state: &LabyrinthState,
    frame_num: u64,
    demo_ai: bool,
    delta_ns: u64,
) -> Result<LabyrinthInput, LabyrinthError> {
    let dt_ns = delta_ns.min(LABYRINTH_MAX_DT_NS);
    if demo_ai {
        let phase = (frame_num / 35) % 4;
        let turn = match phase {
            1 => 0.45,
            3 => -0.35,
            _ => 0.0,
        };
        let forward = if state.player.hp > 0 { 0.85 } else { 0.0 };
        let interact = frame_num.is_multiple_of(8);
        return LabyrinthInput::input_new(forward, 0.0, turn, interact, dt_ns);
    }

    let forward = if button_held(frame, BTN_FORWARD) {
        1.0
    } else if button_held(frame, BTN_BACKWARD) {
        -1.0
    } else {
        0.0
    };
    let strafe = if button_held(frame, BTN_STRAFE_RIGHT) {
        1.0
    } else if button_held(frame, BTN_STRAFE_LEFT) {
        -1.0
    } else {
        0.0
    };
    let key_turn = if button_held(frame, BTN_TURN_LEFT) {
        -1.0
    } else if button_held(frame, BTN_TURN_RIGHT) {
        1.0
    } else {
        0.0
    };
    let pointer_dx = f64::from(frame.axes[usize::from(AXIS_POINTER_DELTA_X)]) / 32767.0;
    let turn = (key_turn + pointer_dx).clamp(-1.0, 1.0);
    let interact = button_held(frame, BTN_ACTION);

    LabyrinthInput::input_new(forward, strafe, turn, interact, dt_ns)
}

fn frame_to_flight_input(
    frame: &GameInputFrame,
    state: &FlightSimState,
    scenario: FlightScenario,
    frame_num: u64,
    demo_ai: bool,
    dt_ns: u64,
) -> FlightInputFrame {
    if demo_ai {
        return match scenario {
            FlightScenario::Runway => {
                let rotate = if frame_num >= 120 { 0.35 } else { 0.0 };
                FlightInputFrame {
                    dt_ns,
                    elevator: rotate,
                    aileron: 0.0,
                    rudder: 0.0,
                    throttle: 1.0,
                    flaps: 0.25,
                    brake: 0.0,
                    gear_down: state.last_agl_m < 25.0,
                }
            }
            FlightScenario::Level => {
                let gentle_bank = if (frame_num / 60).is_multiple_of(2) {
                    0.05
                } else {
                    -0.05
                };
                FlightInputFrame {
                    dt_ns,
                    elevator: 0.02,
                    aileron: gentle_bank,
                    rudder: 0.0,
                    throttle: 0.60,
                    flaps: 0.0,
                    brake: 0.0,
                    gear_down: false,
                }
            }
        };
    }

    let elevator = if button_held(frame, BTN_BACKWARD) {
        0.5
    } else if button_held(frame, BTN_FORWARD) {
        -0.5
    } else {
        0.0
    };
    let aileron = if button_held(frame, BTN_STRAFE_RIGHT) || button_held(frame, BTN_TURN_RIGHT) {
        0.5
    } else if button_held(frame, BTN_STRAFE_LEFT) || button_held(frame, BTN_TURN_LEFT) {
        -0.5
    } else {
        0.0
    };
    let rudder = if button_held(frame, BTN_RUDDER_RIGHT) {
        0.4
    } else if button_held(frame, BTN_RUDDER_LEFT) {
        -0.4
    } else {
        0.0
    };
    let throttle = if button_held(frame, BTN_THROTTLE_UP) || button_held(frame, BTN_ACTION) {
        1.0
    } else if button_held(frame, BTN_THROTTLE_DOWN) {
        0.0
    } else {
        0.55
    };
    let flaps = if button_held(frame, BTN_FLAPS) {
        0.5
    } else {
        0.0
    };
    let brake = if button_held(frame, BTN_BRAKE) {
        0.8
    } else {
        0.0
    };
    let gear_down = !button_held(frame, BTN_GEAR_UP)
        && matches!(
            state.phase,
            FlightPhase::OnRunway
                | FlightPhase::TakeoffRoll
                | FlightPhase::Approach
                | FlightPhase::Landed
        );

    FlightInputFrame {
        dt_ns,
        elevator,
        aileron,
        rudder,
        throttle,
        flaps,
        brake,
        gear_down,
    }
}

/// Parsed command for `--scripted` or interactive execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptCommand {
    /// Move forward / pitch nose down for 1 frame.
    Forward,
    /// Move backward / pitch nose up for 1 frame.
    Backward,
    /// Strafe left / roll left for 1 frame.
    StrafeLeft,
    /// Strafe right / roll right for 1 frame.
    StrafeRight,
    /// Turn left / yaw left for 1 frame.
    TurnLeft,
    /// Turn right / yaw right for 1 frame.
    TurnRight,
    /// Primary action / interact / full throttle for 1 frame.
    Action,
    /// Throttle up for 1 frame.
    ThrottleUp,
    /// Throttle down for 1 frame.
    ThrottleDown,
    /// Apply flaps for 1 frame.
    Flaps,
    /// Apply wheel brakes for 1 frame.
    Brake,
    /// Retract gear for 1 frame.
    GearUp,
    /// Step N idle frames (`1..=MAX_DEMO_FRAMES`).
    Idle(u32),
    /// Terminate session cleanly.
    Quit,
}

/// Parse a single trimmed command line for `--scripted` or interactive mode.
pub fn parse_script_command(line: &str) -> Result<ScriptCommand, ShellError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(ScriptCommand::Idle(1));
    }
    let mut parts = trimmed.split_whitespace();
    let head = parts
        .next()
        .ok_or_else(|| ShellError::InvalidScriptCommand(trimmed.to_string()))?;
    let upper = head.to_ascii_uppercase();

    match upper.as_str() {
        "UP" | "U" | "FORWARD" | "W" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Forward)
        }
        "DOWN" | "D" | "BACKWARD" | "S" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Backward)
        }
        "LEFT" | "L" | "STRAFE_LEFT" | "A" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::StrafeLeft)
        }
        "RIGHT" | "R" | "STRAFE_RIGHT" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::StrafeRight)
        }
        "TURN_LEFT" | "J" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::TurnLeft)
        }
        "TURN_RIGHT" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::TurnRight)
        }
        "ACTION" | "INTERACT" | "E" | "SPACE" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Action)
        }
        "THROTTLE_UP" | "I" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::ThrottleUp)
        }
        "THROTTLE_DOWN" | "K" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::ThrottleDown)
        }
        "FLAPS" | "F" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Flaps)
        }
        "BRAKE" | "B" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Brake)
        }
        "GEAR_UP" | "G" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::GearUp)
        }
        "IDLE" | "HOLD" | "NOOP" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Idle(1))
        }
        "STEP" | "WAIT" => {
            let count_str = parts
                .next()
                .ok_or_else(|| ShellError::InvalidScriptCommand(trimmed.to_string()))?;
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            let count = count_str
                .parse::<u32>()
                .map_err(|_| ShellError::InvalidScriptCommand(trimmed.to_string()))?;
            if count == 0 || count > MAX_DEMO_FRAMES {
                return Err(ShellError::FramesOutOfRange(count));
            }
            Ok(ScriptCommand::Idle(count))
        }
        "QUIT" | "EXIT" => {
            ensure_no_extra_tokens(&mut parts, trimmed)?;
            Ok(ScriptCommand::Quit)
        }
        _ => Err(ShellError::InvalidScriptCommand(trimmed.to_string())),
    }
}

fn ensure_no_extra_tokens<'a, I>(parts: &mut I, original: &str) -> Result<(), ShellError>
where
    I: Iterator<Item = &'a str>,
{
    if parts.next().is_some() {
        return Err(ShellError::InvalidScriptCommand(original.to_string()));
    }
    Ok(())
}

fn command_to_window_events(cmd: ScriptCommand) -> Vec<WindowEvent> {
    let id = window_core::WindowId(1);
    let mods = ModifiersState::default();
    let release_named = [
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::Space,
        NamedKey::Escape,
    ];

    let mut events = Vec::with_capacity(16);
    for k in release_named {
        events.push(WindowEvent::Key {
            window_id: id,
            key: Key::Named(k),
            state: ElementState::Released,
            modifiers: mods,
            text: None,
        });
    }
    for ch in ["a", "d", "i", "k", "f", "b", "g"] {
        events.push(WindowEvent::Key {
            window_id: id,
            key: Key::Character(ch.to_string()),
            state: ElementState::Released,
            modifiers: mods,
            text: None,
        });
    }

    let press_key = match cmd {
        ScriptCommand::Forward => Some(Key::Named(NamedKey::ArrowUp)),
        ScriptCommand::Backward => Some(Key::Named(NamedKey::ArrowDown)),
        ScriptCommand::StrafeLeft => Some(Key::Character("a".to_string())),
        ScriptCommand::StrafeRight => Some(Key::Character("d".to_string())),
        ScriptCommand::TurnLeft => Some(Key::Named(NamedKey::ArrowLeft)),
        ScriptCommand::TurnRight => Some(Key::Named(NamedKey::ArrowRight)),
        ScriptCommand::Action => Some(Key::Named(NamedKey::Space)),
        ScriptCommand::ThrottleUp => Some(Key::Character("i".to_string())),
        ScriptCommand::ThrottleDown => Some(Key::Character("k".to_string())),
        ScriptCommand::Flaps => Some(Key::Character("f".to_string())),
        ScriptCommand::Brake => Some(Key::Character("b".to_string())),
        ScriptCommand::GearUp => Some(Key::Character("g".to_string())),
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
) -> Result<u64, ShellError> {
    let encoded_len = recorder.stream_recorder_encoded_len()?;
    if encoded_len > MAX_STREAM_BYTES {
        return Err(ShellError::StreamTooLarge);
    }
    let mut bytes = vec![0_u8; encoded_len];
    let written = encode_stream_into(recorder, &mut bytes)?;
    let mut file = File::create(path)?;
    file.write_all(&bytes[..written])?;
    file.flush()?;
    Ok(recorder.stream_recorder_digest_fnv1a()?)
}

/// Read and verify a `WCIS` v1 binary input stream from `path` with strict byte bounds (`CWE-400`).
pub fn read_and_verify_wcis_stream_file(
    path: &Path,
) -> Result<(InputStreamRecorder, StreamReplayReport), ShellError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_STREAM_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_STREAM_BYTES {
        return Err(ShellError::StreamTooLarge);
    }
    let recorder = decode_stream_from_bytes(&bytes)?;
    let report = replay_stream_verify(&recorder)?;
    Ok((recorder, report))
}

/// Write a [`BlackBoxRecorder`] to `path` as a hardened `GFDR` v1 binary blob.
pub fn write_gfdr_file(recorder: &BlackBoxRecorder, path: &Path) -> Result<u64, ShellError> {
    let encoded_len = recorder.recorder_encoded_len()?;
    if encoded_len > MAX_BLACK_BOX_BYTES {
        return Err(ShellError::FdrTooLarge);
    }
    let mut bytes = vec![0_u8; encoded_len];
    let written = encode_black_box_into(recorder, &mut bytes)?;
    let mut file = File::create(path)?;
    file.write_all(&bytes[..written])?;
    file.flush()?;
    Ok(recorder.recorder_digest_fnv1a()?)
}

/// Read and decode a `GFDR` v1 black-box flight recording from `path` with strict byte bounds (`CWE-400`).
pub fn read_gfdr_file(path: &Path) -> Result<BlackBoxRecorder, ShellError> {
    let file = File::open(path)?;
    let mut limited = file.take((MAX_BLACK_BOX_BYTES as u64).saturating_add(1));
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BLACK_BOX_BYTES {
        return Err(ShellError::FdrTooLarge);
    }
    Ok(decode_black_box_from_bytes(&bytes)?)
}

/// Execute a [`ShellConfig`] end-to-end using caller-supplied `reader` and `writer`.
pub fn run_shell_session<R: BufRead, W: Write>(
    config: &ShellConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<RunSummary, ShellError> {
    if config.frames > MAX_DEMO_FRAMES {
        return Err(ShellError::FramesOutOfRange(config.frames));
    }

    if config.mode == PresentationMode::Window {
        return run_window_mode_platform(config, writer);
    }

    let render_ascii = config.mode == PresentationMode::Ascii;
    let record_stream_cap = if config.record_stream.is_some() {
        Some((config.frames as usize).clamp(1, MAX_STREAM_FRAMES))
    } else {
        None
    };
    let record_fdr_cap = if config.record_fdr.is_some() {
        if config.title != GameTitle::FlightSim {
            return Err(ShellError::UnsupportedFdrTitle(config.title));
        }
        Some((config.frames as usize).clamp(1, MAX_BLACK_BOX_FRAMES))
    } else {
        None
    };

    let mut stream_digest: Option<u64> = None;
    let mut fdr_digest: Option<u64> = None;

    let host = match config.run_mode {
        RunMode::ReplayFdr => {
            if config.title != GameTitle::FlightSim {
                return Err(ShellError::UnsupportedFdrTitle(config.title));
            }
            let path = config
                .replay_fdr
                .as_ref()
                .ok_or_else(|| ShellError::Io("missing --replay-fdr path".to_string()))?;
            let fdr_recorder = read_gfdr_file(path)?;
            fdr_digest = Some(fdr_recorder.recorder_digest_fnv1a()?);

            let session = FlightSession::from_black_box_header(
                fdr_recorder.recorder_header(),
                config.width,
                config.height,
            )?;
            {
                let hf = Heightfield::from_heights(session.spec, &session.heights)?;
                let _verify =
                    replay_black_box_verify(&session.state, &hf, &session.runway, &fdr_recorder)?;
            }

            let mut replay_host = ShellHost::from_flight_session(config, session)?;
            let limit = (config.frames as usize).min(fdr_recorder.recorder_len());
            for entry in fdr_recorder.recorder_frames().iter().take(limit) {
                replay_host.step_flight_with_explicit_input(&entry.input, render_ascii)?;
            }
            replay_host
        }
        RunMode::ReplayStream => {
            let path = config
                .replay_stream
                .as_ref()
                .ok_or_else(|| ShellError::Io("missing --replay-stream path".to_string()))?;
            let (recorder, report) = read_and_verify_wcis_stream_file(path)?;
            stream_digest = Some(report.stream_digest_fnv1a);

            let mut replay_cfg = config.clone();
            replay_cfg.refresh_rate = recorder.stream_recorder_header().refresh_rate;
            let mut replay_host = ShellHost::new(&replay_cfg, None, record_fdr_cap)?;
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
            let mut h = ShellHost::new(config, record_stream_cap, record_fdr_cap)?;
            let interval_ns = config.refresh_rate.refresh_interval_ns()?;
            for frame_idx in 0..u64::from(config.frames) {
                let now_ns = frame_idx.saturating_mul(interval_ns);
                h.step_with_window_events(&[], now_ns, true, render_ascii)?;
            }
            h
        }
        RunMode::Scripted => {
            let mut h = ShellHost::new(config, record_stream_cap, record_fdr_cap)?;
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
            let mut h = ShellHost::new(config, record_stream_cap, record_fdr_cap)?;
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
                        return Err(ShellError::BoundedInput(BoundedReadError::StreamFlood));
                    }
                    Err(BoundedReadError::LineTooLong | BoundedReadError::InvalidUtf8) => {
                        invalid_streak = invalid_streak.saturating_add(1);
                        if invalid_streak >= MAX_INVALID_ATTEMPTS {
                            return Err(ShellError::TooManyInvalidAttempts);
                        }
                        continue;
                    }
                    Err(other) => return Err(ShellError::BoundedInput(other)),
                };

                let cmd = match parse_script_command(&line) {
                    Ok(c) => {
                        invalid_streak = 0;
                        c
                    }
                    Err(_) => {
                        invalid_streak = invalid_streak.saturating_add(1);
                        if invalid_streak >= MAX_INVALID_ATTEMPTS {
                            return Err(ShellError::TooManyInvalidAttempts);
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

    if let (Some(path), Some(rec)) = (config.record_stream.as_ref(), host.stream_recorder()) {
        stream_digest = Some(write_wcis_stream_file(rec, path)?);
    }
    if let (Some(path), Some(rec)) = (config.record_fdr.as_ref(), host.fdr_recorder()) {
        fdr_digest = Some(write_gfdr_file(rec, path)?);
    }

    let summary = host.summary(config.run_mode, config.mode, stream_digest, fdr_digest);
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
    host: &mut ShellHost,
    cmd: ScriptCommand,
    max_frames: u32,
    executed: &mut u32,
    interval_ns: u64,
    render_ascii: bool,
) -> Result<bool, ShellError> {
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

/// Execute a [`ShellConfig`] against a generic `window_core::WindowBackend` host.
///
/// Testable headlessly with a mock [`WindowBackend`] on every OS, and connects to
/// [`window_win32::Win32Backend`] on Windows or [`window_appkit::AppKitBackend`] on macOS.
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &ShellConfig,
    backend: &mut B,
    writer: &mut W,
) -> Result<RunSummary, ShellError> {
    if config.frames > MAX_DEMO_FRAMES {
        return Err(ShellError::FramesOutOfRange(config.frames));
    }
    if matches!(
        config.run_mode,
        RunMode::Scripted | RunMode::ReplayStream | RunMode::ReplayFdr
    ) {
        return Err(ShellError::UnsupportedWindowRunMode(config.run_mode));
    }

    let window = WindowBuilder::new()
        .title(config.title.display_name())
        .initial_size(LogicalSize::new(
            f64::from(config.width),
            f64::from(config.height),
        ))
        .build_with(backend)?;

    let record_stream_cap = if config.record_stream.is_some() {
        Some((config.frames as usize).clamp(1, MAX_STREAM_FRAMES))
    } else {
        None
    };
    let record_fdr_cap = if config.record_fdr.is_some() {
        if config.title != GameTitle::FlightSim {
            return Err(ShellError::UnsupportedFdrTitle(config.title));
        }
        Some((config.frames as usize).clamp(1, MAX_BLACK_BOX_FRAMES))
    } else {
        None
    };

    let mut host = ShellHost::new(config, record_stream_cap, record_fdr_cap)?;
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
        if let (Some(path), Some(rec)) = (config.record_stream.as_ref(), host.stream_recorder()) {
            Some(write_wcis_stream_file(rec, path)?)
        } else {
            None
        };
    let fdr_digest =
        if let (Some(path), Some(rec)) = (config.record_fdr.as_ref(), host.fdr_recorder()) {
            Some(write_gfdr_file(rec, path)?)
        } else {
            None
        };

    let summary = host.summary(
        config.run_mode,
        PresentationMode::Window,
        stream_digest,
        fdr_digest,
    );
    crate::cli::write_locked_safe(writer, &summary.format_report_line())?;
    Ok(summary)
}

#[cfg(target_os = "windows")]
fn run_window_mode_platform<W: Write>(
    config: &ShellConfig,
    writer: &mut W,
) -> Result<RunSummary, ShellError> {
    let mut backend = window_win32::Win32Backend::new();
    run_with_window_backend(config, &mut backend, writer)
}

#[cfg(target_os = "macos")]
fn run_window_mode_platform<W: Write>(
    config: &ShellConfig,
    writer: &mut W,
) -> Result<RunSummary, ShellError> {
    let mut backend = window_appkit::AppKitBackend::new();
    run_with_window_backend(config, &mut backend, writer)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn run_window_mode_platform<W: Write>(
    _config: &ShellConfig,
    _writer: &mut W,
) -> Result<RunSummary, ShellError> {
    Err(ShellError::UnsupportedWindowPlatform)
}

/// Top-level binary entry helper for a specific [`BinaryKind`], returning the process exit code.
pub fn run_cli_stdio_for<I>(args: I, kind: BinaryKind) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let action = match crate::cli::parse_cli_args_os_for(args, kind) {
        Ok(a) => a,
        Err(err) => {
            let _ = crate::cli::write_stderr_safe(&format!("{}: {err}\n", kind.bin_name()));
            return 2;
        }
    };

    match action {
        crate::cli::CliAction::Help(k) => {
            if crate::cli::write_stdout_safe(crate::cli::help_text_for(k)).is_err() {
                return 1;
            }
            0
        }
        crate::cli::CliAction::Version(k) => {
            if crate::cli::write_stdout_safe(crate::cli::version_text_for(k)).is_err() {
                return 1;
            }
            0
        }
        crate::cli::CliAction::Run(config) => {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let stdout = io::stdout();
            let mut writer = stdout.lock();
            match run_shell_session(&config, &mut reader, &mut writer) {
                Ok(_) => 0,
                Err(err) => {
                    let _ = crate::cli::write_stderr_safe(&format!("{}: {err}\n", kind.bin_name()));
                    1
                }
            }
        }
    }
}

/// Top-level binary entry helper for the unified `play-3d` launcher.
pub fn run_cli_stdio<I>(args: I) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    run_cli_stdio_for(args, BinaryKind::Launcher)
}

/// Convenience helper invoking [`crate::cli::write_stdout_safe`] directly from tests or callers.
pub fn write_report_stdout(summary: &RunSummary) -> io::Result<()> {
    crate::cli::write_stdout_safe(&summary.format_report_line())
}
