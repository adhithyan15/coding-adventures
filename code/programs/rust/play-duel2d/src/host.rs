//! # Host Controller: Headless, ASCII & Native Window Sessions (`play-duel2d`)
//!
//! Connects `VerifiedAssets` (`GAP1`), `DuelWorld` + `RollbackSession` (`GRB1`),
//! `RenderList` -> `FinalizedFrame` (`GRL1`) -> `HostRasterizer` (`320x180`),
//! `AudioPipeline` (`arcade-sfx` + `audio-mixer-realtime` + `pcm-audio`),
//! `ReplayLog` (`game-replay-checkpoint`), `game-clock`, `game-input-frame`,
//! `window-cadence-input`, and `window-core` (+ `window-win32`/`window-appkit`).

use crate::assets::{verify_asset_pack_security, DuelAssetError, VerifiedAssets};
use crate::cli::{
    parse_cli_args_os, write_locked_safe, write_stderr_safe, write_stdout_safe, CliAction, Config,
    InputSource, Mode, MAX_FRAMES,
};
use crate::demo::{decide_ai_input, parse_script};
use crate::render::{
    render_world_ascii, AudioPipeline, HostRasterizer, RenderError, DEFAULT_AUDIO_SAMPLE_RATE_HZ,
};
use crate::rollback::{run_dual_peer_rollback, RollbackHarnessError, MAX_SIM_LATENCY};
use crate::sim::{
    DuelSimError, DuelWorld, BTN_BOLT, BTN_DOWN, BTN_JUMP, BTN_LEFT, BTN_MELEE, BTN_PARRY,
    BTN_QUIT, BTN_RIGHT, MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS, SIM_BUTTON_MASK,
};
use core::fmt;
use game_clock::{ClockError, GameClockConfig, GameClockState, DEFAULT_60HZ_DT_NS};
use game_input_frame::{
    reduce_frame, ActionChange, ActionFrame, ButtonActionId, FrameError, InputState, PlayerId,
};
use game_render_list::{encode as encode_render_list, RenderList, MAX_WIRE_BYTES as MAX_GRL_WIRE};
use game_replay_checkpoint::{
    ReplayError, ReplayFrame, ReplayHeader, ReplayLog, MAX_REPLAY_FRAMES,
};
use game_rollback_net::{InputFrame, AXIS_COUNT};
use std::io::{self, BufRead, Write};
use window_cadence_input::{
    CadenceInputError, CadenceScheduler, DeadzoneConfig, InputNormalizer, RawInputSample,
    RefreshRate,
};
use window_core::{
    Key, LogicalSize, NamedKey, Window, WindowBackend, WindowBuilder, WindowError, WindowEvent,
};

/// 4-byte `GRC1` game identifier (`"D2D1"`).
pub const GAME_ID_DUEL2D: u32 = 0x4432_4431;

/// Maximum window events consumed per frame (`CWE-400`).
pub const MAX_EVENTS_PER_FRAME: usize = 256;

/// Maximum bytes in a single interactive stdin line (`CWE-400`).
pub const MAX_INPUT_LINE_BYTES: usize = 4_096;

/// Maximum bytes drained from an oversized stdin line (`1 MiB`, `CWE-400`).
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum consecutive invalid interactive lines (`CWE-835`).
pub const MAX_INVALID_ATTEMPTS: u32 = 64;

/// Maximum interactive lines processed per session (`CWE-835`).
pub const MAX_INTERACTIVE_LINES: u32 = 100_000;

/// Maximum simulation ticks executed per presentation frame (`CWE-835`).
pub const MAX_TICKS_PER_FRAME: u32 = game_clock::DEFAULT_MAX_FRAME_STEPS;

const BUTTON_SLOTS: u8 = 8;

const SC_LEFT: u32 = 0x25;
const SC_RIGHT: u32 = 0x27;
const SC_JUMP: u32 = 0x26;
const SC_DOWN: u32 = 0x28;
const SC_MELEE: u32 = 0x4A;
const SC_BOLT: u32 = 0x4B;
const SC_PARRY: u32 = 0x4C;
const SC_QUIT: u32 = 0x1B;

/// Host-level errors.
#[derive(Clone, Debug, PartialEq)]
pub enum HostError {
    /// `GAP1` asset pack loading or verification failure.
    Asset(DuelAssetError),
    /// Simulation error.
    Sim(DuelSimError),
    /// Rollback verification harness error.
    Rollback(RollbackHarnessError),
    /// Rasterizer, ASCII, or audio error.
    Render(RenderError),
    /// `game-clock` error.
    Clock(ClockError),
    /// `game-input-frame` error.
    Input(FrameError),
    /// `game-replay-checkpoint` error.
    Replay(ReplayError),
    /// `window-cadence-input` error.
    Cadence(CadenceInputError),
    /// `window-core` error.
    Window(String),
    /// I/O error (other than `BrokenPipe`).
    Io(String),
    /// Interactive stdin line exceeded [`MAX_LINE_DRAIN_BYTES`].
    InputFlood,
    /// Exceeded [`MAX_INVALID_ATTEMPTS`] consecutive invalid interactive lines.
    TooManyInvalidLines,
    /// Requested `--mode window` on an OS without a native window backend.
    UnsupportedWindowPlatform,
    /// Requested `--frames` exceeded [`MAX_FRAMES`].
    FramesOutOfRange(u32),
    /// Requested `--latency` exceeded [`MAX_SIM_LATENCY`].
    LatencyOutOfRange(u8),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(e) => write!(f, "{e}"),
            Self::Sim(e) => write!(f, "{e}"),
            Self::Rollback(e) => write!(f, "{e}"),
            Self::Render(e) => write!(f, "{e}"),
            Self::Clock(e) => write!(f, "clock error: {e:?}"),
            Self::Input(e) => write!(f, "input frame error: {e:?}"),
            Self::Replay(e) => write!(f, "replay error: {e}"),
            Self::Cadence(e) => write!(f, "cadence error: {e:?}"),
            Self::Window(msg) => write!(f, "window error: {msg}"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::InputFlood => write!(f, "input flood exceeded {MAX_LINE_DRAIN_BYTES} bytes"),
            Self::TooManyInvalidLines => {
                write!(
                    f,
                    "too many invalid input lines (max {MAX_INVALID_ATTEMPTS})"
                )
            }
            Self::UnsupportedWindowPlatform => {
                write!(
                    f,
                    "--mode window is only available on Windows and macOS; use --mode ascii or headless"
                )
            }
            Self::FramesOutOfRange(n) => {
                write!(f, "frames {n} exceeds MAX_FRAMES ({MAX_FRAMES})")
            }
            Self::LatencyOutOfRange(l) => {
                write!(f, "latency {l} exceeds MAX_SIM_LATENCY ({MAX_SIM_LATENCY})")
            }
        }
    }
}

impl std::error::Error for HostError {}

impl From<DuelAssetError> for HostError {
    fn from(v: DuelAssetError) -> Self {
        Self::Asset(v)
    }
}
impl From<DuelSimError> for HostError {
    fn from(v: DuelSimError) -> Self {
        Self::Sim(v)
    }
}
impl From<game_render_list::RenderError> for HostError {
    fn from(v: game_render_list::RenderError) -> Self {
        Self::Sim(DuelSimError::RenderList(v))
    }
}
impl From<RollbackHarnessError> for HostError {
    fn from(v: RollbackHarnessError) -> Self {
        Self::Rollback(v)
    }
}
impl From<RenderError> for HostError {
    fn from(v: RenderError) -> Self {
        Self::Render(v)
    }
}
impl From<ClockError> for HostError {
    fn from(v: ClockError) -> Self {
        Self::Clock(v)
    }
}
impl From<FrameError> for HostError {
    fn from(v: FrameError) -> Self {
        Self::Input(v)
    }
}
impl From<ReplayError> for HostError {
    fn from(v: ReplayError) -> Self {
        Self::Replay(v)
    }
}
impl From<CadenceInputError> for HostError {
    fn from(v: CadenceInputError) -> Self {
        Self::Cadence(v)
    }
}
impl From<WindowError> for HostError {
    fn from(v: WindowError) -> Self {
        Self::Window(v.to_string())
    }
}
impl From<io::Error> for HostError {
    fn from(v: io::Error) -> Self {
        Self::Io(v.to_string())
    }
}

/// Deterministic end-of-session telemetry report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSummary {
    /// Mode slug (`headless`, `ascii`, `window`).
    pub mode: &'static str,
    /// Input slug (`demo`, `script`, `live`).
    pub input: &'static str,
    /// Stage number (`1..=3`).
    pub stage: u8,
    /// Stage title.
    pub stage_name: &'static str,
    /// Frames executed.
    pub frames: u64,
    /// Simulation ticks executed.
    pub ticks: u64,
    /// Simulated network latency (`0..=8`).
    pub latency: u8,
    /// Compact 64-bit simulation state hash.
    pub state_hash: u64,
    /// Compact 64-bit `FinalizedFrame` SHA-256 hash (`render_hash`).
    pub render_hash: u64,
    /// Final `320x180` RGBA8 framebuffer FNV-1a hash.
    pub fb_hash: u64,
    /// Cumulative mixed PCM16 audio FNV-1a hash.
    pub audio_hash: u64,
    /// Compact 64-bit `GAP1` `AssetPack` SHA-256 hash.
    pub asset_pack_hash: u64,
    /// Rollbacks executed across Peer 0 + Peer 1.
    pub rollbacks: u64,
    /// Resimulated frames executed across Peer 0 + Peer 1.
    pub resim_frames: u64,
    /// Whether dual-peer rollback & `GRB1` checksums converged bit-identically.
    pub rollback_converged: bool,
    /// P1 round wins.
    pub p1_wins: u8,
    /// P2 round wins.
    pub p2_wins: u8,
    /// Match winner (`p1`, `p2`, or `none`).
    pub winner: &'static str,
}

impl RunSummary {
    /// Format the deterministic single-line machine-readable summary.
    pub fn format_line(&self) -> String {
        format!(
            "play-duel2d mode={} input={} stage={} name=\"{}\" frames={} ticks={} latency={} state_hash=0x{:016x} render_hash=0x{:016x} fb_hash=0x{:016x} audio_hash=0x{:016x} asset_pack_hash=0x{:016x} rollbacks={} resim_frames={} rollback_converged={} p1_wins={} p2_wins={} winner={}\n",
            self.mode,
            self.input,
            self.stage,
            self.stage_name,
            self.frames,
            self.ticks,
            self.latency,
            self.state_hash,
            self.render_hash,
            self.fb_hash,
            self.audio_hash,
            self.asset_pack_hash,
            self.rollbacks,
            self.resim_frames,
            self.rollback_converged,
            self.p1_wins,
            self.p2_wins,
            self.winner,
        )
    }
}

/// Live duel host bundling verified assets, world, render list, rasterizer, audio, clock, and replay log.
pub struct DuelSession {
    assets: VerifiedAssets,
    world: DuelWorld,
    render_list: RenderList,
    rasterizer: HostRasterizer,
    audio: AudioPipeline,
    clock: GameClockState,
    input_state: InputState,
    replay_log: ReplayLog,
    frames: u64,
    render_hash: u64,
    fb_hash: u64,
}

impl DuelSession {
    /// Construct a new session from verified `GAP1` assets for `stage` (`1..=3`) and `seed`.
    pub fn new(stage: u8, seed: u64, verify_assets: bool) -> Result<Self, HostError> {
        let assets = if verify_assets {
            verify_asset_pack_security()?
        } else {
            VerifiedAssets::build_and_verify()?
        };
        Self::from_assets(assets, stage, seed)
    }

    /// Construct a session reusing pre-verified [`VerifiedAssets`].
    pub fn from_assets(assets: VerifiedAssets, stage: u8, seed: u64) -> Result<Self, HostError> {
        let world = DuelWorld::new(&assets, stage, seed)?;
        let render_list = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH)?;
        let rasterizer = HostRasterizer::new();
        let audio = AudioPipeline::new(DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;
        let clock = GameClockState::new(GameClockConfig::standard_60hz())?;
        let init_sha = world.state_sha256()?;
        let replay_header =
            ReplayHeader::new(GAME_ID_DUEL2D, seed, DEFAULT_60HZ_DT_NS, 2, init_sha)?;
        let replay_log = ReplayLog::new(replay_header, 4_096.min(MAX_REPLAY_FRAMES))?;

        let mut session = Self {
            assets,
            world,
            render_list,
            rasterizer,
            audio,
            clock,
            input_state: InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes: [0; game_input_frame::AXIS_SLOT_COUNT],
            },
            replay_log,
            frames: 0,
            render_hash: 0,
            fb_hash: 0,
        };
        session.render_current_frame()?;
        Ok(session)
    }

    /// Borrow verified assets.
    pub const fn assets(&self) -> &VerifiedAssets {
        &self.assets
    }

    /// Borrow the simulation world.
    pub const fn world(&self) -> &DuelWorld {
        &self.world
    }

    /// Borrow the `320x180` software rasterizer.
    pub const fn rasterizer(&self) -> &HostRasterizer {
        &self.rasterizer
    }

    /// Borrow the `GRC1` replay log.
    pub const fn replay_log(&self) -> &ReplayLog {
        &self.replay_log
    }

    /// Current frame counter.
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// Latest `FinalizedFrame` SHA-256 prefix hash.
    pub const fn render_hash(&self) -> u64 {
        self.render_hash
    }

    /// Latest `320x180` framebuffer FNV-1a hash.
    pub const fn fb_hash(&self) -> u64 {
        self.fb_hash
    }

    /// Cumulative audio FNV-1a hash.
    pub const fn audio_hash(&self) -> u64 {
        self.audio.audio_hash
    }

    /// Reduce raw held button mask for P1 into an edge-detected [`ActionFrame`].
    pub fn reduce_p1_buttons(&mut self, held: u64) -> Result<ActionFrame, HostError> {
        let mut changes = [ActionChange::Button {
            action_id: ButtonActionId::new(0),
            down: false,
        }; BUTTON_SLOTS as usize];
        for (slot, dst) in (0_u8..).zip(changes.iter_mut()) {
            *dst = ActionChange::Button {
                action_id: ButtonActionId::new(slot),
                down: (held & (1_u64 << slot)) != 0,
            };
        }
        let frame = reduce_frame(&self.input_state, self.frames, &changes)?;
        self.input_state.held_buttons = frame.held_buttons;
        Ok(frame)
    }

    /// Advance one fixed 60 Hz presentation frame using explicit `(p1_held, p2_input)`.
    pub fn step_frame_with_inputs(
        &mut self,
        p1_held: u64,
        p2_input: InputFrame,
    ) -> Result<(), HostError> {
        let action = self.reduce_p1_buttons(p1_held)?;
        let clock_step = self.clock.advance(DEFAULT_60HZ_DT_NS)?;
        let ticks = clock_step.steps_to_run.min(MAX_TICKS_PER_FRAME);
        let p1_input = InputFrame {
            buttons_mask: action.held_buttons & SIM_BUTTON_MASK,
            axes: [0; AXIS_COUNT],
        };
        for _ in 0..ticks {
            self.world.step_duel_tick(&[p1_input, p2_input])?;
            self.audio.trigger_flags(self.world.last_tick_sfx())?;
        }
        if self.replay_log.len() < self.replay_log.capacity() {
            let digest = if self.world.tick().is_multiple_of(30) {
                Some(self.world.state_sha256()?)
            } else {
                None
            };
            let rf = ReplayFrame::from_action_frame(&action, digest)?;
            self.replay_log.push_frame(rf)?;
        }
        let samples = (DEFAULT_AUDIO_SAMPLE_RATE_HZ / 60) as usize;
        let _ = self.audio.step_audio_frame(samples)?;
        self.render_current_frame()?;
        self.frames = self.frames.saturating_add(1);
        Ok(())
    }

    /// Emit a pure-integer `RenderList`, finalize it, verify `GRL1` wire size, and rasterize.
    pub fn render_current_frame(&mut self) -> Result<u64, HostError> {
        let finalized = self.world.emit_render_list(&mut self.render_list)?;
        let digest = finalized.digest();
        self.render_hash = digest_u64(&digest);
        self.fb_hash = self.rasterizer.rasterize(&finalized, &self.assets)?;
        Ok(self.fb_hash)
    }

    /// Encode the active [`RenderList`] frame to canonical `GRL1` wire bytes.
    pub fn encode_current_render_list(&mut self) -> Result<Vec<u8>, HostError> {
        let finalized = self.world.emit_render_list(&mut self.render_list)?;
        let needed = finalized.wire_len().min(MAX_GRL_WIRE);
        let mut wire = vec![0_u8; needed];
        let written = encode_render_list(&finalized, &mut wire)?;
        wire.truncate(written);
        Ok(wire)
    }

    /// Build [`RunSummary`] from the current session state.
    pub fn summary(
        &self,
        mode: Mode,
        input: &InputSource,
        latency: u8,
        rollbacks: u64,
        resim_frames: u64,
        rollback_converged: bool,
    ) -> Result<RunSummary, HostError> {
        let state_hash = self.world.state_hash_u64()?;
        let fighters = self.world.fighters();
        let winner = match self.world.winner() {
            Some(0) => "p1",
            Some(1) => "p2",
            _ => "none",
        };
        Ok(RunSummary {
            mode: mode.name(),
            input: input.name(),
            stage: self.world.stage_index(),
            stage_name: self.world.stage().name,
            frames: self.frames,
            ticks: self.world.tick(),
            latency,
            state_hash,
            render_hash: self.render_hash,
            fb_hash: self.fb_hash,
            audio_hash: self.audio.audio_hash,
            asset_pack_hash: self.assets.pack_hash_u64,
            rollbacks,
            resim_frames,
            rollback_converged,
            p1_wins: fighters[0].wins,
            p2_wins: fighters[1].wins,
            winner,
        })
    }
}

/// Read one `\n`-terminated line of at most `max` bytes from `reader` (`CWE-400`).
#[allow(clippy::type_complexity)]
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max: usize,
) -> Result<Option<Result<String, ()>>, HostError> {
    let mut buf: Vec<u8> = Vec::new();
    let mut overflow = false;
    let mut drained = 0_usize;
    let mut saw_any = false;

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if !saw_any {
                return Ok(None);
            }
            break;
        }
        saw_any = true;
        let newline = available.iter().position(|&b| b == b'\n');
        let take = newline.unwrap_or(available.len());
        let chunk = available.get(..take).unwrap_or(&[]);
        if !overflow && buf.len() + chunk.len() > max {
            overflow = true;
        }
        if overflow {
            drained = drained.saturating_add(chunk.len());
        } else {
            buf.extend_from_slice(chunk);
        }
        let consumed = newline.map_or(take, |i| i + 1);
        reader.consume(consumed);
        if drained > MAX_LINE_DRAIN_BYTES {
            return Err(HostError::InputFlood);
        }
        if newline.is_some() {
            break;
        }
    }

    if overflow {
        return Ok(Some(Err(())));
    }
    match String::from_utf8(buf) {
        Ok(mut s) => {
            if s.ends_with('\r') {
                s.pop();
            }
            Ok(Some(Ok(s)))
        }
        Err(_) => Ok(Some(Err(()))),
    }
}

/// Execute a complete headless or ASCII session and write deterministic output to `writer`.
pub fn run_session<R: BufRead, W: Write>(
    config: &Config,
    reader: &mut R,
    writer: &mut W,
) -> Result<RunSummary, HostError> {
    if config.frames == 0 || config.frames > MAX_FRAMES {
        return Err(HostError::FramesOutOfRange(config.frames));
    }
    if config.latency > MAX_SIM_LATENCY {
        return Err(HostError::LatencyOutOfRange(config.latency));
    }
    if config.mode == Mode::Window {
        return Err(HostError::UnsupportedWindowPlatform);
    }

    let frames = config.frames;
    let mut session = DuelSession::new(config.stage, config.seed, config.verify_assets)?;

    let (rollbacks, resim_frames, rollback_converged) = match (&config.mode, &config.input) {
        (Mode::Ascii, InputSource::Live) => {
            run_interactive_ascii(&mut session, frames, reader, writer)?;
            (0, 0, true)
        }
        (mode, input) => {
            let every = u64::from(config.ascii_every.max(1));
            for f_idx in 0..u64::from(frames) {
                let p1_held = match input {
                    InputSource::Demo => decide_ai_input(session.world(), 0).buttons_mask,
                    InputSource::Script(s) => s.buttons_at(f_idx),
                    InputSource::Live => 0,
                };
                let p2_in = decide_ai_input(session.world(), 1);
                session.step_frame_with_inputs(p1_held, p2_in)?;
                if *mode == Mode::Ascii && session.frames().is_multiple_of(every) {
                    write_locked_safe(writer, &render_world_ascii(session.world())?)?;
                    write_locked_safe(writer, "\n")?;
                }
            }
            if *mode == Mode::Ascii && !session.frames().is_multiple_of(every) {
                write_locked_safe(writer, &render_world_ascii(session.world())?)?;
                write_locked_safe(writer, "\n")?;
            }

            if config.verify_rollback || config.latency > 0 {
                let report = run_dual_peer_rollback(
                    session.assets(),
                    config.stage,
                    config.seed,
                    frames,
                    config.latency,
                    config.verify_rollback,
                    |world, player_idx, tick| match (player_idx, input) {
                        (0, InputSource::Script(s)) => InputFrame {
                            buttons_mask: s.buttons_at(tick),
                            axes: [0; AXIS_COUNT],
                        },
                        _ => decide_ai_input(world, player_idx),
                    },
                )?;
                if config.verify_rollback && !report.converged {
                    return Err(HostError::Rollback(RollbackHarnessError::Divergence(
                        "peer convergence check failed",
                    )));
                }
                (report.rollbacks, report.resim_frames, report.converged)
            } else {
                (0, 0, true)
            }
        }
    };

    let summary = session.summary(
        config.mode,
        &config.input,
        config.latency,
        rollbacks,
        resim_frames,
        rollback_converged,
    )?;
    write_locked_safe(writer, &summary.format_line())?;
    Ok(summary)
}

fn run_interactive_ascii<R: BufRead, W: Write>(
    session: &mut DuelSession,
    frames: u32,
    reader: &mut R,
    writer: &mut W,
) -> Result<(), HostError> {
    let budget = u64::from(frames);
    write_locked_safe(writer, &render_world_ascii(session.world())?)?;
    write_locked_safe(
        writer,
        "\nEnter duel tokens e.g. 'R:10 M:4 J:4 B:4 P:4' (L R J D M B P N), empty=N:1, 'q' quits.\n> ",
    )?;

    let mut invalid = 0_u32;
    for _ in 0..MAX_INTERACTIVE_LINES {
        if session.frames() >= budget {
            break;
        }
        let Some(line) = read_line_bounded(reader, MAX_INPUT_LINE_BYTES)? else {
            break;
        };
        let text = match line {
            Ok(t) => t,
            Err(()) => {
                invalid = invalid.saturating_add(1);
                if invalid > MAX_INVALID_ATTEMPTS {
                    return Err(HostError::TooManyInvalidLines);
                }
                write_locked_safe(writer, "error: line too long or invalid UTF-8\n> ")?;
                continue;
            }
        };
        let trimmed = text.trim();
        if trimmed.eq_ignore_ascii_case("q") || trimmed.eq_ignore_ascii_case("quit") {
            break;
        }
        let script = if trimmed.is_empty() {
            parse_script("N:1")
        } else {
            parse_script(trimmed)
        };
        let script = match script {
            Ok(s) => s,
            Err(e) => {
                invalid = invalid.saturating_add(1);
                if invalid > MAX_INVALID_ATTEMPTS {
                    return Err(HostError::TooManyInvalidLines);
                }
                write_locked_safe(writer, &format!("error: {e}\n> "))?;
                continue;
            }
        };
        invalid = 0;
        let remaining = budget.saturating_sub(session.frames());
        let run = script.total_frames().min(remaining);
        for f in 0..run {
            let p1 = script.buttons_at(f);
            let p2 = decide_ai_input(session.world(), 1);
            session.step_frame_with_inputs(p1, p2)?;
        }
        write_locked_safe(writer, &render_world_ascii(session.world())?)?;
        write_locked_safe(writer, "\n> ")?;
    }
    write_locked_safe(writer, "\n")?;
    Ok(())
}

fn bind_scancodes(normalizer: &mut InputNormalizer) -> Result<(), CadenceInputError> {
    normalizer.normalizer_bind_scancode(SC_LEFT, BTN_LEFT)?;
    normalizer.normalizer_bind_scancode(SC_RIGHT, BTN_RIGHT)?;
    normalizer.normalizer_bind_scancode(SC_JUMP, BTN_JUMP)?;
    normalizer.normalizer_bind_scancode(SC_DOWN, BTN_DOWN)?;
    normalizer.normalizer_bind_scancode(SC_MELEE, BTN_MELEE)?;
    normalizer.normalizer_bind_scancode(SC_BOLT, BTN_BOLT)?;
    normalizer.normalizer_bind_scancode(SC_PARRY, BTN_PARRY)?;
    normalizer.normalizer_bind_scancode(SC_QUIT, BTN_QUIT)?;
    Ok(())
}

/// Map a window key event to a fighter scancode.
pub fn key_to_scancode(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(SC_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SC_RIGHT),
        Key::Named(NamedKey::ArrowUp) | Key::Named(NamedKey::Space) => Some(SC_JUMP),
        Key::Named(NamedKey::ArrowDown) => Some(SC_DOWN),
        Key::Named(NamedKey::Escape) => Some(SC_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "a" | "A" => Some(SC_LEFT),
            "d" | "D" => Some(SC_RIGHT),
            "w" | "W" => Some(SC_JUMP),
            "s" | "S" => Some(SC_DOWN),
            "j" | "J" | "z" | "Z" => Some(SC_MELEE),
            "k" | "K" | "x" | "X" => Some(SC_BOLT),
            "l" | "L" | "c" | "C" => Some(SC_PARRY),
            "q" | "Q" => Some(SC_QUIT),
            _ => None,
        },
        _ => None,
    }
}

/// Live window HUD title string.
pub fn window_title(world: &DuelWorld) -> String {
    let fighters = world.fighters();
    let status = match world.winner() {
        Some(0) => " | P1 WINS!",
        Some(1) => " | P2 WINS!",
        _ => "",
    };
    format!(
        "Duel2D | S{}: {} | R{} | P1 {}HP ({}W) vs P2 {}HP ({}W){}",
        world.stage_index(),
        world.stage().name,
        world.round(),
        fighters[0].hp,
        fighters[0].wins,
        fighters[1].hp,
        fighters[1].wins,
        status,
    )
}

/// Execute `config` using any `window_core::WindowBackend`.
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &Config,
    backend: &mut B,
    writer: &mut W,
    real_time: bool,
) -> Result<RunSummary, HostError> {
    if config.frames == 0 || config.frames > MAX_FRAMES {
        return Err(HostError::FramesOutOfRange(config.frames));
    }
    if config.latency > MAX_SIM_LATENCY {
        return Err(HostError::LatencyOutOfRange(config.latency));
    }

    let window = WindowBuilder::new()
        .title("Duel2D")
        .initial_size(LogicalSize::new(640.0, 360.0))
        .build_with(backend)?;
    let mut session = DuelSession::new(config.stage, config.seed, config.verify_assets)?;
    let mut normalizer = InputNormalizer::normalizer_new(0, DeadzoneConfig::deadzone_default())?;
    bind_scancodes(&mut normalizer)?;
    let mut scheduler = CadenceScheduler::scheduler_new(RefreshRate::Hz60)?;
    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let start = std::time::Instant::now();
    let mut samples = Vec::with_capacity(MAX_EVENTS_PER_FRAME);
    let mut last_ns = 0_u64;

    for frame_idx in 0..u64::from(config.frames) {
        let now_ns = if real_time {
            let elapsed = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
            elapsed.max(last_ns)
        } else {
            frame_idx.saturating_mul(interval_ns)
        };
        last_ns = now_ns;

        let events = backend.pump_events()?;
        let mut close = false;
        samples.clear();
        for ev in events.iter().take(MAX_EVENTS_PER_FRAME) {
            match ev {
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed { .. } => close = true,
                WindowEvent::Key {
                    key,
                    state,
                    modifiers,
                    ..
                } => {
                    if let Some(sc) = key_to_scancode(key) {
                        samples.push(RawInputSample::sample_keyboard(
                            now_ns, 0, sc, *state, *modifiers,
                        ));
                    }
                }
                _ => {}
            }
        }
        let live = normalizer.normalizer_process_batch(frame_idx, &samples)?;
        if close || (live.held_buttons & (1_u64 << BTN_QUIT)) != 0 {
            break;
        }

        let p1_held = match &config.input {
            InputSource::Live => live.held_buttons & SIM_BUTTON_MASK,
            InputSource::Demo => decide_ai_input(session.world(), 0).buttons_mask,
            InputSource::Script(s) => s.buttons_at(frame_idx),
        };
        let p2_in = decide_ai_input(session.world(), 1);
        let cadence = scheduler.scheduler_step(now_ns)?;
        if cadence.sim_ticks_to_run > 0 || !real_time {
            session.step_frame_with_inputs(p1_held, p2_in)?;
        }
        if cadence.should_present || !real_time {
            let _ = session.render_current_frame()?;
            let _ = window.request_redraw();
        }
        if frame_idx.is_multiple_of(15) {
            let _ = window.set_title(&window_title(session.world()));
        }
        if real_time {
            let target = std::time::Duration::from_nanos(
                frame_idx.saturating_add(1).saturating_mul(interval_ns),
            );
            if let Some(wait) = target.checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
    }

    let summary = session.summary(Mode::Window, &config.input, config.latency, 0, 0, true)?;
    write_locked_safe(writer, &summary.format_line())?;
    Ok(summary)
}

#[cfg(target_os = "windows")]
fn run_window_mode_platform<W: Write>(
    config: &Config,
    writer: &mut W,
) -> Result<RunSummary, HostError> {
    let mut backend = window_win32::Win32Backend::new();
    run_with_window_backend(config, &mut backend, writer, true)
}

#[cfg(target_os = "macos")]
fn run_window_mode_platform<W: Write>(
    config: &Config,
    writer: &mut W,
) -> Result<RunSummary, HostError> {
    let mut backend = window_appkit::AppKitBackend::new();
    run_with_window_backend(config, &mut backend, writer, true)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn run_window_mode_platform<W: Write>(
    _config: &Config,
    _writer: &mut W,
) -> Result<RunSummary, HostError> {
    Err(HostError::UnsupportedWindowPlatform)
}

/// Binary entry helper returning POSIX exit code (`0` ok, `1` runtime error, `2` CLI error).
pub fn run_cli_stdio<I>(args: I) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let action = match parse_cli_args_os(args) {
        Ok(a) => a,
        Err(err) => {
            let _ = write_stderr_safe(&format!("play-duel2d: {err}\n"));
            return 2;
        }
    };
    let config = match action {
        CliAction::Help => return i32::from(write_stdout_safe(crate::cli::help_text()).is_err()),
        CliAction::Version => {
            return i32::from(write_stdout_safe(crate::cli::version_text()).is_err())
        }
        CliAction::VerifyAssets => match verify_asset_pack_security() {
            Ok(assets) => {
                let line = format!(
                    "play-duel2d verify_assets=ok asset_pack_hash=0x{:016x} entries={}\n",
                    assets.pack_hash_u64,
                    assets.pack.len()
                );
                return i32::from(write_stdout_safe(&line).is_err());
            }
            Err(err) => {
                let _ = write_stderr_safe(&format!("play-duel2d: {err}\n"));
                return 1;
            }
        },
        CliAction::Run(cfg) => cfg,
    };

    let stdout = io::stdout();
    let mut writer = stdout.lock();
    let result = if config.mode == Mode::Window {
        run_window_mode_platform(&config, &mut writer)
    } else {
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        run_session(&config, &mut reader, &mut writer)
    };

    match result {
        Ok(_) => 0,
        Err(err) => {
            let _ = write_stderr_safe(&format!("play-duel2d: {err}\n"));
            1
        }
    }
}

#[inline]
const fn digest_u64(d: &[u8; 32]) -> u64 {
    u64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
}
