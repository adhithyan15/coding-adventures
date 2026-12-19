//! # Host: Headless, ASCII, and Native Window Sessions
//!
//! ```text
//!   InputSource ─┬─ Demo ─────► autopilot_buttons(&Game) ─┐
//!                ├─ Script ───► InputScript::buttons_at ──┤   held mask
//!                ├─ ASCII ────► bounded stdin script lines ┤
//!                └─ Window ───► WindowEvent ─► RawInputSample ─► InputNormalizer
//!                                                          │   (window-cadence-input)
//!                                                          ▼
//!                  game_input_frame::reduce_frame  (held → pressed / released edges)
//!                                                          │
//!       game-clock (headless/ascii, fixed 1/60 s)  or  CadenceScheduler (window, wall clock)
//!                                                          │  steps_to_run
//!                                                          ▼
//!                      Game::step × N ─► Renderer::render ─► fb hash / ASCII / window HUD
//! ```
//!
//! All loops are bounded by `Config::frames <= MAX_FRAMES`; per-frame event
//! batches, stdin lines, drained bytes, and invalid attempts all have hard caps.

use crate::cli::{
    parse_cli_args_os, write_locked_safe, write_stderr_safe, write_stdout_safe, CliAction, Config,
    InputSource, Mode, MAX_FRAMES,
};
use crate::demo::autopilot_buttons;
use crate::game::{Game, GameError, PlayerIntent, PlayerState};
use crate::render::{render_ascii, RenderError, Renderer};
use crate::script::{parse_script, BUTTON_MASK};
use game_clock::{ClockError, GameClockConfig, GameClockState, DEFAULT_60HZ_DT_NS};
use game_input_frame::{
    reduce_frame, ActionChange, ActionFrame, ButtonActionId, FrameError, InputState, PlayerId,
};
use std::io::{self, BufRead, Write};
use window_cadence_input::{
    CadenceInputError, CadenceScheduler, DeadzoneConfig, InputNormalizer, RawInputSample,
    RefreshRate,
};
use window_core::{
    Key, LogicalSize, NamedKey, Window, WindowBackend, WindowBuilder, WindowError, WindowEvent,
};

/// Maximum window events consumed per frame (`CWE-400`).
pub const MAX_EVENTS_PER_FRAME: usize = 256;
/// Maximum bytes in one interactive stdin line.
pub const MAX_INPUT_LINE_BYTES: usize = 4_096;
/// Maximum bytes drained from one oversized line before aborting.
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;
/// Maximum consecutive invalid interactive lines.
pub const MAX_INVALID_ATTEMPTS: u32 = 64;
/// Maximum interactive lines processed per session.
pub const MAX_INTERACTIVE_LINES: u32 = 100_000;
/// Maximum simulation ticks executed for one presentation frame.
pub const MAX_TICKS_PER_FRAME: u32 = game_clock::DEFAULT_MAX_FRAME_STEPS;

/// Button slot: left.
pub const BTN_LEFT: u8 = 0;
/// Button slot: right.
pub const BTN_RIGHT: u8 = 1;
/// Button slot: up.
pub const BTN_UP: u8 = 2;
/// Button slot: down.
pub const BTN_DOWN: u8 = 3;
/// Button slot: jump.
pub const BTN_JUMP: u8 = 4;
/// Button slot: quit.
pub const BTN_QUIT: u8 = 5;
const BUTTON_SLOTS: u8 = 6;

const SC_LEFT: u32 = 0x25;
const SC_UP: u32 = 0x26;
const SC_RIGHT: u32 = 0x27;
const SC_DOWN: u32 = 0x28;
const SC_JUMP: u32 = 0x20;
const SC_QUIT: u32 = 0x1b;

/// Host-level errors.
#[derive(Debug, Clone, PartialEq)]
pub enum HostError {
    /// Simulation error.
    Game(GameError),
    /// Rendering error.
    Render(RenderError),
    /// Game clock error.
    Clock(ClockError),
    /// Input frame reduction error.
    Input(FrameError),
    /// Cadence / normalizer error.
    Cadence(CadenceInputError),
    /// Window backend error.
    Window(String),
    /// I/O error (message only, to stay `Clone`).
    Io(String),
    /// Interactive line exceeded [`MAX_LINE_DRAIN_BYTES`].
    InputFlood,
    /// Too many consecutive invalid interactive lines.
    TooManyInvalidLines,
    /// `--mode window` requested on a platform without a window backend.
    UnsupportedWindowPlatform,
}

impl core::fmt::Display for HostError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Game(e) => write!(f, "{e}"),
            Self::Render(e) => write!(f, "{e}"),
            Self::Clock(e) => write!(f, "clock error: {e:?}"),
            Self::Input(e) => write!(f, "input frame error: {e:?}"),
            Self::Cadence(e) => write!(f, "cadence/input error: {e:?}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InputFlood => write!(f, "input line flood exceeded {MAX_LINE_DRAIN_BYTES} bytes"),
            Self::TooManyInvalidLines => {
                write!(
                    f,
                    "too many invalid input lines (max {MAX_INVALID_ATTEMPTS})"
                )
            }
            Self::UnsupportedWindowPlatform => write!(
                f,
                "--mode window is only available on Windows and macOS; use --mode ascii or headless"
            ),
        }
    }
}

impl std::error::Error for HostError {}

impl From<GameError> for HostError {
    fn from(v: GameError) -> Self {
        Self::Game(v)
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

/// Deterministic end-of-run report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    /// Mode name.
    pub mode: &'static str,
    /// Input source name.
    pub input: &'static str,
    /// Stage number.
    pub stage: u8,
    /// Stage name.
    pub stage_name: &'static str,
    /// Presentation frames run.
    pub frames: u64,
    /// Simulation ticks run.
    pub ticks: u64,
    /// Goal reached.
    pub cleared: bool,
    /// Tick the goal was reached.
    pub clear_tick: Option<u64>,
    /// Coins collected.
    pub coins: u32,
    /// Coins in stage.
    pub coins_total: u32,
    /// Hurt count.
    pub deaths: u32,
    /// Player pixel position (top-left of AABB).
    pub player_px: (i32, i32),
    /// Player state name.
    pub player_state: &'static str,
    /// Alive entities.
    pub entities: usize,
    /// Jumps performed.
    pub jumps: u32,
    /// Rolling state hash.
    pub state_hash: u64,
    /// Final framebuffer hash.
    pub fb_hash: u64,
    /// Rolling audio hash.
    pub audio_hash: u64,
}

impl RunSummary {
    /// Single-line machine-readable report.
    pub fn format_line(&self) -> String {
        let clear = self
            .clear_tick
            .map_or_else(|| "-".to_string(), |t| t.to_string());
        format!(
            "play-platformer2d mode={} input={} stage={} name=\"{}\" frames={} ticks={} cleared={} clear_tick={} coins={}/{} deaths={} player_px=({},{}) state={} entities={} jumps={} state_hash=0x{:016x} fb_hash=0x{:016x} audio_hash=0x{:016x}\n",
            self.mode,
            self.input,
            self.stage,
            self.stage_name,
            self.frames,
            self.ticks,
            self.cleared,
            clear,
            self.coins,
            self.coins_total,
            self.deaths,
            self.player_px.0,
            self.player_px.1,
            self.player_state,
            self.entities,
            self.jumps,
            self.state_hash,
            self.fb_hash,
            self.audio_hash,
        )
    }
}

/// One running game plus its renderer, clock, and input-edge state.
pub struct Session {
    game: Game,
    renderer: Renderer,
    clock: GameClockState,
    input_state: InputState,
    pending_pressed: u8,
    frames: u64,
    fb_hash: u64,
}

impl Session {
    /// Create a session for `stage` with camera-shake `seed`.
    pub fn new(stage: u8, seed: u64) -> Result<Self, HostError> {
        let game = Game::new(stage, seed)?;
        let mut renderer = Renderer::new()?;
        let fb_hash = renderer.render(&game)?;
        Ok(Self {
            game,
            renderer,
            clock: GameClockState::new(GameClockConfig::standard_60hz())?,
            input_state: InputState {
                player_id: PlayerId::new(0),
                held_buttons: 0,
                axes: [0; game_input_frame::AXIS_SLOT_COUNT],
            },
            pending_pressed: 0,
            frames: 0,
            fb_hash,
        })
    }

    /// Borrow the game.
    pub const fn game(&self) -> &Game {
        &self.game
    }

    /// Borrow the renderer.
    pub const fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Presentation frames run so far.
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// Reduce a held `BUTTON_*` mask into an [`ActionFrame`] with edges.
    pub fn reduce_buttons(&mut self, held: u8) -> Result<ActionFrame, HostError> {
        let mut changes = [ActionChange::Button {
            action_id: ButtonActionId::new(0),
            down: false,
        }; BUTTON_SLOTS as usize];
        for (slot, change) in (0u8..).zip(changes.iter_mut()) {
            *change = ActionChange::Button {
                action_id: ButtonActionId::new(slot),
                down: held & (1 << slot) != 0,
            };
        }
        let frame = reduce_frame(&self.input_state, self.frames, &changes)?;
        self.input_state.held_buttons = frame.held_buttons;
        Ok(frame)
    }

    /// Run `ticks` simulation steps with the given held / pressed masks.
    ///
    /// `ticks` is clamped to [`MAX_TICKS_PER_FRAME`] (`CWE-835`): a hostile or
    /// buggy caller can never request an unbounded catch-up loop. A rising
    /// edge that lands on a frame with zero ticks is carried to the next
    /// executed tick so no jump press is ever dropped.
    pub fn run_ticks(&mut self, held: u8, pressed: u8, ticks: u32) -> Result<(), HostError> {
        self.pending_pressed |= pressed & BUTTON_MASK;
        for _ in 0..ticks.min(MAX_TICKS_PER_FRAME) {
            let intent = PlayerIntent::from_buttons(held & BUTTON_MASK, self.pending_pressed);
            self.pending_pressed = 0;
            let _ = self.game.step(intent)?;
        }
        Ok(())
    }

    /// Advance one fixed 60 Hz presentation frame (game-clock paced).
    pub fn step_frame(&mut self, held: u8) -> Result<(), HostError> {
        let action = self.reduce_buttons(held)?;
        let step = self.clock.advance(DEFAULT_60HZ_DT_NS)?;
        self.finish_frame(&action, step.steps_to_run)
    }

    fn finish_frame(&mut self, action: &ActionFrame, ticks: u32) -> Result<(), HostError> {
        let mask = u64::from(BUTTON_MASK);
        // Masked to the low 5 bits, so the narrowing is lossless.
        let held = (action.held_buttons & mask) as u8;
        let pressed = (action.pressed_buttons & mask) as u8;
        self.run_ticks(held, pressed, ticks)?;
        let _ = self.game.mix_audio_frame()?;
        self.frames = self.frames.saturating_add(1);
        Ok(())
    }

    /// Render the current state; returns the framebuffer hash.
    pub fn render(&mut self) -> Result<u64, HostError> {
        self.fb_hash = self.renderer.render(&self.game)?;
        Ok(self.fb_hash)
    }

    /// Build the run summary.
    pub fn summary(&self, mode: Mode, input: &InputSource) -> RunSummary {
        let g = &self.game;
        let body = g.body();
        RunSummary {
            mode: mode.name(),
            input: match input {
                InputSource::Live => "live",
                InputSource::Demo => "demo",
                InputSource::Script(_) => "script",
            },
            stage: g.stage_index(),
            stage_name: g.stage().name,
            frames: self.frames,
            ticks: g.tick(),
            cleared: g.cleared(),
            clear_tick: g.clear_tick(),
            coins: g.coins(),
            coins_total: g.coins_total(),
            deaths: g.deaths(),
            player_px: (body.x.div_euclid(256), body.y.div_euclid(256)),
            player_state: match g.player_state() {
                PlayerState::Playing => "playing",
                PlayerState::Hurt { .. } => "hurt",
                PlayerState::Cleared => "cleared",
            },
            entities: g.entity_count(),
            jumps: g.stats().jumps,
            state_hash: g.state_hash(),
            fb_hash: self.fb_hash,
            audio_hash: g.audio_hash(),
        }
    }

    fn scripted_buttons(&self, input: &InputSource) -> u8 {
        match input {
            InputSource::Demo => autopilot_buttons(&self.game),
            InputSource::Script(s) => s.buttons_at(self.frames),
            InputSource::Live => 0,
        }
    }
}

/// Read one `\n`-terminated line of at most `max` bytes.
///
/// Returns `Ok(None)` on EOF, `Ok(Some(Err(())))` for an oversized or
/// non-UTF-8 line (fully drained), and [`HostError::InputFlood`] when an
/// oversized line exceeds [`MAX_LINE_DRAIN_BYTES`].
#[allow(clippy::type_complexity)]
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max: usize,
) -> Result<Option<Result<String, ()>>, HostError> {
    let mut buf: Vec<u8> = Vec::new();
    let mut overflow = false;
    let mut drained = 0usize;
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

/// Run a non-window session (headless or ASCII) against `reader` / `writer`.
pub fn run_session<R: BufRead, W: Write>(
    config: &Config,
    reader: &mut R,
    writer: &mut W,
) -> Result<RunSummary, HostError> {
    let frames = config.frames.min(MAX_FRAMES);
    let mut session = Session::new(config.stage, config.seed)?;
    match (config.mode, &config.input) {
        (Mode::Window, _) => return Err(HostError::UnsupportedWindowPlatform),
        (Mode::Ascii, InputSource::Live) => {
            run_interactive_ascii(&mut session, frames, reader, writer)?;
        }
        (mode, input) => {
            let every = u64::from(config.ascii_every.max(1));
            for _ in 0..frames {
                let held = session.scripted_buttons(input);
                session.step_frame(held)?;
                if mode == Mode::Ascii && session.frames() % every == 0 {
                    write_locked_safe(writer, &render_ascii(session.game()))?;
                }
            }
            if mode == Mode::Ascii && session.frames() % every != 0 {
                write_locked_safe(writer, &render_ascii(session.game()))?;
            }
        }
    }
    let _ = session.render()?;
    let summary = session.summary(config.mode, &config.input);
    write_locked_safe(writer, &summary.format_line())?;
    Ok(summary)
}

fn run_interactive_ascii<R: BufRead, W: Write>(
    session: &mut Session,
    frames: u32,
    reader: &mut R,
    writer: &mut W,
) -> Result<(), HostError> {
    let budget = u64::from(frames);
    write_locked_safe(writer, &render_ascii(session.game()))?;
    write_locked_safe(
        writer,
        "Enter steps like 'R:20 RJ:12 N:5' (L R U D J N), empty line = 1 idle frame, 'q' quits.\n> ",
    )?;
    let mut invalid = 0u32;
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
                invalid += 1;
                if invalid > MAX_INVALID_ATTEMPTS {
                    return Err(HostError::TooManyInvalidLines);
                }
                write_locked_safe(writer, "error: line too long or not UTF-8\n> ")?;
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
                invalid += 1;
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
            session.step_frame(script.buttons_at(f))?;
        }
        write_locked_safe(writer, &render_ascii(session.game()))?;
        write_locked_safe(writer, "> ")?;
    }
    write_locked_safe(writer, "\n")?;
    Ok(())
}

fn bind_scancodes(normalizer: &mut InputNormalizer) -> Result<(), CadenceInputError> {
    normalizer.normalizer_bind_scancode(SC_LEFT, BTN_LEFT)?;
    normalizer.normalizer_bind_scancode(SC_RIGHT, BTN_RIGHT)?;
    normalizer.normalizer_bind_scancode(SC_UP, BTN_UP)?;
    normalizer.normalizer_bind_scancode(SC_DOWN, BTN_DOWN)?;
    normalizer.normalizer_bind_scancode(SC_JUMP, BTN_JUMP)?;
    normalizer.normalizer_bind_scancode(SC_QUIT, BTN_QUIT)?;
    Ok(())
}

/// Map a window key to a platformer scancode.
///
/// Up / W / Space / Z all jump, matching common platformer layouts.
pub fn key_to_scancode(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(SC_LEFT),
        Key::Named(NamedKey::ArrowRight) => Some(SC_RIGHT),
        Key::Named(NamedKey::ArrowDown) => Some(SC_DOWN),
        Key::Named(NamedKey::ArrowUp) | Key::Named(NamedKey::Space) => Some(SC_JUMP),
        Key::Named(NamedKey::Escape) => Some(SC_QUIT),
        Key::Character(ch) => match ch.as_str() {
            "a" | "A" => Some(SC_LEFT),
            "d" | "D" => Some(SC_RIGHT),
            "s" | "S" => Some(SC_DOWN),
            "w" | "W" | "z" | "Z" | " " => Some(SC_JUMP),
            "q" | "Q" => Some(SC_QUIT),
            _ => None,
        },
        _ => None,
    }
}

/// Window HUD title for the current game state.
pub fn window_title(game: &Game) -> String {
    format!(
        "Platformer2D | Stage {}: {} | coins {}/{} | deaths {}{}",
        game.stage_index(),
        game.stage().name,
        game.coins(),
        game.coins_total(),
        game.deaths(),
        if game.cleared() {
            " | STAGE CLEAR!"
        } else {
            ""
        }
    )
}

/// Run `config` against any `window_core::WindowBackend`.
///
/// With `real_time = false` timestamps advance exactly one 60 Hz interval per
/// frame and nothing sleeps, so mock backends test the full window path
/// deterministically on every OS.
pub fn run_with_window_backend<B: WindowBackend, W: Write>(
    config: &Config,
    backend: &mut B,
    writer: &mut W,
    real_time: bool,
) -> Result<RunSummary, HostError> {
    let window = WindowBuilder::new()
        .title("Platformer2D")
        .initial_size(LogicalSize::new(640.0, 360.0))
        .build_with(backend)?;
    let mut session = Session::new(config.stage, config.seed)?;
    let mut normalizer = InputNormalizer::normalizer_new(0, DeadzoneConfig::deadzone_default())?;
    bind_scancodes(&mut normalizer)?;
    let mut scheduler = CadenceScheduler::scheduler_new(RefreshRate::Hz60)?;
    let interval_ns = RefreshRate::Hz60.refresh_interval_ns()?;
    let start = std::time::Instant::now();
    let mut samples: Vec<RawInputSample> = Vec::with_capacity(MAX_EVENTS_PER_FRAME);
    let mut last_ns = 0u64;

    for frame_idx in 0..u64::from(config.frames.min(MAX_FRAMES)) {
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
        let quit = live.held_buttons & (1 << BTN_QUIT) != 0;
        if close || quit {
            break;
        }
        let action = match &config.input {
            InputSource::Live => live.game_frame_to_action(),
            other => {
                let held = session.scripted_buttons(other);
                session.reduce_buttons(held)?
            }
        };
        let cadence = scheduler.scheduler_step(now_ns)?;
        session.finish_frame(&action, cadence.sim_ticks_to_run)?;
        if cadence.should_present || !real_time {
            let _ = session.render()?;
            let _ = window.request_redraw();
        }
        if frame_idx % 30 == 0 {
            let _ = window.set_title(&window_title(session.game()));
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
    let _ = session.render()?;
    let summary = session.summary(Mode::Window, &config.input);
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

/// Binary entry helper; returns the process exit code (`0` ok, `1` runtime, `2` usage).
pub fn run_cli_stdio<I>(args: I) -> i32
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let action = match parse_cli_args_os(args) {
        Ok(a) => a,
        Err(err) => {
            let _ = write_stderr_safe(&format!("play-platformer2d: {err}\n"));
            return 2;
        }
    };
    let config = match action {
        CliAction::Help => return i32::from(write_stdout_safe(crate::cli::help_text()).is_err()),
        CliAction::Version => {
            return i32::from(write_stdout_safe(crate::cli::version_text()).is_err())
        }
        CliAction::Run(config) => config,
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
            let _ = write_stderr_safe(&format!("play-platformer2d: {err}\n"));
            1
        }
    }
}
