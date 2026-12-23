//! # Host Controller: Headless, ASCII & Native Window Sessions (`play-quest2d`)
//!
//! Connects `VerifiedAssets` (`GAP1` + `GDQ1`), `QuestWorld`,
//! `RenderList` -> `FinalizedFrame` (`GRL1`) -> `HostRasterizer` (`320x180`),
//! `AudioPipeline` (`arcade-sfx` + `audio-mixer-realtime` + `pcm-audio`),
//! `CheckpointStore` + `ReplayLog` (`GRC1` via `game-replay-checkpoint`),
//! `game-clock`, `game-input-frame`, `window-cadence-input`, and `window-core`.

use crate::assets::{
    quest_counters, quest_flags, verify_asset_pack_security, verify_quest_pack_security,
    QuestAssetError, VerifiedAssets,
};
use crate::cli::{
    help_text, parse_cli_args_os, version_text, write_locked_safe, write_stderr_safe,
    write_stdout_safe, CliAction, Config, InputSource, Mode, MAX_FRAMES,
};
use crate::demo::{decide_demo_input, parse_script};
use crate::render::{
    render_world_ascii, AudioPipeline, HostRasterizer, RenderError, DEFAULT_AUDIO_SAMPLE_RATE_HZ,
};
use crate::sim::{
    QuestSimError, QuestWorld, BTN_QUIT, MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS,
    MAX_SIM_STATE_BYTES, SIM_BUTTON_MASK,
};
use core::fmt;
use game_clock::{ClockError, DEFAULT_60HZ_DT_NS};
use game_input_frame::{
    reduce_frame, ActionChange, ButtonActionId, FrameError, InputState, PlayerId,
};
use game_render_list::{
    decode as decode_render_list, encode as encode_render_list, RenderError as RenderListError,
    RenderList, MAX_WIRE_BYTES as MAX_GRL_WIRE,
};
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, hash_bytes_sha256, CheckpointStore, ReplayError,
    ReplayFrame, ReplayHeader, ReplayLog, MAX_REPLAY_FRAMES,
};
use std::io::{self, BufRead, Write};
use window_cadence_input::{
    CadenceInputError, CadenceScheduler, DeadzoneConfig, InputNormalizer, RawInputSample,
    RefreshRate,
};
use window_core::{
    ElementState, Key, LogicalSize, NamedKey, Window, WindowBackend, WindowBuilder, WindowError,
    WindowEvent,
};

/// 4-byte `GRC1` game identifier (`"Q2D1"`).
pub const GAME_ID_QUEST2D: u32 = 0x5132_4431;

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
const SC_UP: u32 = 0x26;
const SC_DOWN: u32 = 0x28;
const SC_SLASH: u32 = 0x4A;
const SC_INTERACT: u32 = 0x4B;
const SC_QUIT: u32 = 0x1B;

/// Host-level errors.
#[derive(Clone, Debug, PartialEq)]
pub enum HostError {
    /// `GAP1` / `GDQ1` asset pack loading or verification failure.
    Asset(QuestAssetError),
    /// Simulation error.
    Sim(QuestSimError),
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
    /// `game-render-list` error.
    RenderList(RenderListError),
    /// Replay or RenderList verification failed.
    VerificationFailed(&'static str),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(e) => write!(f, "{e}"),
            Self::Sim(e) => write!(f, "{e}"),
            Self::Render(e) => write!(f, "{e}"),
            Self::Clock(e) => write!(f, "clock error: {e:?}"),
            Self::Input(e) => write!(f, "input frame error: {e:?}"),
            Self::Replay(e) => write!(f, "replay error: {e}"),
            Self::Cadence(e) => write!(f, "cadence error: {e:?}"),
            Self::Window(msg) => write!(f, "window error: {msg}"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::InputFlood => write!(f, "interactive input line exceeded max drain limit"),
            Self::TooManyInvalidLines => {
                write!(f, "exceeded max consecutive invalid interactive lines")
            }
            Self::UnsupportedWindowPlatform => {
                write!(f, "--mode window requires Windows or macOS")
            }
            Self::FramesOutOfRange(n) => write!(f, "--frames {n} exceeds {MAX_FRAMES}"),
            Self::VerificationFailed(msg) => write!(f, "verification failed: {msg}"),
            Self::RenderList(e) => write!(f, "render list error: {e}"),
        }
    }
}

impl std::error::Error for HostError {}

impl From<QuestAssetError> for HostError {
    fn from(v: QuestAssetError) -> Self {
        Self::Asset(v)
    }
}
impl From<QuestSimError> for HostError {
    fn from(v: QuestSimError) -> Self {
        Self::Sim(v)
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
impl From<RenderListError> for HostError {
    fn from(v: RenderListError) -> Self {
        Self::RenderList(v)
    }
}
impl From<WindowError> for HostError {
    fn from(v: WindowError) -> Self {
        Self::Window(v.to_string())
    }
}

/// Deterministic summary returned by [`run_session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSummary {
    /// Execution mode.
    pub mode: Mode,
    /// Starting region (`1..=3`).
    pub starting_region: u8,
    /// Ending region (`1..=3`).
    pub ending_region: u8,
    /// Total simulated frames.
    pub frames_simulated: u32,
    /// Relic shards collected (`0..=2`).
    pub shards_collected: i32,
    /// Whether Ruin Guardian was defeated.
    pub guardian_defeated: bool,
    /// Whether full quest victory was reached.
    pub victory: bool,
    /// Final simulation SHA-256 digest (hex).
    pub state_digest_hex: String,
    /// Final `GRL1` render hash (hex).
    pub render_hash_hex: String,
    /// Final `320x180` framebuffer FNV-1a hash.
    pub fb_hash: u64,
    /// Cumulative 44.1 kHz PCM audio FNV-1a hash.
    pub audio_hash: u64,
    /// Whether `--verify-replay` passed.
    pub replay_verified: bool,
    /// Whether `--verify-render-list` passed.
    pub render_list_verified: bool,
    /// `GRC1` replay wire bytes if recorded.
    pub replay_wire_bytes: usize,
}

impl RunSummary {
    /// Formats a single-line deterministic telemetry summary.
    pub fn format_line(&self) -> String {
        let status = if self.victory { "victory" } else { "active" };
        format!(
            "play-quest2d mode={} region={}..{} frames={} status={} shards={}/2 guardian={} \
state_digest={} render_hash={} fb_hash=0x{:016x} audio_hash=0x{:016x} \
replay_verified={} render_list_verified={} replay_wire_bytes={}\n",
            self.mode.name(),
            self.starting_region,
            self.ending_region,
            self.frames_simulated,
            status,
            self.shards_collected,
            self.guardian_defeated,
            self.state_digest_hex,
            self.render_hash_hex,
            self.fb_hash,
            self.audio_hash,
            self.replay_verified,
            self.render_list_verified,
            self.replay_wire_bytes,
        )
    }
}

/// Complete host session owning simulation, rasterizer, audio, and replay log.
pub struct QuestSession {
    /// Deterministic quest simulation world.
    pub world: QuestWorld,
    /// `GRL1` render list buffer.
    pub render_list: RenderList,
    /// Decoupled `320x180` software rasterizer.
    pub rasterizer: HostRasterizer,
    /// Deterministic 44.1 kHz audio pipeline.
    pub audio: AudioPipeline,
    /// `GRC1` replay log.
    pub replay_log: ReplayLog,
    /// `game-replay-checkpoint` store.
    pub checkpoints: CheckpointStore,
    /// Latest `GRL1` render hash.
    pub last_render_hash: [u8; 32],
    /// Latest `320x180` framebuffer hash.
    pub last_fb_hash: u64,
}

impl QuestSession {
    /// Creates a new [`QuestSession`] for `region_id` (`1..=3`) and `seed`.
    pub fn new(assets: VerifiedAssets, region_id: u8, seed: u64) -> Result<Self, HostError> {
        let world = QuestWorld::new(assets, region_id, seed)?;
        let render_list = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH)?;
        let rasterizer = HostRasterizer::new();
        let audio = AudioPipeline::new(DEFAULT_AUDIO_SAMPLE_RATE_HZ)?;
        let init_sha = world.state_digest();
        let header = ReplayHeader::new(GAME_ID_QUEST2D, seed, DEFAULT_60HZ_DT_NS, 1, init_sha)?;
        let replay_log = ReplayLog::new(header, MAX_REPLAY_FRAMES)?;
        let checkpoints = CheckpointStore::new(8, MAX_SIM_STATE_BYTES)?;

        Ok(Self {
            world,
            render_list,
            rasterizer,
            audio,
            replay_log,
            checkpoints,
            last_render_hash: [0u8; 32],
            last_fb_hash: 0,
        })
    }

    /// Advances simulation by one tick, records `GRC1` frame, rasterizes `GRL1`, and mixes audio.
    pub fn step_and_render(
        &mut self,
        buttons: u16,
        verify_render_list: bool,
    ) -> Result<(), HostError> {
        self.world.step_tick(buttons)?;
        let state_digest = self.world.state_digest();

        if self.replay_log.len() < MAX_REPLAY_FRAMES {
            let frame = ReplayFrame::new(
                self.world.sim_tick,
                0,
                buttons as u64,
                [0; game_input_frame::AXIS_SLOT_COUNT],
                Some(state_digest),
            )?;
            self.replay_log.push_frame(frame)?;
        }

        let finalized = self.world.emit_render_list(&mut self.render_list)?;
        self.last_render_hash = finalized.digest();

        if verify_render_list {
            let mut wire = vec![0u8; MAX_GRL_WIRE];
            let written = encode_render_list(&finalized, &mut wire)?;
            let mut decoded = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH)?;
            let decoded_frame = decode_render_list(&wire[..written], &mut decoded)?;
            if decoded_frame.digest() != self.last_render_hash {
                return Err(HostError::VerificationFailed("GRL1 render_hash mismatch"));
            }
        }

        let finalized = self.world.emit_render_list(&mut self.render_list)?;
        self.last_fb_hash = self.rasterizer.rasterize(&finalized, &self.world.assets)?;
        self.audio.step_frame(self.world.sfx_cues)?;
        Ok(())
    }
}

/// Runs a complete headless or ASCII session from validated [`Config`].
pub fn run_session(cfg: &Config) -> Result<RunSummary, HostError> {
    if cfg.frames == 0 || cfg.frames > MAX_FRAMES {
        return Err(HostError::FramesOutOfRange(cfg.frames));
    }
    let assets = if cfg.verify_quests {
        verify_quest_pack_security()?
    } else if cfg.verify_assets {
        verify_asset_pack_security()?
    } else {
        VerifiedAssets::load_verified()?
    };

    let mut session = QuestSession::new(assets.clone(), cfg.region, cfg.seed)?;
    let mid_frame = (cfg.frames / 2).max(1);
    let mut mid_snapshot = Vec::with_capacity(MAX_SIM_STATE_BYTES);
    let mut mid_sha256 = [0u8; 32];
    let mut recorded_buttons = Vec::with_capacity(cfg.frames as usize);

    for frame_idx in 0..cfg.frames {
        let buttons = match &cfg.input {
            InputSource::Demo => decide_demo_input(&mut session.world),
            InputSource::Script(script) => script.buttons_at(frame_idx),
            InputSource::Live => 0,
        };
        recorded_buttons.push(buttons);

        if cfg.verify_replay && frame_idx == mid_frame {
            session.world.save_state(&mut mid_snapshot)?;
            mid_sha256 = hash_bytes_sha256(&mid_snapshot)?;
            let _ = session
                .checkpoints
                .save_checkpoint(session.world.sim_tick, &mid_snapshot)?;
        }

        session.step_and_render(buttons, cfg.verify_render_list)?;

        if cfg.mode == Mode::Ascii
            && (frame_idx % cfg.ascii_every == 0 || frame_idx + 1 == cfg.frames)
        {
            let ascii = render_world_ascii(&session.world)?;
            let _ = write_stdout_safe(&format!("{ascii}\n"));
        }
    }

    let first_digest = session.world.state_digest();
    let first_render_hash = session.last_render_hash;

    // GRC1 Replay + Checkpoint Rewind Verification
    let mut replay_verified = false;
    let mut replay_wire_bytes = 0usize;
    if cfg.verify_replay {
        let enc_len = session.replay_log.encoded_size()?;
        let mut replay_wire = vec![0u8; enc_len];
        let written = encode_replay_into(&session.replay_log, &mut replay_wire)?;
        replay_wire_bytes = written;

        let header =
            ReplayHeader::new(GAME_ID_QUEST2D, cfg.seed, DEFAULT_60HZ_DT_NS, 1, [0u8; 32])?;
        let mut decoded_log = ReplayLog::new(header, MAX_REPLAY_FRAMES)?;
        decode_replay_into(&replay_wire[..written], &mut decoded_log)?;
        if decoded_log.len() != session.replay_log.len() {
            return Err(HostError::VerificationFailed("GRC1 frame count mismatch"));
        }

        // Rewind to mid_frame checkpoint and replay to cfg.frames
        let mut restore_buf = vec![0u8; MAX_SIM_STATE_BYTES];
        let info =
            session
                .checkpoints
                .load_checkpoint_checked_into(0, &mid_sha256, &mut restore_buf)?;
        let mut rewind_world = QuestWorld::new(assets, cfg.region, cfg.seed)?;
        rewind_world.load_state(&restore_buf[..info.payload_len])?;

        for &btn in &recorded_buttons[(mid_frame as usize)..] {
            rewind_world.step_tick(btn)?;
        }

        let second_digest = rewind_world.state_digest();
        let mut rl2 = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH)?;
        let _f2 = rewind_world.emit_render_list(&mut rl2)?;

        if second_digest != first_digest {
            return Err(HostError::VerificationFailed(
                "checkpoint rewind state digest mismatch",
            ));
        }

        let _ = hash_bytes_sha256(&replay_wire[..written])?;
        replay_verified = true;
    }

    let shards = session
        .world
        .quest
        .counter(quest_counters::COUNTER_SHARDS)
        .unwrap_or(0);
    let guardian = session
        .world
        .quest
        .flag(quest_flags::FLAG_GUARDIAN_DEFEATED)
        .unwrap_or(false);

    Ok(RunSummary {
        mode: cfg.mode,
        starting_region: cfg.region,
        ending_region: session.world.region_id,
        frames_simulated: cfg.frames,
        shards_collected: shards,
        guardian_defeated: guardian,
        victory: session.world.is_victory(),
        state_digest_hex: hex_digest(&first_digest),
        render_hash_hex: hex_digest(&first_render_hash),
        fb_hash: session.last_fb_hash,
        audio_hash: session.audio.audio_hash(),
        replay_verified,
        render_list_verified: cfg.verify_render_list,
        replay_wire_bytes,
    })
}

/// Maps a `window-core` [`Key`] to a deterministic scancode.
pub fn key_to_scancode(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(SC_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SC_RIGHT),
        Key::Named(NamedKey::ArrowUp) => Some(SC_UP),
        Key::Named(NamedKey::ArrowDown) => Some(SC_DOWN),
        Key::Named(NamedKey::Space) => Some(SC_SLASH),
        Key::Named(NamedKey::Enter) => Some(SC_INTERACT),
        Key::Named(NamedKey::Escape) => Some(SC_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "a" | "A" => Some(SC_LEFT),
            "d" | "D" => Some(SC_RIGHT),
            "w" | "W" => Some(SC_UP),
            "s" | "S" => Some(SC_DOWN),
            "j" | "J" => Some(SC_SLASH),
            "k" | "K" => Some(SC_INTERACT),
            "q" | "Q" => Some(SC_QUIT),
            _ => None,
        },
        _ => None,
    }
}

/// Builds the native window title string.
pub fn window_title(world: &QuestWorld) -> String {
    let shards = world
        .quest
        .counter(quest_counters::COUNTER_SHARDS)
        .unwrap_or(0);
    let status = if world.is_victory() {
        "VICTORY"
    } else {
        "QUEST"
    };
    format!(
        "play-quest2d | Region {} | Tick {} | Shards {}/2 | {}",
        world.region_id, world.sim_tick, shards, status
    )
}

/// Reads a single bounded line from `reader` (`CWE-400` / `CWE-835`).
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    out: &mut String,
) -> Result<Option<usize>, HostError> {
    out.clear();
    let mut raw = Vec::with_capacity(256);
    let mut drained = 0usize;
    loop {
        let buf = reader
            .fill_buf()
            .map_err(|e| HostError::Io(e.to_string()))?;
        if buf.is_empty() {
            if raw.is_empty() && drained == 0 {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if raw.len() + take <= MAX_INPUT_LINE_BYTES {
                raw.extend_from_slice(&buf[..take]);
                reader.consume(take);
                break;
            } else {
                reader.consume(take);
                return Err(HostError::InputFlood);
            }
        }
        let len = buf.len();
        if raw.len() + len <= MAX_INPUT_LINE_BYTES {
            raw.extend_from_slice(buf);
        } else {
            drained = drained.saturating_add(len);
            if drained > MAX_LINE_DRAIN_BYTES {
                reader.consume(len);
                return Err(HostError::InputFlood);
            }
        }
        reader.consume(len);
    }
    let s = String::from_utf8(raw).map_err(|_| HostError::Io("non-UTF-8 stdin".to_string()))?;
    *out = s;
    Ok(Some(out.len()))
}

/// Runs a native window session using `window-core` + `window-cadence-input`.
pub fn run_with_window_backend<B: WindowBackend>(
    backend: &mut B,
    cfg: &Config,
) -> Result<RunSummary, HostError> {
    let assets = VerifiedAssets::load_verified()?;
    let mut session = QuestSession::new(assets, cfg.region, cfg.seed)?;
    let window = WindowBuilder::new()
        .title("play-quest2d")
        .initial_size(LogicalSize::new(640.0, 360.0))
        .build_with(backend)?;

    let mut normalizer = InputNormalizer::normalizer_new(0, DeadzoneConfig::deadzone_default())?;
    let mut scheduler = CadenceScheduler::scheduler_new(RefreshRate::Hz60)?;
    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let mut prev_state = InputState {
        player_id: PlayerId::new(0),
        held_buttons: 0,
        axes: [0; game_input_frame::AXIS_SLOT_COUNT],
    };
    let mut samples = Vec::with_capacity(MAX_EVENTS_PER_FRAME);
    let mut frames_done = 0u32;

    while frames_done < cfg.frames {
        let now_ns = (frames_done as u64).saturating_mul(interval_ns);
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
                        if sc == SC_QUIT && *state == ElementState::Pressed {
                            close = true;
                        }
                        samples.push(RawInputSample::sample_keyboard(
                            now_ns, 0, sc, *state, *modifiers,
                        ));
                    }
                }
                _ => {}
            }
        }
        if close {
            return summarize_session(&session, cfg, frames_done);
        }
        let live = normalizer.normalizer_process_batch(frames_done as u64, &samples)?;

        let buttons = match &cfg.input {
            InputSource::Demo => decide_demo_input(&mut session.world),
            InputSource::Script(script) => script.buttons_at(frames_done),
            InputSource::Live => (live.held_buttons as u16) & SIM_BUTTON_MASK,
        };

        let mut changes = [ActionChange::Button {
            action_id: ButtonActionId::new(0),
            down: false,
        }; BUTTON_SLOTS as usize];
        let mut change_count = 0usize;
        for bit_idx in 0..7u8 {
            let mask = 1u16 << bit_idx;
            let was = (prev_state.held_buttons & (mask as u64)) != 0;
            let now = (buttons & mask) != 0;
            if was != now && change_count < changes.len() {
                changes[change_count] = ActionChange::Button {
                    action_id: ButtonActionId::new(bit_idx),
                    down: now,
                };
                change_count += 1;
            }
        }
        let action_frame = reduce_frame(&prev_state, frames_done as u64, &changes[..change_count])?;
        prev_state.held_buttons = action_frame.held_buttons;

        let cadence = scheduler.scheduler_step(now_ns)?;
        if cadence.sim_ticks_to_run > 0 {
            session.step_and_render(buttons, cfg.verify_render_list)?;
        }
        let _ = window.set_title(&window_title(&session.world));
        frames_done += 1;
    }

    summarize_session(&session, cfg, frames_done)
}

fn summarize_session(
    session: &QuestSession,
    cfg: &Config,
    frames_done: u32,
) -> Result<RunSummary, HostError> {
    let shards = session
        .world
        .quest
        .counter(quest_counters::COUNTER_SHARDS)
        .unwrap_or(0);
    let guardian = session
        .world
        .quest
        .flag(quest_flags::FLAG_GUARDIAN_DEFEATED)
        .unwrap_or(false);
    Ok(RunSummary {
        mode: cfg.mode,
        starting_region: cfg.region,
        ending_region: session.world.region_id,
        frames_simulated: frames_done,
        shards_collected: shards,
        guardian_defeated: guardian,
        victory: session.world.is_victory(),
        state_digest_hex: hex_digest(&session.world.state_digest()),
        render_hash_hex: hex_digest(&session.last_render_hash),
        fb_hash: session.last_fb_hash,
        audio_hash: session.audio.audio_hash(),
        replay_verified: false,
        render_list_verified: cfg.verify_render_list,
        replay_wire_bytes: 0,
    })
}

/// Interactive ASCII stdin loop when `--mode ascii` is used with `InputSource::Live`.
fn run_ascii_interactive(cfg: &Config) -> Result<RunSummary, HostError> {
    let assets = VerifiedAssets::load_verified()?;
    let mut session = QuestSession::new(assets, cfg.region, cfg.seed)?;
    let stdin = io::stdin();
    let mut lock = stdin.lock();
    let mut line = String::new();
    let mut invalid_attempts = 0u32;
    let mut lines_processed = 0u32;
    let mut frames_done = 0u32;

    while frames_done < cfg.frames && lines_processed < MAX_INTERACTIVE_LINES {
        let ascii = render_world_ascii(&session.world)?;
        let _ = write_stdout_safe(&format!("{ascii}\n> "));
        let _ = io::stdout().flush();

        let Some(_) = read_line_bounded(&mut lock, &mut line)? else {
            break;
        };
        lines_processed += 1;
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("quit") || trimmed.eq_ignore_ascii_case("q") {
            break;
        }
        match parse_script(trimmed) {
            Ok(script) => {
                invalid_attempts = 0;
                for step in &script.steps {
                    for _ in 0..step.frames {
                        if frames_done >= cfg.frames {
                            break;
                        }
                        if (step.buttons & BTN_QUIT) != 0 {
                            return summarize_session(&session, cfg, frames_done);
                        }
                        session.step_and_render(step.buttons, cfg.verify_render_list)?;
                        frames_done += 1;
                    }
                }
            }
            Err(e) => {
                invalid_attempts += 1;
                let _ = write_stderr_safe(&format!("input error: {e}\n"));
                if invalid_attempts >= MAX_INVALID_ATTEMPTS {
                    return Err(HostError::TooManyInvalidLines);
                }
            }
        }
    }

    summarize_session(&session, cfg, frames_done)
}

/// Top-level CLI entry point returning a process exit code.
pub fn run_cli_stdio<I>(args: I) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let action = match parse_cli_args_os(args) {
        Ok(a) => a,
        Err(e) => {
            let _ = write_stderr_safe(&format!("error: {e}\n"));
            return 2;
        }
    };

    match action {
        CliAction::Help => {
            let _ = write_stdout_safe(help_text());
            0
        }
        CliAction::Version => {
            let _ = write_stdout_safe(version_text());
            0
        }
        CliAction::VerifyAssets => match verify_asset_pack_security() {
            Ok(assets) => {
                let _ = write_stdout_safe(&format!(
                    "play-quest2d assets_verified=true gap1_bytes={} gap1_digest={}\n",
                    assets.gap1_wire_bytes,
                    hex_digest(&assets.gap1_digest)
                ));
                0
            }
            Err(e) => {
                let _ = write_stderr_safe(&format!("error: {e}\n"));
                1
            }
        },
        CliAction::VerifyQuests => match verify_quest_pack_security() {
            Ok(assets) => {
                let _ = write_stdout_safe(&format!(
                    "play-quest2d quests_verified=true nodes={} gdq1_bytes={} gdq1_digest={}\n",
                    assets.dialogue_graph.node_count(),
                    assets.gdq1_wire_bytes,
                    hex_digest(&assets.gdq1_digest)
                ));
                0
            }
            Err(e) => {
                let _ = write_stderr_safe(&format!("error: {e}\n"));
                1
            }
        },
        CliAction::Run(cfg) => {
            let res = match cfg.mode {
                Mode::Window => run_window_mode(&cfg),
                Mode::Ascii if cfg.input == InputSource::Live => run_ascii_interactive(&cfg),
                Mode::Ascii | Mode::Headless => run_session(&cfg),
            };
            match res {
                Ok(summary) => {
                    let stdout = io::stdout();
                    let mut lock = stdout.lock();
                    let _ = write_locked_safe(&mut lock, &summary.format_line());
                    0
                }
                Err(e) => {
                    let _ = write_stderr_safe(&format!("error: {e}\n"));
                    1
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn run_window_mode(cfg: &Config) -> Result<RunSummary, HostError> {
    let mut backend = window_win32::Win32Backend::new();
    run_with_window_backend(&mut backend, cfg)
}

#[cfg(target_os = "macos")]
fn run_window_mode(cfg: &Config) -> Result<RunSummary, HostError> {
    let mut backend = window_appkit::AppKitBackend::new();
    run_with_window_backend(&mut backend, cfg)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn run_window_mode(_cfg: &Config) -> Result<RunSummary, HostError> {
    Err(HostError::UnsupportedWindowPlatform)
}

fn hex_digest(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for &b in bytes {
        use core::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}
