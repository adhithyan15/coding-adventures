//! Hostile-input verification for `play-platformer2d`.
//!
//! * `CWE-20`  — malformed CLI flags, stage / mode / seed / frames / script values.
//! * `CWE-176` — non-UTF-8 `argv`.
//! * `CWE-190` — integer overflow in counts, seeds, tick budgets, script totals.
//! * `CWE-400` / `CWE-835` — argument, script, line, event, entity, stage, and
//!   per-frame tick caps; no unbounded loops or allocations.
//! * `CWE-117` / `CWE-150` — diagnostics never echo raw control characters.

use play_platformer2d::script::{BUTTON_JUMP, BUTTON_LEFT, BUTTON_RIGHT, MAX_STEP_FRAMES};
use play_platformer2d::stages::{MAX_SPAWNS, MAX_STAGE_HEIGHT, MAX_STAGE_WIDTH};
use play_platformer2d::{
    parse_cli_args_os, parse_script, parse_stage, read_line_bounded, run_session,
    run_with_window_backend, CliAction, CliError, Config, Game, HostError, InputSource, Mode,
    PlayerIntent, ScriptError, Session, StageError, DEFAULT_SEED, MAX_ARGS, MAX_ARG_BYTES,
    MAX_ENTITIES, MAX_EVENTS_PER_FRAME, MAX_FRAMES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES,
    MAX_SCRIPT_BYTES, MAX_SCRIPT_STEPS, MAX_TICKS_PER_FRAME,
};
use std::cell::Cell;
use std::ffi::OsString;
use std::io::{self, Cursor, Write};
use std::process::Command;
use window_core::{
    ElementState, Key, LogicalSize, ModifiersState, NamedKey, PhysicalSize, RenderTarget,
    Win32RenderTarget, Window, WindowAttributes, WindowBackend, WindowError, WindowEvent, WindowId,
};

fn parse(args: &[&str]) -> Result<CliAction, CliError> {
    parse_cli_args_os(args.iter().map(OsString::from))
}

fn cfg(mode: Mode, stage: u8, frames: u32, input: InputSource) -> Config {
    Config {
        mode,
        stage,
        frames,
        seed: DEFAULT_SEED,
        input,
        ascii_every: 30,
    }
}

// ---------------------------------------------------------------------------
// CWE-20: malformed CLI
// ---------------------------------------------------------------------------

#[test]
fn cwe20_rejects_invalid_modes_stages_frames_seeds() {
    for (args, want) in [
        (vec!["--mode", "3d"], "InvalidMode"),
        (vec!["--mode", ""], "InvalidMode"),
        (vec!["--stage", "0"], "InvalidStage"),
        (vec!["--stage", "4"], "InvalidStage"),
        (vec!["--stage", "-1"], "InvalidStage"),
        (vec!["--stage", "1.5"], "InvalidStage"),
        (vec!["--stage", "256"], "InvalidStage"),
        (vec!["--stage", " 1"], "InvalidStage"),
        (vec!["--frames", "0"], "InvalidFrames"),
        (vec!["--frames", "abc"], "InvalidFrames"),
        (vec!["--frames", "+5"], "InvalidFrames"),
        (vec!["--seed", "-3"], "InvalidSeed"),
        (vec!["--seed", "0x"], "InvalidSeed"),
        (vec!["--seed", "0xZZ"], "InvalidSeed"),
        (vec!["--ascii-every", "0"], "InvalidAsciiEvery"),
        (vec!["--ascii-every", "3601"], "InvalidAsciiEvery"),
        (vec!["--bogus"], "UnknownFlag"),
        (vec!["stage"], "UnknownFlag"),
        (vec!["--demo=yes"], "UnknownFlag"),
        (vec!["--mode"], "MissingValue"),
        (vec!["--script"], "MissingValue"),
        (vec!["--stage", "1", "--stage", "2"], "DuplicateFlag"),
        (vec!["--demo", "--demo"], "DuplicateFlag"),
        (vec!["--demo", "--script", "R:5"], "ConflictingInput"),
        (vec!["--script", "Q:5"], "Script"),
        (vec!["--script", ""], "Script"),
    ] {
        let err = parse(&args).expect_err("must reject");
        assert!(
            format!("{err:?}").starts_with(want),
            "{args:?} -> {err:?}, expected {want}"
        );
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn cwe20_accepts_boundary_values() {
    let CliAction::Run(c) = parse(&[
        "--mode",
        "ascii",
        "--stage",
        "3",
        "--frames",
        &MAX_FRAMES.to_string(),
        "--seed",
        "18446744073709551615",
        "--ascii-every",
        "3600",
        "--script",
        "R:1",
    ])
    .expect("boundaries") else {
        panic!("expected run");
    };
    assert_eq!(c.frames, MAX_FRAMES);
    assert_eq!(c.seed, u64::MAX);
    assert!(matches!(c.input, InputSource::Script(_)));
}

#[test]
fn cwe117_diagnostics_strip_control_characters() {
    let err = parse(&["--mode", "\u{1b}[2J\u{7}evil"]).expect_err("reject");
    let msg = err.to_string();
    assert!(!msg.chars().any(|c| c.is_control()), "{msg:?}");
    let err = parse(&[&format!("--{}", "x".repeat(5_000))]).expect_err("reject");
    assert!(err.to_string().len() < 200);
}

#[test]
fn cwe176_non_utf8_argv_is_rejected() {
    #[cfg(unix)]
    let bad = {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(vec![b'-', b'-', 0xff, 0xfe])
    };
    #[cfg(windows)]
    let bad = {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[0x2d, 0x2d, 0xd800])
    };
    let res = parse_cli_args_os(vec![OsString::from("--demo"), bad.clone()]);
    assert_eq!(res, Err(CliError::InvalidUtf8Argument));

    let exe = env!("CARGO_BIN_EXE_play-platformer2d");
    let out = Command::new(exe).arg(bad).output().expect("spawn");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn binary_exit_codes_and_sanitized_stderr() {
    let exe = env!("CARGO_BIN_EXE_play-platformer2d");
    let out = Command::new(exe)
        .args(["--stage", "\u{1b}]0;pwned\u{7}"])
        .output()
        .expect("spawn");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("invalid --stage"));
    assert!(!stderr.contains('\u{1b}') && !stderr.contains('\u{7}'));
    let out = Command::new(exe)
        .args(["--mode", "headless", "--frames", "999999999"])
        .output()
        .expect("spawn");
    assert_eq!(out.status.code(), Some(2));
}

// ---------------------------------------------------------------------------
// CWE-190: overflow
// ---------------------------------------------------------------------------

#[test]
fn cwe190_numeric_overflow_is_rejected_not_wrapped() {
    for v in [
        "4294967296",
        "99999999999999999999999",
        "18446744073709551616",
    ] {
        assert!(matches!(
            parse(&["--frames", v]),
            Err(CliError::InvalidFrames(_))
        ));
    }
    assert!(matches!(
        parse(&["--seed", "18446744073709551616"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert!(matches!(
        parse(&["--seed", "0x1FFFFFFFFFFFFFFFF"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert!(matches!(
        parse(&["--stage", "4294967297"]),
        Err(CliError::InvalidStage(_))
    ));
    let s = parse_script(&format!("R:{MAX_STEP_FRAMES}")).expect("max step");
    assert_eq!(s.buttons_at(u64::MAX), 0);
    assert!(matches!(
        parse_script("R:4294967296"),
        Err(ScriptError::InvalidCount { .. })
    ));
}

#[test]
fn cwe190_cwe835_extreme_tick_requests_are_clamped() {
    let mut s = Session::new(1, 0).expect("session");
    s.run_ticks(BUTTON_RIGHT, 0, u32::MAX).expect("clamped");
    assert_eq!(s.game().tick(), u64::from(MAX_TICKS_PER_FRAME));
    s.run_ticks(0, 0, 0).expect("zero ticks");
    assert_eq!(s.game().tick(), u64::from(MAX_TICKS_PER_FRAME));
}

#[test]
fn cwe190_world_edges_and_long_runs_stay_in_bounds() {
    for stage in 1..=3u8 {
        let mut g = Game::new(stage, u64::MAX).expect("game");
        let world_w = i32::from(g.stage().width) * 16 * 256;
        for t in 0..1_500u32 {
            let held = if (t / 200) % 2 == 0 {
                BUTTON_LEFT
            } else {
                BUTTON_RIGHT
            };
            let pressed = if t % 23 == 0 { BUTTON_JUMP } else { 0 };
            g.step(PlayerIntent::from_buttons(held | BUTTON_JUMP, pressed))
                .expect("step");
            let b = g.body();
            assert!(b.x >= 0 && b.x + b.w <= world_w, "x in world");
        }
    }
}

// ---------------------------------------------------------------------------
// CWE-400 / CWE-835: resource caps
// ---------------------------------------------------------------------------

#[test]
fn cwe400_argument_count_and_length_caps() {
    let many: Vec<OsString> = (0..=MAX_ARGS).map(|_| OsString::from("--demo")).collect();
    assert_eq!(parse_cli_args_os(many), Err(CliError::TooManyArguments));
    let long = OsString::from("x".repeat(MAX_ARG_BYTES + 1));
    assert_eq!(
        parse_cli_args_os(vec![long]),
        Err(CliError::ArgumentTooLong)
    );
}

#[test]
fn cwe400_script_length_and_step_caps() {
    let long = "N".repeat(MAX_SCRIPT_BYTES + 1);
    assert!(matches!(parse_script(&long), Err(ScriptError::TooLong(_))));
    let steps = "R ".repeat(MAX_SCRIPT_STEPS + 1);
    assert_eq!(parse_script(&steps), Err(ScriptError::TooManySteps));
    assert!(matches!(
        parse(&["--script", &"R ".repeat(MAX_SCRIPT_STEPS + 1)]),
        Err(CliError::Script(ScriptError::TooManySteps))
    ));
}

#[test]
fn cwe400_stage_size_and_spawn_caps() {
    let wide = format!("P{}G", ".".repeat(MAX_STAGE_WIDTH));
    assert!(matches!(
        parse_stage("w", &[wide.as_str()]),
        Err(StageError::InvalidDimensions { .. })
    ));
    let tall: Vec<&str> = std::iter::once("PG")
        .chain(std::iter::repeat_n("#", MAX_STAGE_HEIGHT))
        .collect();
    assert!(matches!(
        parse_stage("t", &tall),
        Err(StageError::InvalidDimensions { .. })
    ));
    let coins = "o".repeat(MAX_SPAWNS);
    assert!(matches!(
        parse_stage("c", &["PG", coins.as_str()]),
        Err(StageError::TooManySpawns(_))
    ));
}

#[test]
fn cwe400_entity_cap_holds_while_collecting_a_coin_carpet() {
    // MAX_SPAWNS - 1 coins + goal: every collect despawns a coin and spawns a
    // pop, exercising generational slot reuse right at the spawn ceiling.
    let coins = "o".repeat(MAX_SPAWNS - 1);
    let row = format!("P{coins}G");
    let floor = "#".repeat(row.len());
    let stage = parse_stage("carpet", &["", "", row.as_str(), floor.as_str()]).expect("carpet");
    let mut g = Game::from_stage(7, stage, 1).expect("game");
    assert_eq!(g.entity_count(), MAX_SPAWNS);
    for _ in 0..1_800 {
        g.step(PlayerIntent::from_buttons(BUTTON_RIGHT, 0))
            .expect("step");
        assert!(g.entity_count() <= MAX_ENTITIES);
    }
    assert_eq!(g.coins(), u32::try_from(MAX_SPAWNS - 1).expect("fits"));
    assert!(g.cleared());
    assert_eq!(g.stats().dropped_effects, 0);
}

#[test]
fn cwe400_line_reader_caps_and_floods() {
    let mut r = Cursor::new(b"R:5\r\nnext\n".to_vec());
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES).expect("ok"),
        Some(Ok("R:5".to_string()))
    );
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES).expect("ok"),
        Some(Ok("next".to_string()))
    );
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES).expect("eof"),
        None
    );

    let mut long = vec![b'R'; MAX_INPUT_LINE_BYTES + 10];
    long.extend_from_slice(b"\nok\n");
    let mut r = Cursor::new(long);
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES).expect("drained"),
        Some(Err(()))
    );
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES).expect("next"),
        Some(Ok("ok".to_string()))
    );

    let mut r = Cursor::new(vec![0xff, 0xfe, b'\n']);
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES).expect("utf8"),
        Some(Err(()))
    );

    let mut r = Cursor::new(vec![b'x'; MAX_LINE_DRAIN_BYTES + MAX_INPUT_LINE_BYTES + 2]);
    assert_eq!(
        read_line_bounded(&mut r, MAX_INPUT_LINE_BYTES),
        Err(HostError::InputFlood)
    );
}

#[test]
fn cwe400_interactive_session_invalid_line_budget() {
    let input = "garbage!\n".repeat(200);
    let res = run_session(
        &cfg(Mode::Ascii, 1, 600, InputSource::Live),
        &mut Cursor::new(input.into_bytes()),
        &mut Vec::new(),
    );
    assert_eq!(res.err(), Some(HostError::TooManyInvalidLines));

    let flood = vec![b'R'; MAX_LINE_DRAIN_BYTES * 2];
    let res = run_session(
        &cfg(Mode::Ascii, 1, 600, InputSource::Live),
        &mut Cursor::new(flood),
        &mut Vec::new(),
    );
    assert_eq!(res.err(), Some(HostError::InputFlood));
}

#[test]
fn cwe400_interactive_frame_budget_caps_huge_scripts() {
    let input = format!("R:{MAX_STEP_FRAMES}\nR:{MAX_STEP_FRAMES}\n");
    let s = run_session(
        &cfg(Mode::Ascii, 1, 90, InputSource::Live),
        &mut Cursor::new(input.into_bytes()),
        &mut Vec::new(),
    )
    .expect("budgeted");
    assert_eq!(s.frames, 90);
}

struct FloodWindow;

impl Window for FloodWindow {
    fn id(&self) -> WindowId {
        WindowId(7)
    }
    fn logical_size(&self) -> LogicalSize {
        LogicalSize::new(640.0, 360.0)
    }
    fn physical_size(&self) -> PhysicalSize {
        PhysicalSize::new(640, 360)
    }
    fn scale_factor(&self) -> f64 {
        1.0
    }
    fn request_redraw(&self) -> Result<(), WindowError> {
        Ok(())
    }
    fn set_title(&self, _t: &str) -> Result<(), WindowError> {
        Ok(())
    }
    fn set_visible(&self, _v: bool) -> Result<(), WindowError> {
        Ok(())
    }
    fn render_target(&self) -> RenderTarget {
        RenderTarget::Win32(Win32RenderTarget { hwnd: 0 })
    }
}

struct FloodBackend {
    pumps: Cell<u32>,
    fail_at: Option<u32>,
}

impl WindowBackend for FloodBackend {
    type Window = FloodWindow;
    fn backend_name(&self) -> &'static str {
        "flood"
    }
    fn create_window(&mut self, _a: WindowAttributes) -> Result<FloodWindow, WindowError> {
        Ok(FloodWindow)
    }
    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        let n = self.pumps.get();
        self.pumps.set(n + 1);
        if self.fail_at == Some(n) {
            return Err(WindowError::backend("device lost"));
        }
        // 10k events per frame: alternating key spam, NaN pointers, junk text.
        let mut v = Vec::with_capacity(10_000);
        for i in 0..10_000u32 {
            v.push(match i % 4 {
                0 => WindowEvent::Key {
                    window_id: WindowId(7),
                    key: Key::Named(NamedKey::ArrowRight),
                    state: if i % 8 == 0 {
                        ElementState::Pressed
                    } else {
                        ElementState::Released
                    },
                    modifiers: ModifiersState::default(),
                    text: None,
                },
                1 => WindowEvent::PointerMoved {
                    window_id: WindowId(7),
                    x: f64::NAN,
                    y: f64::INFINITY,
                },
                2 => WindowEvent::Key {
                    window_id: WindowId(7),
                    key: Key::Character("\u{1b}".repeat(64)),
                    state: ElementState::Pressed,
                    modifiers: ModifiersState::default(),
                    text: None,
                },
                _ => WindowEvent::TextInput {
                    window_id: WindowId(7),
                    text: "\u{0}".repeat(32),
                },
            });
        }
        Ok(v)
    }
}

#[test]
fn cwe400_window_event_floods_are_bounded_and_errors_propagate() {
    const { assert!(MAX_EVENTS_PER_FRAME <= 256) };
    let mut backend = FloodBackend {
        pumps: Cell::new(0),
        fail_at: None,
    };
    let s = run_with_window_backend(
        &cfg(Mode::Window, 2, 20, InputSource::Live),
        &mut backend,
        &mut Vec::new(),
        false,
    )
    .expect("flood survived");
    assert_eq!(s.frames, 20);

    let mut backend = FloodBackend {
        pumps: Cell::new(0),
        fail_at: Some(5),
    };
    let res = run_with_window_backend(
        &cfg(Mode::Window, 1, 20, InputSource::Live),
        &mut backend,
        &mut Vec::new(),
        false,
    );
    assert!(matches!(res, Err(HostError::Window(_))));
}

#[test]
fn window_mode_is_rejected_by_the_non_window_session_runner() {
    let res = run_session(
        &cfg(Mode::Window, 1, 10, InputSource::Demo),
        &mut Cursor::new(Vec::new()),
        &mut Vec::new(),
    );
    assert_eq!(res.err(), Some(HostError::UnsupportedWindowPlatform));
}

struct BrokenPipe;

impl Write for BrokenPipe {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }
}

#[test]
fn broken_pipe_is_not_an_error() {
    let s = run_session(
        &cfg(Mode::Ascii, 1, 60, InputSource::Demo),
        &mut Cursor::new(Vec::new()),
        &mut BrokenPipe,
    )
    .expect("broken pipe tolerated");
    assert_eq!(s.frames, 60);
}

// ---------------------------------------------------------------------------
// Seeded fuzz campaign
// ---------------------------------------------------------------------------

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[test]
fn seeded_fuzz_scripts_and_cli_never_panic() {
    let mut rng = 0x5EED_2D2D_u64;
    let alphabet = b"LRUDJN:0123456789 ,x-\x1b";
    for case in 0..300u32 {
        let len = (splitmix(&mut rng) % 64) as usize;
        let text: String = (0..len)
            .map(|_| char::from(alphabet[(splitmix(&mut rng) % alphabet.len() as u64) as usize]))
            .collect();
        let _ = parse(&["--script", &text]);
        if let Ok(script) = parse_script(&text) {
            let stage = (case % 3 + 1) as u8;
            let mut s = Session::new(stage, splitmix(&mut rng)).expect("session");
            for f in 0..script.total_frames().min(60) {
                s.step_frame(script.buttons_at(f)).expect("fuzz frame");
                assert!(s.game().entity_count() <= MAX_ENTITIES);
            }
        }
        let junk: Vec<OsString> = (0..(splitmix(&mut rng) % 6))
            .map(|_| {
                let n = splitmix(&mut rng);
                OsString::from(match n % 5 {
                    0 => "--stage".to_string(),
                    1 => "--frames".to_string(),
                    2 => format!("{}", n >> 40),
                    3 => "--mode".to_string(),
                    _ => format!("--{:x}", n),
                })
            })
            .collect();
        let _ = parse_cli_args_os(junk);
    }
}
