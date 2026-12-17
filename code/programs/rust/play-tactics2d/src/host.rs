//! # Tactical Dungeon Host Controller (`play-tactics2d`)
//!
//! Connects `window-core` events, `window-cadence-input` (`UI11b`),
//! `game-clock`, `game-input-frame`, `game-replay-checkpoint` (`GRC1` +
//! `CheckpointStore`), `arcade-sfx`, and the `320x180` / `paint-vm-ascii`
//! render pipelines to [`TacticsWorld`].

use crate::cli::{
    read_line_bounded, write_locked_safe, write_stderr_safe, write_stdout_safe, BoundedReadError,
    CliAction, PresentationMode, RunMode, TacticsConfig, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES,
};
use crate::levels::{FLOOR_COLS, FLOOR_ROWS, TILE_PX};
use crate::render::{
    allocate_framebuffer, render_world_ascii, render_world_to_framebuffer, AudioPipeline,
    DungeonAssets, RenderError, DEFAULT_AUDIO_SAMPLE_RATE_HZ,
};
use crate::sim::{
    active_floor_title, trigger_rewind_sfx, DungeonAnimBank, GameStatus, TacticsSimError,
    TacticsWorld, AXIS_CLICK_TILE_X, AXIS_CLICK_TILE_Y, BTN_ATTACK, BTN_CLICK_MOVE, BTN_DOWN,
    BTN_INTERACT, BTN_LEFT, BTN_QUIT, BTN_REWIND, BTN_RIGHT, BTN_UP, CHECKPOINT_INTERVAL_TICKS,
    MAX_TACTICS_CHECKPOINT_BYTES, VIEWPORT_HEIGHT_PX, VIEWPORT_WIDTH_PX,
};
use arcade_sfx::SfxBank;
use game_clock::{
    GameClockConfig, DEFAULT_60HZ_DT_NS, DEFAULT_MAX_FRAME_DELTA_NS, DEFAULT_MAX_FRAME_STEPS,
};
use game_input_frame::{
    reduce_frame, ActionChange, ActionFrame, AxisActionId, ButtonActionId, InputState, PlayerId,
    AXIS_SLOT_COUNT, BUTTON_SLOT_COUNT, MAX_CHANGES,
};
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, verify_desync, CheckpointStore, ReplayError,
    ReplayFrame, ReplayHeader, ReplayLog, MAX_REPLAY_FRAMES, MAX_WIRE_BYTES,
};
use pixel_container::PixelContainer;
use sprite_oam::OamTable;
use std::fmt;
use std::io::{self, BufRead, Write};
use window_cadence_input::{
    CadenceConfig, CadenceInputError, CadenceScheduler, DeadzoneConfig, InputNormalizer,
    RawInputSample, RefreshRate, DEFAULT_VSYNC_PHASE_LOCK_NS,
};
use window_core::{
    ElementState, Key, LogicalSize, ModifiersState, NamedKey, PointerButton, Window, WindowBackend,
    WindowBuilder, WindowError, WindowEvent, WindowId,
};

/// 4-byte `GRC1` game identifier (`"TAC2"`).
pub const GAME_ID_TACTICS2D: u32 = 0x5441_4332;

/// Number of slots in the SHA-256 checkpoint ring (`32`).
pub const CHECKPOINT_RING_SLOTS: usize = 32;

const SCANCODE_UP: u32 = 1;
const SCANCODE_DOWN: u32 = 2;
const SCANCODE_LEFT: u32 = 3;
const SCANCODE_RIGHT: u32 = 4;
const SCANCODE_ATTACK: u32 = 5;
const SCANCODE_INTERACT: u32 = 6;
const SCANCODE_REWIND: u32 = 7;
const SCANCODE_QUIT: u32 = 8;

/// Typed errors returned by [`TacticsHost`] and session runners.
#[derive(Debug, Clone, PartialEq)]
pub enum TacticsHostError {
    /// Underlying simulation or checkpoint error.
    Sim(TacticsSimError),
    /// `game-replay-checkpoint` error.
    Replay(ReplayError),
    /// `window-cadence-input` error.
    CadenceInput(CadenceInputError),
    /// `window-core` backend or window error.
    Window(WindowError),
    /// Rendering or audio pipeline error.
    Render(RenderError),
    /// `game-clock` configuration error.
    Clock(game_clock::ClockError),
    /// `game-input-frame` reduction error.
    InputFrame(game_input_frame::FrameError),
    /// `arcade-sfx` error.
    Sfx(arcade_sfx::SfxError),
    /// Bounded stdin read error (`LineTooLong`, `StreamFlood`, `InvalidUtf8`).
    BoundedInput(BoundedReadError),
    /// Invalid scripted command syntax.
    InvalidScriptCommand(String),
    /// Exceeded `MAX_INVALID_ATTEMPTS` consecutive invalid interactive inputs (`CWE-835`).
    TooManyInvalidAttempts,
    /// Single-frame `WindowEvent` batch exceeded `MAX_EVENTS_PER_FRAME` (`CWE-400`).
    TooManyEventsInFrame,
    /// Requested `--frames` exceeded `MAX_DEMO_FRAMES` (`CWE-400`).
    FramesOutOfRange(u32),
    /// `--mode window` requested on an unsupported headless OS target.
    UnsupportedWindowPlatform,
    /// `--mode window` combined with an incompatible option.
    UnsupportedWindowRunMode(RunMode),
    /// Deterministic replay verification detected a state, framebuffer, or audio hash mismatch.
    ReplayVerificationMismatch(&'static str),
    /// Non-finite or absurd window event coordinate (`CWE-20`).
    InvalidWindowCoordinate,
    /// Stdout/stderr I/O error (excluding `BrokenPipe`).
    Io(String),
}

impl fmt::Display for TacticsHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sim(e) => write!(f, "simulation error: {e}"),
            Self::Replay(e) => write!(f, "replay error: {e}"),
            Self::CadenceInput(e) => write!(f, "cadence/input error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Render(e) => write!(f, "render error: {e}"),
            Self::Clock(e) => write!(f, "clock error: {e}"),
            Self::InputFrame(e) => write!(f, "input frame error: {e:?}"),
            Self::Sfx(e) => write!(f, "sfx error: {e}"),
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
            Self::ReplayVerificationMismatch(what) => {
                write!(f, "replay verification mismatch: {what}")
            }
            Self::InvalidWindowCoordinate => write!(f, "window pointer coordinate out of range"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for TacticsHostError {}

impl From<TacticsSimError> for TacticsHostError {
    fn from(v: TacticsSimError) -> Self {
        Self::Sim(v)
    }
}
impl From<ReplayError> for TacticsHostError {
    fn from(v: ReplayError) -> Self {
        Self::Replay(v)
    }
}
impl From<CadenceInputError> for TacticsHostError {
    fn from(v: CadenceInputError) -> Self {
        Self::CadenceInput(v)
    }
}
impl From<WindowError> for TacticsHostError {
    fn from(v: WindowError) -> Self {
        Self::Window(v)
    }
}
impl From<RenderError> for TacticsHostError {
    fn from(v: RenderError) -> Self {
        Self::Render(v)
    }
}
impl From<game_clock::ClockError> for TacticsHostError {
    fn from(v: game_clock::ClockError) -> Self {
        Self::Clock(v)
    }
}
impl From<game_input_frame::FrameError> for TacticsHostError {
    fn from(v: game_input_frame::FrameError) -> Self {
        Self::InputFrame(v)
    }
}
impl From<arcade_sfx::SfxError> for TacticsHostError {
    fn from(v: arcade_sfx::SfxError) -> Self {
        Self::Sfx(v)
    }
}
impl From<BoundedReadError> for TacticsHostError {
    fn from(v: BoundedReadError) -> Self {
        Self::BoundedInput(v)
    }
}
impl From<io::Error> for TacticsHostError {
    fn from(v: io::Error) -> Self {
        Self::Io(v.to_string())
    }
}

/// Deterministic summary produced by a `play-tactics2d` session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    /// Starting floor (`1..=3`).
    pub start_floor: u8,
    /// Ending floor (`1..=3`).
    pub final_floor: u8,
    /// Run mode executed.
    pub run_mode: RunMode,
    /// Presentation mode executed.
    pub presentation: PresentationMode,
    /// Configured display refresh rate in Hz.
    pub refresh_hz: u16,
    /// Total frames executed.
    pub frames_rendered: u64,
    /// Total simulation ticks executed.
    pub sim_ticks: u64,
    /// Total deterministic checkpoint rewinds performed.
    pub rewinds_performed: u32,
    /// Number of `GRC1` replay frames recorded.
    pub replay_frames: usize,
    /// Whether `GRC1` encode -> decode -> re-simulate verification succeeded.
    pub replay_verified: bool,
    /// Final FIPS 180-4 SHA-256 digest of simulation state.
    pub state_hash: [u8; 32],
    /// FNV-1a digest of the final `320x180` software RGBA8 framebuffer.
    pub fb_hash: u64,
    /// Cumulative FNV-1a digest of mixed PCM16 audio samples.
    pub audio_hash: u64,
    /// Total PCM16 samples mixed.
    pub audio_samples: u64,
    /// Final hero score.
    pub score: u32,
    /// Final hero `(hp, max_hp)`.
    pub hp: (u16, u16),
    /// Keys held on the ending floor.
    pub keys: u16,
    /// Enemies defeated across the session.
    pub enemies_defeated: u32,
    /// Final game outcome (`active`, `victory`, `defeat`).
    pub status: GameStatus,
    /// Final ASCII viewport (when `mode == PresentationMode::Ascii`).
    pub final_ascii: Option<String>,
}

impl RunSummary {
    /// Format the final SHA-256 state hash as lowercase hexadecimal.
    pub fn state_hash_hex(&self) -> String {
        let mut s = String::with_capacity(64);
        for b in &self.state_hash {
            use std::fmt::Write as _;
            let _ = write!(&mut s, "{b:02x}");
        }
        s
    }

    /// Format a single-line deterministic report suitable for stdout.
    pub fn format_report_line(&self) -> String {
        format!(
            "play-tactics2d floor={}->{} run={} mode={} hz={} frames={} sim_ticks={} state_hash={} fb_hash={:#018x} audio_hash={:#018x} audio_samples={} replay_frames={} replay_verified={} rewinds={} score={} hp={}/{} keys={} kills={} status={}\n",
            self.start_floor,
            self.final_floor,
            self.run_mode.slug(),
            self.presentation.slug(),
            self.refresh_hz,
            self.frames_rendered,
            self.sim_ticks,
            self.state_hash_hex(),
            self.fb_hash,
            self.audio_hash,
            self.audio_samples,
            self.replay_frames,
            self.replay_verified,
            self.rewinds_performed,
            self.score,
            self.hp.0,
            self.hp.1,
            self.keys,
            self.enemies_defeated,
            self.status.slug(),
        )
    }
}

/// Complete host session controller owning simulation, `GRC1` replay log,
/// SHA-256 checkpoint ring, software framebuffer, and audio mixing pipeline.
pub struct TacticsHost {
    start_floor: u8,
    refresh_rate: RefreshRate,
    anim_bank: DungeonAnimBank,
    assets: DungeonAssets,
    world: TacticsWorld,
    checkpoints: CheckpointStore,
    checkpoint_scratch: Vec<u8>,
    replay_log: ReplayLog,
    sfx: SfxBank<4>,
    audio: AudioPipeline,
    oam: OamTable,
    framebuffer: PixelContainer,
    scheduler: CadenceScheduler,
    normalizer: InputNormalizer,
    prev_input: InputState,
    cursor_px: (i32, i32),
    session_tick: u64,
    frames_rendered: u64,
    sim_ticks_total: u64,
    rewinds_performed: u32,
    demo_rewind_tested: bool,
    last_fb_hash: u64,
    last_ascii: Option<String>,
    quit_requested: bool,
}

impl TacticsHost {
    /// Construct a new [`TacticsHost`] starting on `floor` (`1..=3`) with `seed`.
    pub fn new(
        floor: u8,
        seed: u64,
        refresh_rate: RefreshRate,
        replay_capacity: usize,
    ) -> Result<Self, TacticsHostError> {
        let cadence_cfg = build_cadence_config(refresh_rate)?;
        let scheduler = CadenceScheduler::scheduler_from_config(cadence_cfg)?;
        let deadzone = DeadzoneConfig::deadzone_default();
        let mut normalizer = InputNormalizer::normalizer_new(0, deadzone)?;
        bind_default_scancodes(&mut normalizer)?;

        let anim_bank = DungeonAnimBank::build()?;
        let assets = DungeonAssets::build()?;
        let world = TacticsWorld::new(floor, seed, &anim_bank)?;
        let mut checkpoints =
            CheckpointStore::new(CHECKPOINT_RING_SLOTS, MAX_TACTICS_CHECKPOINT_BYTES)?;
        let mut checkpoint_scratch = vec![0_u8; MAX_TACTICS_CHECKPOINT_BYTES];
        let written = world.encode_checkpoint_into(&mut checkpoint_scratch)?;
        let _ = checkpoints.save_checkpoint(0, &checkpoint_scratch[..written])?;

        let init_sha = world.state_sha256()?;
        let clock_cfg = GameClockConfig::new(
            DEFAULT_60HZ_DT_NS,
            DEFAULT_MAX_FRAME_STEPS,
            DEFAULT_MAX_FRAME_DELTA_NS,
        )?;
        let header =
            ReplayHeader::from_clock_config(GAME_ID_TACTICS2D, seed, &clock_cfg, 1, init_sha)?;
        let cap = replay_capacity.clamp(1, MAX_REPLAY_FRAMES);
        let replay_log = ReplayLog::new(header, cap)?;

        let sfx = SfxBank::<4>::empty(DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;
        let audio = AudioPipeline::new(DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;
        let oam = OamTable::blank_table();
        let mut framebuffer =
            allocate_framebuffer(u32::from(VIEWPORT_WIDTH_PX), u32::from(VIEWPORT_HEIGHT_PX))?;
        let (last_fb_hash, _) = render_world_to_framebuffer(
            &world,
            &assets,
            &anim_bank,
            &mut oam.clone(),
            &mut framebuffer,
        )?;

        Ok(Self {
            start_floor: floor,
            refresh_rate,
            anim_bank,
            assets,
            world,
            checkpoints,
            checkpoint_scratch,
            replay_log,
            sfx,
            audio,
            oam,
            framebuffer,
            scheduler,
            normalizer,
            prev_input: InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes: [0; AXIS_SLOT_COUNT],
            },
            cursor_px: (
                i32::from(VIEWPORT_WIDTH_PX) / 2,
                i32::from(VIEWPORT_HEIGHT_PX) / 2,
            ),
            session_tick: 0,
            frames_rendered: 0,
            sim_ticks_total: 0,
            rewinds_performed: 0,
            demo_rewind_tested: false,
            last_fb_hash,
            last_ascii: None,
            quit_requested: false,
        })
    }

    /// Borrow the active [`TacticsWorld`].
    pub fn world(&self) -> &TacticsWorld {
        &self.world
    }

    /// Borrow the `CheckpointStore` ring.
    pub fn checkpoints(&self) -> &CheckpointStore {
        &self.checkpoints
    }

    /// Borrow the recorded [`ReplayLog`].
    pub fn replay_log(&self) -> &ReplayLog {
        &self.replay_log
    }

    /// Borrow the `320x180` software RGBA8 [`PixelContainer`].
    pub fn framebuffer(&self) -> &PixelContainer {
        &self.framebuffer
    }

    /// Whether a quit action (`Escape`/`Q`/`CloseRequested`) was observed.
    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// Format a live HUD string suitable for native window title bars.
    pub fn hud_title(&self) -> String {
        let (hp, max_hp) = self.world.hero_hp();
        format!(
            "play-tactics2d | F{}: {} | HP {}/{} | Key {} | Score {} | Rewinds {} | {}",
            self.world.floor,
            active_floor_title(self.world.floor),
            hp,
            max_hp,
            self.world.keys,
            self.world.score,
            self.rewinds_performed,
            self.world.status.slug(),
        )
    }

    /// Advance the host by one frame using `window_core::WindowEvent`s.
    ///
    /// Atomic on error: validates all events, timestamps, and normalization before
    /// mutating simulation, checkpoint, or replay state.
    pub fn step_with_window_events(
        &mut self,
        events: &[WindowEvent],
        now_ns: u64,
        demo_ai: bool,
        render_ascii_flag: bool,
    ) -> Result<(), TacticsHostError> {
        if events.len() > MAX_EVENTS_PER_FRAME {
            return Err(TacticsHostError::TooManyEventsInFrame);
        }

        let mut close_requested = false;
        let mut click_tile: Option<(i16, i16)> = None;
        let mut next_cursor = self.cursor_px;
        let mut samples = Vec::with_capacity(events.len().min(MAX_EVENTS_PER_FRAME));

        for ev in events {
            match ev {
                WindowEvent::CloseRequested { .. } => {
                    close_requested = true;
                }
                WindowEvent::PointerMoved { x, y, .. } => {
                    if !x.is_finite()
                        || !y.is_finite()
                        || x.abs() > 1_000_000.0
                        || y.abs() > 1_000_000.0
                    {
                        return Err(TacticsHostError::InvalidWindowCoordinate);
                    }
                    next_cursor = (*x as i32, *y as i32);
                    let sample = RawInputSample::sample_pointer(now_ns, 0, *x, *y, 0.0, 0.0, 0);
                    sample.sample_validate()?;
                    samples.push(sample);
                }
                WindowEvent::PointerButton {
                    button: PointerButton::Primary,
                    state: ElementState::Pressed,
                    ..
                } => {
                    if let Ok((wx_subpx, wy_subpx)) = self
                        .world
                        .camera
                        .screen_to_world_subpx(next_cursor.0, next_cursor.1)
                    {
                        let tx = wx_subpx.div_euclid(i32::from(TILE_PX) * 256);
                        let ty = wy_subpx.div_euclid(i32::from(TILE_PX) * 256);
                        if tx >= 0
                            && ty >= 0
                            && tx < i32::from(FLOOR_COLS)
                            && ty < i32::from(FLOOR_ROWS)
                        {
                            click_tile = Some((tx as i16 + 1, ty as i16 + 1));
                        }
                    }
                }
                _ => {
                    if let Some(sample) = window_event_to_raw_sample(ev, now_ns, 0)? {
                        samples.push(sample);
                    }
                }
            }
        }

        let mut next_scheduler = self.scheduler;
        let _cadence_out = next_scheduler.scheduler_step(now_ns)?;

        let mut next_normalizer = self.normalizer.clone();
        let norm_frame = next_normalizer.normalizer_process_batch(self.session_tick, &samples)?;

        let input_state = if demo_ai {
            self.world
                .decide_demo_input(self.session_tick, &mut self.demo_rewind_tested)
        } else {
            let mut axes = norm_frame.axes;
            let mut held = norm_frame.held_buttons;
            if let Some((tx, ty)) = click_tile {
                held |= 1_u64 << BTN_CLICK_MOVE;
                axes[AXIS_CLICK_TILE_X] = tx;
                axes[AXIS_CLICK_TILE_Y] = ty;
            }
            InputState {
                player_id: PlayerId::new(0),
                held_buttons: held,
                axes,
            }
        };

        self.cursor_px = next_cursor;
        self.scheduler = next_scheduler;
        self.normalizer = next_normalizer;

        if close_requested {
            self.quit_requested = true;
        }
        self.step_with_input_state(input_state, render_ascii_flag)
    }

    /// Step the simulation from an [`InputState`], recording `ActionFrame` into `ReplayLog`.
    pub fn step_with_input_state(
        &mut self,
        input_state: InputState,
        render_ascii_flag: bool,
    ) -> Result<(), TacticsHostError> {
        let mut changes = [ActionChange::Button {
            action_id: ButtonActionId::new(0),
            down: false,
        }; MAX_CHANGES];
        let mut change_len = 0_usize;

        let changed_bits = self.prev_input.held_buttons ^ input_state.held_buttons;
        for slot in 0..BUTTON_SLOT_COUNT {
            let mask = 1_u64 << slot;
            if (changed_bits & mask) != 0 && change_len < MAX_CHANGES {
                changes[change_len] = ActionChange::Button {
                    action_id: ButtonActionId::new(slot as u8),
                    down: (input_state.held_buttons & mask) != 0,
                };
                change_len += 1;
            }
        }
        for (slot, (&prev_ax, &next_ax)) in self
            .prev_input
            .axes
            .iter()
            .zip(input_state.axes.iter())
            .enumerate()
        {
            if prev_ax != next_ax && change_len < MAX_CHANGES {
                changes[change_len] = ActionChange::Axis {
                    action_id: AxisActionId::new(slot as u8),
                    value: next_ax,
                };
                change_len += 1;
            }
        }

        let action_frame =
            reduce_frame(&self.prev_input, self.session_tick, &changes[..change_len])?;
        self.prev_input = input_state;
        self.step_with_action_frame(&action_frame, true, render_ascii_flag)
    }

    /// Core deterministic execution step taking a reduced [`ActionFrame`].
    pub fn step_with_action_frame(
        &mut self,
        action_frame: &ActionFrame,
        record_to_log: bool,
        render_ascii_flag: bool,
    ) -> Result<(), TacticsHostError> {
        if (action_frame.held_buttons & (1_u64 << BTN_QUIT)) != 0 {
            self.quit_requested = true;
        }

        let want_rewind = (action_frame.pressed_buttons & (1_u64 << BTN_REWIND)) != 0;
        if want_rewind {
            self.perform_rewind()?;
        } else {
            self.world
                .step_tick(action_frame, &self.anim_bank, &mut self.sfx)?;
            self.sim_ticks_total = self.sim_ticks_total.saturating_add(1);
        }

        self.session_tick = self.session_tick.saturating_add(1);
        self.frames_rendered = self.frames_rendered.saturating_add(1);

        if self.session_tick.is_multiple_of(CHECKPOINT_INTERVAL_TICKS) {
            let written = self
                .world
                .encode_checkpoint_into(&mut self.checkpoint_scratch)?;
            let _ = self
                .checkpoints
                .save_checkpoint(self.session_tick, &self.checkpoint_scratch[..written])?;
        }

        if record_to_log && self.replay_log.len() < self.replay_log.capacity() {
            let digest = if self.session_tick.is_multiple_of(16) {
                Some(self.world.state_sha256()?)
            } else {
                None
            };
            let rf = ReplayFrame::from_action_frame(action_frame, digest)?;
            self.replay_log.push_frame(rf)?;
        }

        let sample_count = self
            .audio
            .samples_for_refresh_hz(self.refresh_rate.refresh_hz());
        let _ = self
            .audio
            .render_and_mix_frame(&mut self.sfx, sample_count)?;

        let (fb_hash, _) = render_world_to_framebuffer(
            &self.world,
            &self.assets,
            &self.anim_bank,
            &mut self.oam,
            &mut self.framebuffer,
        )?;
        self.last_fb_hash = fb_hash;

        if render_ascii_flag {
            self.last_ascii = Some(render_world_ascii(&self.world, self.rewinds_performed)?);
        }

        Ok(())
    }

    /// Restore the latest SHA-256 verified checkpoint strictly before `self.session_tick`.
    pub fn perform_rewind(&mut self) -> Result<(), TacticsHostError> {
        let target = self.session_tick.saturating_sub(1);
        let info = self
            .checkpoints
            .load_latest_at_or_before_into(target, &mut self.checkpoint_scratch)?;
        let restored = TacticsWorld::decode_checkpoint(
            &self.checkpoint_scratch[..info.payload_len],
            &self.anim_bank,
        )?;
        self.world = restored;
        self.checkpoints.truncate_after(info.tick);
        self.rewinds_performed = self.rewinds_performed.saturating_add(1);
        trigger_rewind_sfx(&mut self.sfx)?;
        Ok(())
    }

    /// Produce a [`RunSummary`] reflecting the current session state.
    pub fn summary(
        &self,
        run_mode: RunMode,
        presentation: PresentationMode,
        replay_verified: bool,
    ) -> Result<RunSummary, TacticsHostError> {
        let state_hash = self.world.state_sha256()?;
        Ok(RunSummary {
            start_floor: self.start_floor,
            final_floor: self.world.floor,
            run_mode,
            presentation,
            refresh_hz: self.refresh_rate.refresh_hz(),
            frames_rendered: self.frames_rendered,
            sim_ticks: self.sim_ticks_total,
            rewinds_performed: self.rewinds_performed,
            replay_frames: self.replay_log.len(),
            replay_verified,
            state_hash,
            fb_hash: self.last_fb_hash,
            audio_hash: self.audio.audio_digest_fnv1a,
            audio_samples: self.audio.total_samples_mixed,
            score: self.world.score,
            hp: self.world.hero_hp(),
            keys: self.world.keys,
            enemies_defeated: self.world.enemies_defeated,
            status: self.world.status,
            final_ascii: self.last_ascii.clone(),
        })
    }
}

/// Encode `host.replay_log()` into `GRC1` wire bytes, decode into a fresh `ReplayLog`,
/// re-simulate from scratch, and assert bit-identical `state_hash`, `fb_hash`, and `audio_hash`.
pub fn verify_replay_roundtrip(
    host: &TacticsHost,
    config: &TacticsConfig,
) -> Result<(), TacticsHostError> {
    let encoded_len = host.replay_log().encoded_size()?;
    let mut wire = vec![0_u8; encoded_len.min(MAX_WIRE_BYTES)];
    let written = encode_replay_into(host.replay_log(), &mut wire)?;

    let mut decoded_log =
        ReplayLog::new(*host.replay_log().header(), host.replay_log().capacity())?;
    decode_replay_into(&wire[..written], &mut decoded_log)?;

    let mut replay_host = TacticsHost::new(
        config.floor,
        config.seed,
        config.refresh_rate,
        decoded_log.len().max(1),
    )?;
    let init_sha = replay_host.world().state_sha256()?;
    verify_desync(&decoded_log.header().initial_state_sha256, &init_sha)?;

    let mut prev_buttons = 0_u64;
    for rf in decoded_log.frames() {
        let pressed = rf.buttons_mask & !prev_buttons;
        let released = prev_buttons & !rf.buttons_mask;
        prev_buttons = rf.buttons_mask;
        let action_frame = rf.to_action_frame(pressed, released)?;
        replay_host.step_with_action_frame(&action_frame, false, false)?;
        if rf.state_digest_sha256.is_some() {
            let actual_sha = replay_host.world().state_sha256()?;
            rf.verify_state_digest(&actual_sha)?;
        }
    }

    let live_sum = host.summary(config.run_mode, config.mode, false)?;
    let rep_sum = replay_host.summary(config.run_mode, config.mode, false)?;

    if live_sum.state_hash != rep_sum.state_hash {
        return Err(TacticsHostError::ReplayVerificationMismatch("state_hash"));
    }
    if live_sum.fb_hash != rep_sum.fb_hash {
        return Err(TacticsHostError::ReplayVerificationMismatch("fb_hash"));
    }
    if live_sum.audio_hash != rep_sum.audio_hash {
        return Err(TacticsHostError::ReplayVerificationMismatch("audio_hash"));
    }
    if live_sum.rewinds_performed != rep_sum.rewinds_performed {
        return Err(TacticsHostError::ReplayVerificationMismatch(
            "rewinds_performed",
        ));
    }

    Ok(())
}

/// Build a validated [`CadenceConfig`] for `refresh_rate`.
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
    normalizer.normalizer_bind_scancode(SCANCODE_UP, BTN_UP)?;
    normalizer.normalizer_bind_scancode(SCANCODE_DOWN, BTN_DOWN)?;
    normalizer.normalizer_bind_scancode(SCANCODE_LEFT, BTN_LEFT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_RIGHT, BTN_RIGHT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_ATTACK, BTN_ATTACK)?;
    normalizer.normalizer_bind_scancode(SCANCODE_INTERACT, BTN_INTERACT)?;
    normalizer.normalizer_bind_scancode(SCANCODE_REWIND, BTN_REWIND)?;
    normalizer.normalizer_bind_scancode(SCANCODE_QUIT, BTN_QUIT)?;
    Ok(())
}

fn window_event_to_raw_sample(
    event: &WindowEvent,
    event_ns: u64,
    player: u16,
) -> Result<Option<RawInputSample>, TacticsHostError> {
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
        _ => Ok(None),
    }
}

fn map_key_to_scancode(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::ArrowUp) => Some(SCANCODE_UP),
        Key::Named(NamedKey::ArrowDown) => Some(SCANCODE_DOWN),
        Key::Named(NamedKey::ArrowLeft) => Some(SCANCODE_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SCANCODE_RIGHT),
        Key::Named(NamedKey::Space) => Some(SCANCODE_ATTACK),
        Key::Named(NamedKey::Enter) => Some(SCANCODE_INTERACT),
        Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Backspace) => Some(SCANCODE_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "w" | "W" => Some(SCANCODE_UP),
            "s" | "S" => Some(SCANCODE_DOWN),
            "a" | "A" => Some(SCANCODE_LEFT),
            "d" | "D" => Some(SCANCODE_RIGHT),
            "z" | "Z" | "j" | "J" => Some(SCANCODE_ATTACK),
            "e" | "E" => Some(SCANCODE_INTERACT),
            "u" | "U" | "r" | "R" => Some(SCANCODE_REWIND),
            "q" | "Q" => Some(SCANCODE_QUIT),
            _ => None,
        },
        _ => None,
    }
}

/// Parsed command for `--scripted` or interactive stdio execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptCommand {
    /// Move Up 1 frame.
    Up,
    /// Move Down 1 frame.
    Down,
    /// Move Left 1 frame.
    Left,
    /// Move Right 1 frame.
    Right,
    /// Melee Attack 1 frame.
    Attack,
    /// Interact 1 frame.
    Interact,
    /// Deterministic SHA-256 checkpoint Rewind.
    Rewind,
    /// Compute A* path to tile `(x, y)` and take 1 step.
    Goto(u16, u16),
    /// Step N idle frames (`1..=MAX_DEMO_FRAMES`).
    Idle(u32),
    /// Quit cleanly.
    Quit,
}

/// Parse a single trimmed command line for `--scripted` or interactive mode.
pub fn parse_script_command(line: &str) -> Result<ScriptCommand, TacticsHostError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(ScriptCommand::Idle(1));
    }
    let mut parts = trimmed.split_whitespace();
    let head = parts
        .next()
        .ok_or_else(|| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
    let upper = head.to_ascii_uppercase();

    match upper.as_str() {
        "UP" | "W" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Up)
        }
        "DOWN" | "S" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Down)
        }
        "LEFT" | "A" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Left)
        }
        "RIGHT" | "D" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Right)
        }
        "ATTACK" | "ATK" | "ACTION" | "Z" | "J" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Attack)
        }
        "INTERACT" | "E" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Interact)
        }
        "REWIND" | "U" | "R" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Rewind)
        }
        "GOTO" | "PATH" => {
            let x_str = parts
                .next()
                .ok_or_else(|| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
            let y_str = parts
                .next()
                .ok_or_else(|| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
            ensure_no_extra(&mut parts, trimmed)?;
            let x = x_str
                .parse::<u16>()
                .map_err(|_| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
            let y = y_str
                .parse::<u16>()
                .map_err(|_| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if x >= FLOOR_COLS || y >= FLOOR_ROWS {
                return Err(TacticsHostError::InvalidScriptCommand(trimmed.to_string()));
            }
            Ok(ScriptCommand::Goto(x, y))
        }
        "IDLE" | "HOLD" | "NOOP" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Idle(1))
        }
        "STEP" | "WAIT" => {
            let count_str = parts
                .next()
                .ok_or_else(|| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
            ensure_no_extra(&mut parts, trimmed)?;
            let count = count_str
                .parse::<u32>()
                .map_err(|_| TacticsHostError::InvalidScriptCommand(trimmed.to_string()))?;
            if count == 0 || count > MAX_DEMO_FRAMES {
                return Err(TacticsHostError::FramesOutOfRange(count));
            }
            Ok(ScriptCommand::Idle(count))
        }
        "QUIT" | "EXIT" | "Q" => {
            ensure_no_extra(&mut parts, trimmed)?;
            Ok(ScriptCommand::Quit)
        }
        _ => Err(TacticsHostError::InvalidScriptCommand(trimmed.to_string())),
    }
}

fn ensure_no_extra<'a, I>(parts: &mut I, original: &str) -> Result<(), TacticsHostError>
where
    I: Iterator<Item = &'a str>,
{
    if parts.next().is_some() {
        return Err(TacticsHostError::InvalidScriptCommand(original.to_string()));
    }
    Ok(())
}

fn command_to_window_events(cmd: ScriptCommand) -> Vec<WindowEvent> {
    let id = WindowId(1);
    let mods = ModifiersState::default();
    let release_named = [
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::Space,
        NamedKey::Enter,
        NamedKey::Escape,
    ];
    let mut events = Vec::with_capacity(12);
    for k in release_named {
        events.push(WindowEvent::Key {
            window_id: id,
            key: Key::Named(k),
            state: ElementState::Released,
            modifiers: mods,
            text: None,
        });
    }
    events.push(WindowEvent::Key {
        window_id: id,
        key: Key::Character("u".to_string()),
        state: ElementState::Released,
        modifiers: mods,
        text: None,
    });

    let press_key = match cmd {
        ScriptCommand::Up => Some(Key::Named(NamedKey::ArrowUp)),
        ScriptCommand::Down => Some(Key::Named(NamedKey::ArrowDown)),
        ScriptCommand::Left => Some(Key::Named(NamedKey::ArrowLeft)),
        ScriptCommand::Right => Some(Key::Named(NamedKey::ArrowRight)),
        ScriptCommand::Attack => Some(Key::Named(NamedKey::Space)),
        ScriptCommand::Interact => Some(Key::Named(NamedKey::Enter)),
        ScriptCommand::Rewind => Some(Key::Character("u".to_string())),
        ScriptCommand::Quit => Some(Key::Named(NamedKey::Escape)),
        ScriptCommand::Idle(_) | ScriptCommand::Goto(_, _) => None,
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

/// Execute a [`TacticsConfig`] end-to-end using caller-supplied `reader` and `writer`.
pub fn run_tactics_session<R: BufRead, W: Write>(
    config: &TacticsConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<RunSummary, TacticsHostError> {
    if config.frames > MAX_DEMO_FRAMES {
        return Err(TacticsHostError::FramesOutOfRange(config.frames));
    }

    if config.mode == PresentationMode::Window {
        return run_window_mode_platform(config, writer);
    }

    let render_ascii_flag = config.mode == PresentationMode::Ascii;
    let replay_cap = (config.frames as usize).clamp(1, MAX_REPLAY_FRAMES);
    let mut host = TacticsHost::new(config.floor, config.seed, config.refresh_rate, replay_cap)?;
    let interval_ns = config.refresh_rate.refresh_interval_ns()?;

    match config.run_mode {
        RunMode::Demo => {
            for frame_idx in 0..u64::from(config.frames) {
                let now_ns = frame_idx.saturating_mul(interval_ns);
                host.step_with_window_events(&[], now_ns, true, render_ascii_flag)?;
                if host.world().status == GameStatus::Victory && frame_idx + 1 >= 180 {
                    break;
                }
            }
        }
        RunMode::Scripted => {
            let mut executed: u32 = 0;
            while executed < config.frames {
                let Some(line) =
                    read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)?
                else {
                    break;
                };
                let cmd = parse_script_command(&line)?;
                if execute_script_command(
                    &mut host,
                    cmd,
                    config.frames,
                    &mut executed,
                    interval_ns,
                    render_ascii_flag,
                )? {
                    break;
                }
            }
        }
        RunMode::Interactive => {
            let mut executed: u32 = 0;
            let mut invalid_streak: usize = 0;
            if render_ascii_flag {
                let initial_board = render_world_ascii(host.world(), host.rewinds_performed)?;
                write_locked_safe(writer, &initial_board)?;
                write_locked_safe(writer, "\n")?;
            }
            while executed < config.frames {
                let line_res =
                    read_line_bounded(reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES);
                let line = match line_res {
                    Ok(Some(l)) => l,
                    Ok(None) => break,
                    Err(BoundedReadError::StreamFlood) => {
                        return Err(TacticsHostError::BoundedInput(
                            BoundedReadError::StreamFlood,
                        ));
                    }
                    Err(BoundedReadError::LineTooLong | BoundedReadError::InvalidUtf8) => {
                        invalid_streak = invalid_streak.saturating_add(1);
                        if invalid_streak >= MAX_INVALID_ATTEMPTS {
                            return Err(TacticsHostError::TooManyInvalidAttempts);
                        }
                        continue;
                    }
                    Err(other) => return Err(TacticsHostError::BoundedInput(other)),
                };
                let cmd = match parse_script_command(&line) {
                    Ok(c) => {
                        invalid_streak = 0;
                        c
                    }
                    Err(_) => {
                        invalid_streak = invalid_streak.saturating_add(1);
                        if invalid_streak >= MAX_INVALID_ATTEMPTS {
                            return Err(TacticsHostError::TooManyInvalidAttempts);
                        }
                        continue;
                    }
                };
                let done = execute_script_command(
                    &mut host,
                    cmd,
                    config.frames,
                    &mut executed,
                    interval_ns,
                    render_ascii_flag,
                )?;
                if render_ascii_flag {
                    if let Some(ascii) = host.last_ascii.as_deref() {
                        write_locked_safe(writer, ascii)?;
                        write_locked_safe(writer, "\n")?;
                    }
                }
                if done {
                    break;
                }
            }
        }
    }

    if config.verify_replay {
        verify_replay_roundtrip(&host, config)?;
    }

    let summary = host.summary(config.run_mode, config.mode, config.verify_replay)?;
    if render_ascii_flag && config.run_mode != RunMode::Interactive {
        if let Some(ascii) = summary.final_ascii.as_deref() {
            write_locked_safe(writer, ascii)?;
            write_locked_safe(writer, "\n")?;
        }
    }
    write_locked_safe(writer, &summary.format_report_line())?;
    Ok(summary)
}

fn execute_script_command(
    host: &mut TacticsHost,
    cmd: ScriptCommand,
    max_frames: u32,
    executed: &mut u32,
    interval_ns: u64,
    render_ascii_flag: bool,
) -> Result<bool, TacticsHostError> {
    match cmd {
        ScriptCommand::Quit => {
            let events = command_to_window_events(cmd);
            let now_ns = u64::from(*executed).saturating_mul(interval_ns);
            host.step_with_window_events(&events, now_ns, false, render_ascii_flag)?;
            Ok(true)
        }
        ScriptCommand::Goto(tx, ty) => {
            let mut axes = [0_i16; 16];
            axes[AXIS_CLICK_TILE_X] = (tx + 1) as i16;
            axes[AXIS_CLICK_TILE_Y] = (ty + 1) as i16;
            host.step_with_input_state(
                InputState {
                    player_id: PlayerId::new(0),
                    held_buttons: 1_u64 << BTN_CLICK_MOVE,
                    axes,
                },
                render_ascii_flag,
            )?;
            *executed = executed.saturating_add(1);
            Ok(false)
        }
        ScriptCommand::Idle(steps) => {
            let remaining = max_frames.saturating_sub(*executed);
            let run_steps = steps.min(remaining);
            let events = command_to_window_events(ScriptCommand::Idle(1));
            for _ in 0..run_steps {
                let now_ns = u64::from(*executed).saturating_mul(interval_ns);
                host.step_with_window_events(&events, now_ns, false, render_ascii_flag)?;
                *executed = executed.saturating_add(1);
            }
            Ok(false)
        }
        _ => {
            let events = command_to_window_events(cmd);
            let now_ns = u64::from(*executed).saturating_mul(interval_ns);
            host.step_with_window_events(&events, now_ns, false, render_ascii_flag)?;
            *executed = executed.saturating_add(1);
            Ok(false)
        }
    }
}

/// Execute a [`TacticsConfig`] against any `window_core::WindowBackend` with live HUD title bar.
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &TacticsConfig,
    backend: &mut B,
    writer: &mut W,
) -> Result<RunSummary, TacticsHostError> {
    if config.frames > MAX_DEMO_FRAMES {
        return Err(TacticsHostError::FramesOutOfRange(config.frames));
    }
    if matches!(config.run_mode, RunMode::Scripted) {
        return Err(TacticsHostError::UnsupportedWindowRunMode(config.run_mode));
    }

    let replay_cap = (config.frames as usize).clamp(1, MAX_REPLAY_FRAMES);
    let mut host = TacticsHost::new(config.floor, config.seed, config.refresh_rate, replay_cap)?;

    let window = WindowBuilder::new()
        .title(host.hud_title())
        .initial_size(LogicalSize::new(
            f64::from(VIEWPORT_WIDTH_PX) * 2.0,
            f64::from(VIEWPORT_HEIGHT_PX) * 2.0,
        ))
        .build_with(backend)?;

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
        let _ = window.set_title(&host.hud_title());
        let _ = window.request_redraw();
        if host.quit_requested() {
            break;
        }
    }

    let summary = host.summary(config.run_mode, PresentationMode::Window, false)?;
    write_locked_safe(writer, &summary.format_report_line())?;
    Ok(summary)
}

#[cfg(target_os = "windows")]
fn run_window_mode_platform<W: Write>(
    config: &TacticsConfig,
    writer: &mut W,
) -> Result<RunSummary, TacticsHostError> {
    let mut backend = window_win32::Win32Backend::new();
    run_with_window_backend(config, &mut backend, writer)
}

#[cfg(target_os = "macos")]
fn run_window_mode_platform<W: Write>(
    config: &TacticsConfig,
    writer: &mut W,
) -> Result<RunSummary, TacticsHostError> {
    let mut backend = window_appkit::AppKitBackend::new();
    run_with_window_backend(config, &mut backend, writer)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn run_window_mode_platform<W: Write>(
    _config: &TacticsConfig,
    _writer: &mut W,
) -> Result<RunSummary, TacticsHostError> {
    Err(TacticsHostError::UnsupportedWindowPlatform)
}

/// Top-level binary entry helper returning process exit code (`0`, `1`, or `2`).
pub fn run_cli_stdio<I>(args: I) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let action = match crate::cli::parse_cli_args_os(args) {
        Ok(a) => a,
        Err(err) => {
            let _ = write_stderr_safe(&format!("play-tactics2d: {err}\n"));
            return 2;
        }
    };

    match action {
        CliAction::Help => {
            if write_stdout_safe(crate::cli::help_text()).is_err() {
                return 1;
            }
            0
        }
        CliAction::Version => {
            if write_stdout_safe(crate::cli::version_text()).is_err() {
                return 1;
            }
            0
        }
        CliAction::Run(config) => {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let stdout = io::stdout();
            let mut writer = stdout.lock();
            match run_tactics_session(&config, &mut reader, &mut writer) {
                Ok(_) => 0,
                Err(err) => {
                    let _ = write_stderr_safe(&format!("play-tactics2d: {err}\n"));
                    1
                }
            }
        }
    }
}
