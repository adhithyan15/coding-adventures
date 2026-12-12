//! Hostile-input and CVE/CWE security verification suite for `play-arcade` (`#589`, `#429`).

#![forbid(unsafe_code)]

use paint_instructions::{PaintInstruction, PaintRect, PaintScene};
use play_arcade::{
    allocate_framebuffer, parse_cli_args_os, parse_css_hex_rgba, parse_script_command,
    rasterize_scene_into_framebuffer, read_and_verify_wcis_stream_file, read_line_bounded,
    run_arcade_session, write_locked_safe, ArcadeConfig, ArcadeError, ArcadeHost, ArcadeTitle,
    BoundedReadError, CliError, PresentationMode, RunMode, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME,
    MAX_INPUT_LINE_BYTES, MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES,
};
use std::ffi::OsString;
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Write};
use std::process::{Command, Stdio};
use window_cadence_input::{RefreshRate, MAX_STREAM_BYTES};
use window_core::{WindowEvent, WindowId};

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

#[test]
fn non_unicode_argv_returns_typed_error_and_exit_code_2() {
    let bad = invalid_utf8_os_arg();
    let err = parse_cli_args_os([bad.clone()]).expect_err("non-UTF-8 arg must be rejected");
    assert_eq!(err, CliError::InvalidUtf8Argument);

    let bin = env!("CARGO_BIN_EXE_play-arcade");
    let output = Command::new(bin)
        .arg(&bad)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn play-arcade with invalid UTF-8 arg");

    assert_eq!(
        output.status.code(),
        Some(2),
        "expected exit code 2 (not 101 panic), stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr_str.contains("panicked at"));
}

#[test]
fn broken_pipe_exits_cleanly_without_panic() {
    let mut broken = BrokenPipeWriter;
    write_locked_safe(&mut broken, "hello broken pipe\n").expect("BrokenPipe must be ignored");

    // Real process test: close stdout reader immediately before binary completes.
    let bin = env!("CARGO_BIN_EXE_play-arcade");
    let mut child = Command::new(bin)
        .args([
            "--game", "pong", "--demo", "--frames", "20", "--mode", "ascii",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn play-arcade");

    // Drop the stdout pipe immediately to induce BrokenPipe on write.
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait child");
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr_str.contains("panicked at"),
        "unexpected panic on broken pipe: {stderr_str}"
    );
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn infinite_non_newline_flood_aborts_boundedly_without_hang_or_oom() {
    let mut reader = BufReader::new(InfiniteZeroReader::new());
    let err = read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
        .expect_err("continuous non-newline flood must fail fast");
    assert_eq!(err, BoundedReadError::StreamFlood);

    // Real process test with > 1.2 MiB non-newline stream into --scripted.
    let bin = env!("CARGO_BIN_EXE_play-arcade");
    let mut child = Command::new(bin)
        .args(["--game", "pong", "--scripted", "--frames", "10"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn play-arcade");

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
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr_str.contains("panicked at"));
}

#[test]
fn oversized_newline_terminated_line_returns_line_too_long_and_recovers_next_line() {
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

    let cfg = ArcadeConfig {
        title: ArcadeTitle::Pong,
        seed: 1,
        refresh_rate: RefreshRate::Hz60,
        frames: 100,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Interactive,
        record_stream: None,
        replay_stream: None,
    };

    let mut reader = BufReader::new(Cursor::new(bad_lines));
    let mut writer = Vec::new();
    let err = run_arcade_session(&cfg, &mut reader, &mut writer)
        .expect_err("1024 invalid lines must abort");
    assert_eq!(err, ArcadeError::TooManyInvalidAttempts);

    // 1023 invalid lines followed by QUIT must succeed.
    let mut recover_lines = Vec::new();
    for _ in 0..(MAX_INVALID_ATTEMPTS - 1) {
        recover_lines.extend_from_slice(b"BAD\n");
    }
    recover_lines.extend_from_slice(b"QUIT\n");
    let mut rec_reader = BufReader::new(Cursor::new(recover_lines));
    let mut rec_writer = Vec::new();
    let ok = run_arcade_session(&cfg, &mut rec_reader, &mut rec_writer)
        .expect("valid QUIT before cap must recover");
    assert_eq!(ok.frames_rendered, 1);
}

#[test]
fn cli_rejects_hostile_flags_bounds_and_conflicts() {
    let bad_cases: Vec<Vec<&str>> = vec![
        vec!["--unknown"],
        vec!["positional"],
        vec!["--game"],
        vec!["--game", "tetris"],
        vec!["--seed", "-1"],
        vec!["--seed", "99999999999999999999999"],
        vec!["--hz", "0"],
        vec!["--hz", "144"],
        vec!["--frames", "60001"],
        vec!["--frames", "4294967295"],
        vec!["--mode", "vulkan"],
        vec!["--demo", "--scripted"],
        vec!["--demo", "--replay-stream", "foo.wcis"],
        vec!["--record-stream", "a.wcis", "--replay-stream", "b.wcis"],
        vec!["--mode", "window", "--scripted"],
        vec!["--mode", "window", "--replay-stream", "nonexistent.wcis"],
        vec!["--record-stream", ""],
    ];

    for case in bad_cases {
        let os_args = case.iter().map(OsString::from);
        assert!(
            parse_cli_args_os(os_args).is_err(),
            "expected CLI error for {case:?}"
        );
    }

    assert_eq!(MAX_DEMO_FRAMES, 60_000);
}

#[test]
fn host_rejects_event_flood_and_non_finite_pointer_coordinates() {
    let mut host = ArcadeHost::new(ArcadeTitle::Pong, 1, RefreshRate::Hz60, None).expect("host");

    let flood = vec![
        WindowEvent::RedrawRequested {
            window_id: WindowId(1)
        };
        MAX_EVENTS_PER_FRAME + 1
    ];
    let err = host
        .step_with_window_events(&flood, 0, false, false)
        .expect_err("event flood rejected");
    assert_eq!(err, ArcadeError::TooManyEventsInFrame);

    for bad_coord in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e12] {
        let ev = [WindowEvent::PointerMoved {
            window_id: WindowId(1),
            x: bad_coord,
            y: 10.0,
        }];
        let err = host
            .step_with_window_events(&ev, 16_666_667, false, false)
            .expect_err("non-finite/huge pointer coordinate rejected");
        assert!(matches!(err, ArcadeError::CadenceInput(_)));
    }

    // Atomicity regression (#647): CloseRequested + PointerMoved(NaN) must NOT
    // mutate quit_requested, scheduler, or normalizer before failing.
    let before_summary = host.summary(RunMode::Demo, PresentationMode::Headless, None);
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
    assert!(matches!(err, ArcadeError::CadenceInput(_)));
    assert!(
        !host.quit_requested(),
        "quit_requested must stay false on failed step"
    );
    let after_summary = host.summary(RunMode::Demo, PresentationMode::Headless, None);
    assert_eq!(before_summary, after_summary);

    // Subsequent valid step at 0 ns must still succeed because scheduler was NOT anchored!
    host.step_with_window_events(&[], 0, false, false)
        .expect("scheduler remains unanchored after atomic rollback");
}

#[test]
fn malformed_and_oversized_wcis_streams_are_rejected() {
    let mut p = std::env::temp_dir();
    p.push(format!("play_arcade_hostile_{}.wcis", std::process::id()));

    // Truncated / bad magic WCIS stream
    std::fs::write(&p, b"BADMAGIC1234567890").expect("write bad wcis");
    let err = read_and_verify_wcis_stream_file(&p).expect_err("bad magic rejected");
    assert!(matches!(err, ArcadeError::CadenceInput(_)));

    // Oversized stream file (> MAX_STREAM_BYTES) rejected before full allocation
    {
        let mut f = std::fs::File::create(&p).expect("create oversized");
        let chunk = vec![0u8; 65_536];
        let mut total = 0usize;
        while total <= MAX_STREAM_BYTES {
            f.write_all(&chunk).expect("write chunk");
            total += chunk.len();
        }
    }
    let err = read_and_verify_wcis_stream_file(&p).expect_err("oversized stream rejected");
    let _ = std::fs::remove_file(&p);
    assert_eq!(err, ArcadeError::StreamTooLarge);
}

#[test]
fn framebuffer_bounds_and_degenerate_geometry_never_panic() {
    assert!(allocate_framebuffer(0, 100).is_err());
    assert!(allocate_framebuffer(100, 0).is_err());
    assert!(allocate_framebuffer(4097, 100).is_err());
    assert!(allocate_framebuffer(u32::MAX, u32::MAX).is_err());

    let mut fb = allocate_framebuffer(32, 32).expect("fb");
    let hostile_scene = PaintScene {
        width: f64::NAN,
        height: -10.0,
        background: "not-a-color".to_string(),
        instructions: vec![
            PaintInstruction::Rect(PaintRect::filled(f64::NAN, 0.0, 10.0, 10.0, "#ffffff")),
            PaintInstruction::Rect(PaintRect::filled(-1e9, -1e9, 1e12, 1e12, "#123")),
            PaintInstruction::Rect(PaintRect::filled(5.0, 5.0, -4.0, 0.0, "#zzzzzz")),
        ],
        id: None,
        metadata: None,
    };

    let digest = rasterize_scene_into_framebuffer(&hostile_scene, &mut fb).expect("no panic");
    assert_ne!(digest, 0);
}

#[test]
fn seeded_500_case_hostile_fuzz_campaign() {
    let mut rng: u64 = 0x5EED_C0DE_CAFE_BEEF;
    let mut next_u64 = || -> u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    let mut fb = allocate_framebuffer(64, 64).expect("fb");

    for _ in 0..500 {
        let len = (next_u64() % 96) as usize;
        let mut raw = Vec::with_capacity(len);
        for _ in 0..len {
            raw.push((next_u64() & 0x7F) as u8);
        }
        let s = String::from_utf8_lossy(&raw).into_owned();

        // Fuzz CLI parser
        let _ = parse_cli_args_os([OsString::from(&s)]);
        // Fuzz script command parser
        let _ = parse_script_command(&s);
        // Fuzz CSS color parser
        let _ = parse_css_hex_rgba(&s, [0, 0, 0, 255]);
        // Fuzz bounded line reader
        let mut cur = BufReader::new(Cursor::new(raw));
        let _ = read_line_bounded(&mut cur, 32, 64);

        // Fuzz geometry rasterizer
        let x = f64::from_bits(next_u64());
        let y = f64::from_bits(next_u64());
        let w = f64::from_bits(next_u64());
        let h = f64::from_bits(next_u64());
        let scene = PaintScene {
            width: 64.0,
            height: 64.0,
            background: s.clone(),
            instructions: vec![PaintInstruction::Rect(PaintRect::filled(x, y, w, h, &s))],
            id: None,
            metadata: None,
        };
        let _ = rasterize_scene_into_framebuffer(&scene, &mut fb);
    }
}
