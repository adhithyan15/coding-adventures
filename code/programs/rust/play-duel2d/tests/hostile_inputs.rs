//! Hostile-input and CWE security verification suite for `play-duel2d` (`ITEM-37`).
//!
//! Covers:
//! - `CWE-20` / `CWE-117` / `CWE-176`: malformed CLI flags, non-UTF-8 `argv`, control-char
//!   sanitization in diagnostics, `BrokenPipe` handling.
//! - `CWE-22` / `CWE-345`: tampered `GAP1` asset pack, `CWE-22` path traversal rejection,
//!   tampered `GRB1` `SyncChecksum`, tampered `GRL1` `RenderList` wire bytes, tampered `D2D1` state.
//! - `CWE-190`: extreme `--frames`, `--latency`, `--seed`, script repeat overflow.
//! - `CWE-400` / `CWE-835`: bounded entities (`MAX_ENTITIES = 64`), bounded rollback window,
//!   `>1 MiB` stdin flood, consecutive invalid-line cap, and `MAX_EVENTS_PER_FRAME = 256`.

#![forbid(unsafe_code)]

use game_asset_pack::{decode as decode_pack, validate_asset_path, AssetError, AssetPack};
use game_render_list::{
    decode as decode_grl, encode as encode_grl, RenderError as GrlError, RenderList,
};
use game_rollback_net::{
    InputFrame, RollbackConfig, RollbackError, RollbackSession, RollbackSim, SyncChecksum,
    AXIS_COUNT,
};
use play_duel2d::{
    parse_cli_args_os, parse_script, read_line_bounded, run_session, run_with_window_backend,
    write_locked_safe, CliAction, CliError, Config, DuelSimError, DuelWorld, HostError,
    InputSource, Mode, ScriptError, VerifiedAssets, DEFAULT_SEED, MAX_ARGS, MAX_ARG_BYTES,
    MAX_ENTITIES, MAX_EVENTS_PER_FRAME, MAX_FRAMES, MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS,
    MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS, MAX_SCRIPT_BYTES, MAX_SCRIPT_STEPS,
    MAX_SIM_LATENCY, MAX_SIM_STATE_BYTES, MAX_STEP_FRAMES,
};
use std::ffi::OsString;
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Write};
use std::process::{Command, Stdio};
use window_core::{
    LogicalSize, PhysicalSize, RenderTarget, Win32RenderTarget, Window, WindowAttributes,
    WindowBackend, WindowError, WindowEvent, WindowId,
};

#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;

fn invalid_utf8_os_arg() -> OsString {
    #[cfg(windows)]
    {
        OsString::from_wide(&[0x002D, 0x002D, 0xD800])
    }
    #[cfg(unix)]
    {
        OsString::from_vec(vec![b'-', b'-', 0xff])
    }
}

fn parse(args: &[&str]) -> Result<CliAction, CliError> {
    parse_cli_args_os(args.iter().map(OsString::from))
}

struct InfiniteFloodReader {
    buf: [u8; 4096],
}

impl InfiniteFloodReader {
    fn new() -> Self {
        Self { buf: [b'R'; 4096] }
    }
}

impl Read for InfiniteFloodReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = out.len().min(self.buf.len());
        out[..n].copy_from_slice(&self.buf[..n]);
        Ok(n)
    }
}

struct BrokenPipeWriter;

impl Write for BrokenPipeWriter {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(ErrorKind::BrokenPipe, "pipe closed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(ErrorKind::BrokenPipe, "pipe closed"))
    }
}

// ---------------------------------------------------------------------------
// CWE-20 / CWE-117 / CWE-176: CLI hardening, control chars, non-UTF-8, BrokenPipe
// ---------------------------------------------------------------------------

#[test]
fn cwe20_cwe117_malformed_cli_and_control_char_stripping() {
    for (args, expected_prefix) in [
        (vec!["--mode", "vulkan"], "InvalidMode"),
        (vec!["--stage", "0"], "InvalidStage"),
        (vec!["--stage", "4"], "InvalidStage"),
        (vec!["--stage", "-1"], "InvalidStage"),
        (vec!["--frames", "0"], "InvalidFrames"),
        (vec!["--frames", "216001"], "InvalidFrames"),
        (vec!["--frames", "abc"], "InvalidFrames"),
        (vec!["--latency", "9"], "InvalidLatency"),
        (vec!["--latency", "-1"], "InvalidLatency"),
        (vec!["--seed", "0x"], "InvalidSeed"),
        (vec!["--seed", "0xZZ"], "InvalidSeed"),
        (vec!["--ascii-every", "0"], "InvalidAsciiEvery"),
        (vec!["--ascii-every", "3601"], "InvalidAsciiEvery"),
        (vec!["--bogus"], "UnknownFlag"),
        (vec!["positional"], "UnknownFlag"),
        (vec!["--mode"], "MissingValue"),
        (vec!["--stage", "1", "--stage", "2"], "DuplicateFlag"),
        (vec!["--demo", "--script", "R:4"], "ConflictingInput"),
    ] {
        let err = parse(&args).expect_err("must reject invalid CLI");
        assert!(
            format!("{err:?}").starts_with(expected_prefix),
            "{args:?} -> {err:?}, expected {expected_prefix}"
        );
    }

    let err = parse(&["--mode", "\u{1b}[2J\u{7}pwned\n"]).expect_err("reject");
    let msg = err.to_string();
    assert!(!msg.chars().any(|c| c.is_control()), "{msg:?}");
}

#[test]
fn cwe176_non_utf8_argv_and_broken_pipe_safe() {
    let bad = invalid_utf8_os_arg();
    assert_eq!(
        parse_cli_args_os([bad.clone()]),
        Err(CliError::InvalidUtf8Argument)
    );

    let bin = env!("CARGO_BIN_EXE_play-duel2d");
    let out = Command::new(bin)
        .arg(&bad)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn");
    assert_eq!(out.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked at"));

    let mut broken = BrokenPipeWriter;
    write_locked_safe(&mut broken, "safe broken pipe\n").expect("ignore BrokenPipe");

    let mut child = Command::new(bin)
        .args([
            "--mode", "ascii", "--stage", "1", "--frames", "20", "--demo",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(0));
}

// ---------------------------------------------------------------------------
// CWE-22 / CWE-345: GAP1, GRB1, GRL1, and D2D1 tamper rejection
// ---------------------------------------------------------------------------

#[test]
fn cwe22_cwe345_tampered_gap1_grb1_grl1_and_d2d1_fail_closed() {
    // 1. GAP1 tamper & CWE-22 path traversal
    let assets = VerifiedAssets::build_and_verify().expect("assets");
    let mut bad_gap = assets.wire_bytes.clone();
    bad_gap[20] ^= 0xFF;
    let mut dest_pack = AssetPack::new(32, 32_768).expect("pack");
    assert_eq!(
        decode_pack(&bad_gap, &mut dest_pack),
        Err(AssetError::ChecksumMismatch)
    );
    for evil in [
        "../stages/01_foundry_deck.lvl",
        "stages/../secret",
        "/etc/passwd",
        "a\\b",
        "C:foo",
    ] {
        assert!(validate_asset_path(evil).is_err());
        assert!(assets.pack.get_by_path(evil).is_none());
    }

    // 2. GRB1 SyncChecksum tamper
    let pkt = SyncChecksum::new(10, 0x03, [0x42_u8; 32]).expect("sync");
    let mut wire_grb = pkt.encode_array().expect("encode");
    wire_grb[20] ^= 0x01;
    assert_eq!(
        SyncChecksum::decode(&wire_grb),
        Err(RollbackError::ChecksumMismatch)
    );
    assert_eq!(
        SyncChecksum::decode(&wire_grb[..40]),
        Err(RollbackError::TruncatedPacket)
    );

    // 3. GRL1 RenderList tamper
    let world = DuelWorld::new(&assets, 1, DEFAULT_SEED).expect("world");
    let mut list = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH).expect("list");
    let frame = world.emit_render_list(&mut list).expect("emit");
    let mut wire_grl = vec![0_u8; frame.wire_len()];
    let written = encode_grl(&frame, &mut wire_grl).expect("encode grl");
    let mut bad_grl = wire_grl[..written].to_vec();
    bad_grl[30] ^= 0xAA;
    let mut dst_list = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH).expect("dst");
    assert_eq!(
        decode_grl(&bad_grl, &mut dst_list),
        Err(GrlError::IntegrityCheckFailed)
    );

    // 4. D2D1 simulation state tamper
    let mut state_buf = [0_u8; MAX_SIM_STATE_BYTES];
    let slen = world.save_state(&mut state_buf).expect("save");
    let mut bad_state = state_buf[..slen].to_vec();
    bad_state[0] = b'X';
    let mut world2 = DuelWorld::new(&assets, 1, DEFAULT_SEED).expect("world2");
    assert!(matches!(
        world2.decode_state_from(&bad_state),
        Err(DuelSimError::CorruptState(_))
    ));
}

// ---------------------------------------------------------------------------
// CWE-190: numeric overflow & extreme boundary checks
// ---------------------------------------------------------------------------

#[test]
fn cwe190_extreme_numeric_bounds_rejected_cleanly() {
    for bad in ["4294967296", "999999999999999999999"] {
        assert!(matches!(
            parse(&["--frames", bad]),
            Err(CliError::InvalidFrames(_))
        ));
    }
    assert!(matches!(
        parse(&["--seed", "18446744073709551616"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert!(matches!(
        parse_script("R:4294967296"),
        Err(ScriptError::InvalidCount(_))
    ));
    let s = parse_script(&format!("R:{MAX_STEP_FRAMES}")).expect("max step");
    assert_eq!(s.buttons_at(u64::MAX), 0);

    let cfg = Config {
        mode: Mode::Headless,
        stage: 1,
        frames: MAX_FRAMES + 1,
        seed: u64::MAX,
        latency: 0,
        input: InputSource::Demo,
        verify_rollback: false,
        verify_assets: false,
        ascii_every: 30,
    };
    let mut r = Cursor::new(Vec::<u8>::new());
    let mut w = Vec::new();
    assert_eq!(
        run_session(&cfg, &mut r, &mut w),
        Err(HostError::FramesOutOfRange(MAX_FRAMES + 1))
    );

    let cfg_lat = Config {
        frames: 10,
        latency: MAX_SIM_LATENCY + 1,
        ..cfg
    };
    assert_eq!(
        run_session(&cfg_lat, &mut r, &mut w),
        Err(HostError::LatencyOutOfRange(MAX_SIM_LATENCY + 1))
    );
}

// ---------------------------------------------------------------------------
// CWE-400 / CWE-835: resource & loop caps
// ---------------------------------------------------------------------------

struct FloodWindow;
impl Window for FloodWindow {
    fn id(&self) -> WindowId {
        WindowId(1)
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
    fn set_title(&self, _title: &str) -> Result<(), WindowError> {
        Ok(())
    }
    fn request_redraw(&self) -> Result<(), WindowError> {
        Ok(())
    }
    fn set_visible(&self, _visible: bool) -> Result<(), WindowError> {
        Ok(())
    }
    fn render_target(&self) -> RenderTarget {
        RenderTarget::Win32(Win32RenderTarget { hwnd: 1 })
    }
}

struct FloodBackend;
impl WindowBackend for FloodBackend {
    type Window = FloodWindow;
    fn backend_name(&self) -> &'static str {
        "flood-mock"
    }
    fn create_window(&mut self, _attrs: WindowAttributes) -> Result<Self::Window, WindowError> {
        Ok(FloodWindow)
    }
    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        Ok(vec![
            WindowEvent::RedrawRequested {
                window_id: WindowId(1)
            };
            MAX_EVENTS_PER_FRAME + 200
        ])
    }
}

#[test]
fn cwe400_cwe835_caps_and_floods_enforced() {
    // 1. CLI & Script caps
    let too_many: Vec<OsString> = (0..=MAX_ARGS).map(|_| OsString::from("--demo")).collect();
    assert_eq!(parse_cli_args_os(too_many), Err(CliError::TooManyArguments));
    assert_eq!(
        parse_cli_args_os(vec![OsString::from("x".repeat(MAX_ARG_BYTES + 1))]),
        Err(CliError::ArgumentTooLong)
    );
    assert!(matches!(
        parse_script(&"N".repeat(MAX_SCRIPT_BYTES + 1)),
        Err(ScriptError::TooLong(_))
    ));
    assert_eq!(
        parse_script(&"R ".repeat(MAX_SCRIPT_STEPS + 1)),
        Err(ScriptError::TooManySteps)
    );

    // 2. Bounded entities (MAX_ENTITIES = 64) even under projectile spam
    let assets = VerifiedAssets::build_and_verify().expect("assets");
    let mut world = DuelWorld::new(&assets, 1, DEFAULT_SEED).expect("world");
    for t in 0..300_u64 {
        let mask = if t.is_multiple_of(2) {
            1 << play_duel2d::BTN_BOLT
        } else {
            0
        };
        let inp = InputFrame {
            buttons_mask: mask,
            axes: [0; AXIS_COUNT],
        };
        world.step_duel_tick(&[inp, inp]).expect("step");
        assert!(world.entity_count() <= MAX_ENTITIES);
    }

    // 3. Bounded rollback window rejects ancient/far-future ticks
    let rcfg = RollbackConfig::new(2, 16, 0, MAX_SIM_STATE_BYTES, 16).expect("rcfg");
    let mut sess = RollbackSession::new(rcfg).expect("sess");
    for _ in 0..25 {
        sess.step_with_sim(&mut world).expect("step");
    }
    assert_eq!(
        sess.receive_remote_input(1, 0, InputFrame::neutral()),
        Err(RollbackError::FrameTooOld)
    );
    assert_eq!(
        sess.receive_remote_input(1, 1000, InputFrame::neutral()),
        Err(RollbackError::FrameTooFarAhead)
    );

    // 4. >1 MiB stdin flood aborted cleanly
    let mut flood = BufReader::new(InfiniteFloodReader::new());
    assert_eq!(
        read_line_bounded(&mut flood, MAX_INPUT_LINE_BYTES),
        Err(HostError::InputFlood)
    );

    // 5. Consecutive invalid-line cap enforced
    let bad_lines = "BAD_TOKEN\n".repeat((MAX_INVALID_ATTEMPTS as usize) + 2);
    let mut bad_reader = Cursor::new(bad_lines.into_bytes());
    let mut w = Vec::new();
    let cfg_ascii = Config {
        mode: Mode::Ascii,
        stage: 1,
        frames: 100,
        seed: DEFAULT_SEED,
        latency: 0,
        input: InputSource::Live,
        verify_rollback: false,
        verify_assets: false,
        ascii_every: 30,
    };
    assert_eq!(
        run_session(&cfg_ascii, &mut bad_reader, &mut w),
        Err(HostError::TooManyInvalidLines)
    );

    // 6. Window event flood bounded by MAX_EVENTS_PER_FRAME = 256 without panic/OOM
    let cfg_win = Config {
        mode: Mode::Window,
        frames: 5,
        ..cfg_ascii
    };
    let mut fb = FloodBackend;
    let sum = run_with_window_backend(&cfg_win, &mut fb, &mut w, false).expect("bounded");
    assert_eq!(sum.frames, 5);
}
