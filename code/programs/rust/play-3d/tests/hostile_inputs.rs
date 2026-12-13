//! Hostile-input and CVE/CWE security verification suite for `play-3d` (`ITEM-23`).

#![forbid(unsafe_code)]

use game_flight_sim::{decode_black_box_from_bytes, MAX_BLACK_BOX_BYTES};
use paint_instructions::{
    PaintBase, PaintInstruction, PaintRect, PaintScene, PaintText, TextAlign,
};
use paint_vm_ascii::AsciiOptions;
use play_3d::{
    allocate_framebuffer, allocate_zbuffer, downsample_framebuffer_ascii,
    lower_hud_scene_for_ascii, parse_cli_args_os, parse_cli_args_os_for, parse_script_command,
    read_and_verify_wcis_stream_file, read_gfdr_file, read_line_bounded, run_shell_session,
    run_with_window_backend, window_event_to_raw_sample, write_locked_safe, BinaryKind,
    BoundedReadError, CliError, GameTitle, PresentationMode, RunMode, ShellConfig, ShellError,
    ShellHost, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS,
    MAX_LINE_DRAIN_BYTES,
};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Write};
use std::process::{Command, Stdio};
use window_cadence_input::{decode_stream_from_bytes, RefreshRate, MAX_STREAM_BYTES};
use window_core::{
    BrowserCanvasRenderTarget, LogicalSize, PhysicalSize, RenderTarget, Window, WindowAttributes,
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

struct InfiniteZeroReader {
    buf: [u8; 4096],
}

impl InfiniteZeroReader {
    fn new() -> Self {
        Self { buf: [b'A'; 4096] }
    }
}

impl Read for InfiniteZeroReader {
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

#[derive(Debug, Clone)]
struct StubWindow {
    id: WindowId,
    logical_size: LogicalSize,
    physical_size: PhysicalSize,
    redraw_count: Cell<u32>,
    title: RefCell<String>,
}

impl Window for StubWindow {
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
        self.redraw_count.set(self.redraw_count.get() + 1);
        Ok(())
    }
    fn set_title(&self, title: &str) -> Result<(), WindowError> {
        *self.title.borrow_mut() = title.to_string();
        Ok(())
    }
    fn set_visible(&self, _visible: bool) -> Result<(), WindowError> {
        Ok(())
    }
    fn render_target(&self) -> RenderTarget {
        RenderTarget::BrowserCanvas(BrowserCanvasRenderTarget {
            mount_target: window_core::MountTarget::BrowserBody,
            logical_size: self.logical_size,
            physical_size: self.physical_size,
            device_pixel_ratio: 1.0,
        })
    }
}

struct StubBackend;

impl WindowBackend for StubBackend {
    type Window = StubWindow;

    fn backend_name(&self) -> &'static str {
        "stub-backend"
    }

    fn create_window(&mut self, attributes: WindowAttributes) -> Result<Self::Window, WindowError> {
        Ok(StubWindow {
            id: WindowId(1),
            logical_size: attributes.initial_size,
            physical_size: attributes.initial_size.to_physical(1.0)?,
            redraw_count: Cell::new(0),
            title: RefCell::new(attributes.title),
        })
    }

    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        Ok(Vec::new())
    }
}

#[test]
fn non_unicode_argv_returns_typed_error_and_exit_code_2_across_binaries() {
    let bad = invalid_utf8_os_arg();
    let err = parse_cli_args_os([bad.clone()]).expect_err("non-UTF-8 arg must be rejected");
    assert_eq!(err, CliError::InvalidUtf8Argument);

    for bin in [
        env!("CARGO_BIN_EXE_play-3d"),
        env!("CARGO_BIN_EXE_play-labyrinth3d"),
        env!("CARGO_BIN_EXE_play-flight-sim"),
    ] {
        let output = Command::new(bin)
            .arg(&bad)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("spawn binary with non-UTF-8 arg");
        assert_eq!(
            output.status.code(),
            Some(2),
            "expected exit code 2 for {bin}, stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked at"));
    }
}

#[test]
fn broken_pipe_exits_cleanly_without_panic() {
    let mut broken = BrokenPipeWriter;
    write_locked_safe(&mut broken, "hello broken pipe\n").expect("BrokenPipe must be ignored");

    for bin in [
        env!("CARGO_BIN_EXE_play-labyrinth3d"),
        env!("CARGO_BIN_EXE_play-flight-sim"),
    ] {
        let mut child = Command::new(bin)
            .args(["--demo", "--frames", "12", "--mode", "ascii"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn binary");

        drop(child.stdout.take());
        let output = child.wait_with_output().expect("wait child");
        let stderr_str = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr_str.contains("panicked at"),
            "unexpected panic on broken pipe: {stderr_str}"
        );
        assert_eq!(output.status.code(), Some(0));
    }
}

#[test]
fn infinite_non_newline_flood_aborts_boundedly_without_hang_or_oom() {
    let mut reader = BufReader::new(InfiniteZeroReader::new());
    let err = read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
        .expect_err("continuous non-newline flood must fail fast");
    assert_eq!(err, BoundedReadError::StreamFlood);

    let bin = env!("CARGO_BIN_EXE_play-labyrinth3d");
    let mut child = Command::new(bin)
        .args(["--scripted", "--frames", "10"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn play-labyrinth3d");

    if let Some(mut stdin) = child.stdin.take() {
        let chunk = vec![b'X'; 65_536];
        for _ in 0..20 {
            if stdin.write_all(&chunk).is_err() {
                break;
            }
        }
    }

    let output = child.wait_with_output().expect("wait child");
    assert_eq!(output.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked at"));
}

#[test]
fn oversized_newline_terminated_line_returns_line_too_long_and_recovers() {
    let mut payload = vec![b'A'; MAX_INPUT_LINE_BYTES + 128];
    payload.push(b'\n');
    payload.extend_from_slice(b"QUIT\n");

    let mut reader = BufReader::new(Cursor::new(payload));
    let err = read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
        .expect_err("oversized line must fail");
    assert_eq!(err, BoundedReadError::LineTooLong);

    let next = read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
        .expect("next valid line")
        .expect("some line");
    assert_eq!(next, "QUIT");
}

#[test]
fn interactive_mode_caps_consecutive_invalid_retries_at_1024() {
    let mut bad_lines = Vec::new();
    for _ in 0..MAX_INVALID_ATTEMPTS {
        bad_lines.extend_from_slice(b"NOT_A_VALID_CMD\n");
    }

    let mut cfg = ShellConfig::default_for(BinaryKind::Labyrinth3d);
    cfg.frames = 100;
    cfg.width = 64;
    cfg.height = 64;
    cfg.run_mode = RunMode::Interactive;

    let mut reader = BufReader::new(Cursor::new(bad_lines));
    let mut writer = Vec::new();
    let err = run_shell_session(&cfg, &mut reader, &mut writer)
        .expect_err("1024 invalid lines must abort");
    assert_eq!(err, ShellError::TooManyInvalidAttempts);

    let mut recover_lines = Vec::new();
    for _ in 0..(MAX_INVALID_ATTEMPTS - 1) {
        recover_lines.extend_from_slice(b"BAD\n");
    }
    recover_lines.extend_from_slice(b"QUIT\n");
    let mut rec_reader = BufReader::new(Cursor::new(recover_lines));
    let mut rec_writer = Vec::new();
    let ok = run_shell_session(&cfg, &mut rec_reader, &mut rec_writer)
        .expect("valid QUIT before cap must recover");
    assert_eq!(ok.frames_rendered, 1);
}

#[test]
fn cli_rejects_hostile_flags_bounds_and_window_conflicts() {
    let bad_cases: Vec<Vec<&str>> = vec![
        vec!["--unknown"],
        vec!["positional"],
        vec!["--game"],
        vec!["--game", "tetris"],
        vec!["--seed", "-1"],
        vec!["--terrain-seed", "not_a_number"],
        vec!["--hz", "0"],
        vec!["--hz", "144"],
        vec!["--frames", "60001"],
        vec!["--width", "0"],
        vec!["--width", "1025"],
        vec!["--height", "0"],
        vec!["--height", "1025"],
        vec!["--renderer", "vulkan"],
        vec!["--scenario", "space"],
        vec!["--camera", "orbital"],
        vec!["--mode", "opengl"],
        vec!["--demo", "--scripted"],
        vec!["--demo", "--replay-stream", "foo.wcis"],
        vec!["--demo", "--replay-fdr", "foo.gfdr"],
        vec!["--record-stream", "a.wcis", "--replay-stream", "b.wcis"],
        vec!["--record-fdr", "a.gfdr", "--replay-fdr", "b.gfdr"],
        vec!["--replay-stream", "a.wcis", "--replay-fdr", "b.gfdr"],
        vec!["--game", "labyrinth", "--record-fdr", "a.gfdr"],
        vec!["--game", "labyrinth", "--replay-fdr", "a.gfdr"],
        vec!["--mode", "window", "--scripted"],
        vec!["--mode", "window", "--replay-stream", "nonexistent.wcis"],
        vec![
            "--mode",
            "window",
            "--game",
            "flight",
            "--replay-fdr",
            "nonexistent.gfdr",
        ],
        vec!["--record-stream", ""],
        vec!["--record-fdr", "bad\0path.gfdr"],
    ];

    for case in bad_cases {
        let os_args = case.iter().map(OsString::from);
        assert!(
            parse_cli_args_os(os_args).is_err(),
            "expected CLI error for {case:?}"
        );
    }

    assert_eq!(
        parse_cli_args_os_for(
            ["--mode", "window", "--scripted"]
                .into_iter()
                .map(OsString::from),
            BinaryKind::Labyrinth3d
        )
        .expect_err("window + scripted conflict"),
        CliError::ConflictingModes("--mode window cannot be combined with --scripted")
    );
    assert_eq!(
        parse_cli_args_os_for(
            ["--game", "flight"].into_iter().map(OsString::from),
            BinaryKind::Labyrinth3d
        )
        .expect_err("mismatched dedicated binary game"),
        CliError::ConflictingModes("--game does not match dedicated binary title")
    );
    assert_eq!(MAX_DEMO_FRAMES, 60_000);
}

#[test]
fn run_with_window_backend_guards_conflicting_run_modes() {
    let mut backend = StubBackend;
    for bad_run_mode in [RunMode::Scripted, RunMode::ReplayStream, RunMode::ReplayFdr] {
        let cfg = ShellConfig {
            mode: PresentationMode::Window,
            run_mode: bad_run_mode,
            ..ShellConfig::default()
        };
        let mut writer = Vec::new();
        let err = run_with_window_backend(&cfg, &mut backend, &mut writer)
            .expect_err("window backend must reject scripted/replay modes");
        assert_eq!(err, ShellError::UnsupportedWindowRunMode(bad_run_mode));
    }
}

#[test]
fn host_rejects_event_flood_non_finite_pointer_and_preserves_atomicity() {
    for title in [GameTitle::Labyrinth3d, GameTitle::FlightSim] {
        let cfg = ShellConfig {
            title,
            width: 64,
            height: 64,
            refresh_rate: RefreshRate::Hz60,
            ..ShellConfig::default()
        };

        let mut host = ShellHost::new(&cfg, None, None).expect("host");

        let flood = vec![
            WindowEvent::RedrawRequested {
                window_id: WindowId(1),
            };
            MAX_EVENTS_PER_FRAME + 1
        ];
        let err = host
            .step_with_window_events(&flood, 0, false, false)
            .expect_err("event flood rejected");
        assert_eq!(err, ShellError::TooManyEventsInFrame);

        for bad_coord in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e12] {
            let ev = [WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: bad_coord,
                y: 10.0,
            }];
            let err = host
                .step_with_window_events(&ev, 16_666_667, false, false)
                .expect_err("non-finite/huge pointer coordinate rejected");
            assert!(matches!(err, ShellError::CadenceInput(_)));
        }

        // Atomicity regression: CloseRequested + PointerMoved(NaN) must NOT
        // mutate quit_requested, scheduler, or normalizer before failing.
        let before_summary = host.summary(RunMode::Demo, PresentationMode::Headless, None, None);
        let mixed_hostile = [
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: f64::NAN,
                y: 0.0,
            },
        ];
        let err = host
            .step_with_window_events(&mixed_hostile, 16_666_667, false, false)
            .expect_err("mixed hostile batch must fail");
        assert!(matches!(err, ShellError::CadenceInput(_)));
        assert!(
            !host.quit_requested(),
            "quit_requested must stay false on failed step for {title}"
        );
        let after_summary = host.summary(RunMode::Demo, PresentationMode::Headless, None, None);
        assert_eq!(before_summary, after_summary);

        // Subsequent valid step at 0 ns must succeed because scheduler was NOT anchored.
        host.step_with_window_events(&[], 0, false, false)
            .expect("scheduler remains unanchored after atomic rollback");
    }
}

#[test]
fn malformed_and_oversized_wcis_and_gfdr_files_are_rejected() {
    let mut wcis_path = std::env::temp_dir();
    wcis_path.push(format!("play_3d_hostile_{}.wcis", std::process::id()));

    std::fs::write(&wcis_path, b"BADMAGIC1234567890").expect("write bad wcis");
    let err = read_and_verify_wcis_stream_file(&wcis_path).expect_err("bad magic rejected");
    assert!(matches!(err, ShellError::CadenceInput(_)));

    {
        let mut f = std::fs::File::create(&wcis_path).expect("create oversized wcis");
        let chunk = vec![0_u8; 65_536];
        let mut total = 0_usize;
        while total <= MAX_STREAM_BYTES {
            f.write_all(&chunk).expect("write wcis chunk");
            total += chunk.len();
        }
    }
    let err = read_and_verify_wcis_stream_file(&wcis_path).expect_err("oversized wcis rejected");
    let _ = std::fs::remove_file(&wcis_path);
    assert_eq!(err, ShellError::StreamTooLarge);

    let mut gfdr_path = std::env::temp_dir();
    gfdr_path.push(format!("play_3d_hostile_{}.gfdr", std::process::id()));

    std::fs::write(&gfdr_path, b"BADGFDR1234567890").expect("write bad gfdr");
    let err = read_gfdr_file(&gfdr_path).expect_err("bad gfdr rejected");
    assert!(matches!(err, ShellError::FlightSim(_)));

    {
        let mut f = std::fs::File::create(&gfdr_path).expect("create oversized gfdr");
        let chunk = vec![0_u8; 65_536];
        let mut total = 0_usize;
        while total <= MAX_BLACK_BOX_BYTES {
            f.write_all(&chunk).expect("write gfdr chunk");
            total += chunk.len();
        }
    }
    let err = read_gfdr_file(&gfdr_path).expect_err("oversized gfdr rejected");
    let _ = std::fs::remove_file(&gfdr_path);
    assert_eq!(err, ShellError::FdrTooLarge);
}

#[test]
fn framebuffer_and_ascii_bounds_never_panic() {
    assert!(allocate_framebuffer(0, 100).is_err());
    assert!(allocate_framebuffer(100, 0).is_err());
    assert!(allocate_framebuffer(1025, 100).is_err());
    assert!(allocate_framebuffer(u32::MAX, u32::MAX).is_err());
    assert!(allocate_zbuffer(0, 100).is_err());
    assert!(allocate_zbuffer(1025, 100).is_err());

    let fb = allocate_framebuffer(32, 32).expect("fb");
    assert!(downsample_framebuffer_ascii(&fb, 0, 10).is_err());
    assert!(downsample_framebuffer_ascii(&fb, 161, 10).is_err());

    let hostile_scene = PaintScene {
        width: f64::NAN,
        height: -10.0,
        background: "not-a-color".to_string(),
        instructions: vec![
            PaintInstruction::Rect(PaintRect::filled(f64::NAN, 0.0, 10.0, 10.0, "#ffffff")),
            PaintInstruction::Text(PaintText {
                base: PaintBase::default(),
                x: f64::INFINITY,
                y: 10.0,
                text: "BAD".to_string(),
                font_ref: None,
                font_size: 12.0,
                fill: Some("#ffffff".to_string()),
                text_align: Some(TextAlign::Left),
            }),
        ],
        id: None,
        metadata: None,
    };

    let lowered = lower_hud_scene_for_ascii(&hostile_scene);
    let rendered = play_3d::render_paint_scene_ascii(
        &lowered,
        AsciiOptions {
            scale_x: 4,
            scale_y: 8,
        },
    )
    .expect("hostile scene lowered safely");
    assert!(rendered.is_empty());
}

#[test]
fn seeded_500_case_hostile_fuzz_campaign() {
    let mut rng: u64 = 0x5EED_C0DE_CAFE_3D00;
    let mut next_u64 = || -> u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    for i in 0..500_u64 {
        let len = (next_u64() % 192) as usize;
        let mut raw = Vec::with_capacity(len);
        for _ in 0..len {
            raw.push((next_u64() & 0x7F) as u8);
        }
        let s = String::from_utf8_lossy(&raw).into_owned();

        let _ = parse_cli_args_os([OsString::from(&s)]);
        let _ = parse_script_command(&s);

        let mut cur = BufReader::new(Cursor::new(raw.clone()));
        let _ = read_line_bounded(&mut cur, 32, 64);

        let _ = decode_stream_from_bytes(&raw);
        let _ = decode_black_box_from_bytes(&raw);

        let x = f64::from_bits(next_u64());
        let y = f64::from_bits(next_u64());
        let ev = WindowEvent::PointerMoved {
            window_id: WindowId(1),
            x,
            y,
        };
        let _ = window_event_to_raw_sample(&ev, i * 1_000_000, 0);

        let scene = PaintScene {
            width: x,
            height: y,
            background: s.clone(),
            instructions: vec![PaintInstruction::Rect(PaintRect::filled(
                x, y, 10.0, 10.0, &s,
            ))],
            id: None,
            metadata: None,
        };
        let lowered = lower_hud_scene_for_ascii(&scene);
        let _ = play_3d::render_paint_scene_ascii(
            &lowered,
            AsciiOptions {
                scale_x: 4,
                scale_y: 8,
            },
        );
    }
}
