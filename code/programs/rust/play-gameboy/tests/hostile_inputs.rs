//! Hostile-input, atomicity, and 500-case fuzz verification suite for `play-gameboy`.

#![forbid(unsafe_code)]

use play_gameboy::{
    build_demo_rom, load_cartridge_from_gb_file, parse_cli_args_os, parse_pad_mask,
    parse_script_command, read_and_verify_wcis_stream_file, read_line_bounded,
    render_rgba_to_ascii, run_with_io, sanitize_hud_label, write_locked_safe, BoundedReadError,
    CliError, DemoRomKind, GbHostError, GbShellHost, HudMetadata, FRAME_RGBA_BYTES,
    MAX_EVENTS_PER_FRAME, MAX_GB_FILE_BYTES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES,
    MAX_WCIS_FILE_BYTES,
};
use sim_gameboy_apu_mbc::{
    compute_header_checksum, parse_cartridge_header, GameBoyCartridge, HEADER_CART_TYPE_ADDR,
    HEADER_CHECKSUM_ADDR, HEADER_ROM_SIZE_ADDR, MIN_ROM_BYTES,
};
use sim_gameboy_ppu::DmgPalettePreset;
use std::ffi::OsString;
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Write};
use std::process::{Command, Stdio};
use window_cadence_input::HARD_MAX_DELTA_NS;
use window_core::{LogicalSize, PhysicalSize, WindowEvent, WindowId};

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

struct InfiniteFloodReader {
    buf: [u8; 4096],
}

impl InfiniteFloodReader {
    fn new() -> Self {
        Self { buf: [b'A'; 4096] }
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

#[test]
fn non_unicode_argv_returns_exit_code_2_without_panic() {
    let bad = invalid_utf8_os_arg();
    let err = parse_cli_args_os([bad.clone()]).expect_err("non-UTF-8 arg must fail");
    assert_eq!(err, CliError::InvalidUtf8Argument);

    let mut r = Cursor::new(Vec::<u8>::new());
    let mut out = Vec::new();
    let mut err_buf = Vec::new();
    assert_eq!(
        run_with_io([bad.clone()], &mut r, &mut out, &mut err_buf),
        2
    );

    let bin = env!("CARGO_BIN_EXE_play-gameboy");
    let output = Command::new(bin)
        .arg(&bad)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn play-gameboy with non-UTF-8 arg");
    assert_eq!(output.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked at"));
}

#[test]
fn broken_pipe_exits_0_cleanly_without_panic() {
    let mut broken = BrokenPipeWriter;
    write_locked_safe(&mut broken, "hello broken pipe\n").expect("BrokenPipe ignored");

    let mut r = Cursor::new(Vec::<u8>::new());
    let mut err_buf = Vec::new();
    let code = run_with_io(
        ["--rom", "testcard", "--frames", "1"]
            .into_iter()
            .map(OsString::from),
        &mut r,
        &mut broken,
        &mut err_buf,
    );
    assert_eq!(code, 0);

    let bin = env!("CARGO_BIN_EXE_play-gameboy");
    let mut child = Command::new(bin)
        .args(["--rom", "testcard", "--frames", "2", "--audio-meter"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn play-gameboy");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait child");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked at"));
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn rejects_all_conflicting_flag_combinations_with_exit_2() {
    let conflict_cases: Vec<Vec<&str>> = vec![
        vec!["--rom", "testcard", "--gb", "game.gb"],
        vec!["--demo", "--rom", "testcard"],
        vec!["--demo", "--gb", "game.gb"],
        vec!["--record-stream", "a.wcis", "--replay-stream", "b.wcis"],
        vec!["--demo", "--scripted", "step"],
        vec!["--demo", "--record-stream", "a.wcis"],
        vec!["--demo", "--replay-stream", "b.wcis"],
        vec!["--demo", "--mode", "window"],
        vec!["--mode", "window", "--scripted", "step"],
        vec!["--mode", "window", "--record-stream", "a.wcis"],
        vec!["--mode", "window", "--replay-stream", "b.wcis"],
        vec!["--frames", "4", "--scripted", "step"],
        vec!["--frames", "4", "--replay-stream", "b.wcis"],
    ];

    for case in conflict_cases {
        let os_args: Vec<OsString> = case.iter().map(OsString::from).collect();
        let err = parse_cli_args_os(os_args.clone()).expect_err("conflict must fail");
        assert!(
            matches!(err, CliError::ConflictingModes(_)),
            "expected ConflictingModes for {case:?}, got {err:?}"
        );
        let mut r = Cursor::new(Vec::<u8>::new());
        let mut out = Vec::new();
        let mut err_buf = Vec::new();
        assert_eq!(run_with_io(os_args, &mut r, &mut out, &mut err_buf), 2);
    }
}

#[test]
fn rejects_hostile_cli_bounds_and_unknown_flags() {
    let bad_cases: Vec<Vec<&str>> = vec![
        vec!["--unknown"],
        vec!["positional"],
        vec!["--rom"],
        vec!["--rom", "tetris-dx"],
        vec!["--mode", "opengl"],
        vec!["--palette", "neon"],
        vec!["--frames", "0"],
        vec!["--frames", "1025"],
        vec!["--frames", "abc"],
        vec!["--sample-rate", "7999"],
        vec!["--sample-rate", "192001"],
        vec!["--width", "15"],
        vec!["--width", "161"],
        vec!["--height", "7"],
        vec!["--height", "65"],
        vec!["--gb", ""],
        vec!["--record-stream", ""],
        vec!["--replay-stream", ""],
    ];

    for case in bad_cases {
        let os_args = case.iter().map(OsString::from);
        assert!(
            parse_cli_args_os(os_args).is_err(),
            "expected CLI error for {case:?}"
        );
    }
}

#[test]
fn rejects_oversized_gb_rom_malformed_headers_and_oversized_wcis_streams() {
    // 1. Oversized .gb file (> 8 MiB)
    let mut gb_path = std::env::temp_dir();
    gb_path.push(format!("play_gb_oversized_{}.gb", std::process::id()));
    {
        let mut f = std::fs::File::create(&gb_path).expect("create oversized gb");
        let chunk = vec![0u8; 65_536];
        let mut total = 0usize;
        while total <= MAX_GB_FILE_BYTES {
            f.write_all(&chunk).expect("write chunk");
            total += chunk.len();
        }
    }
    let gb_err = load_cartridge_from_gb_file(&gb_path).expect_err("oversized .gb rejected");
    let _ = std::fs::remove_file(&gb_path);
    assert_eq!(gb_err, GbHostError::RomTooLarge);

    // 2. Truncated & malformed DMG headers
    let truncated = vec![0u8; 512];
    assert!(GameBoyCartridge::from_rom(&truncated).is_err());

    let mut bad_csum = vec![0u8; MIN_ROM_BYTES];
    bad_csum[HEADER_CART_TYPE_ADDR] = 0x00;
    bad_csum[HEADER_ROM_SIZE_ADDR] = 0x00;
    bad_csum[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&bad_csum)
        .expect("csum")
        .wrapping_add(1);
    assert!(GameBoyCartridge::from_rom(&bad_csum).is_err());

    let mut bad_type = vec![0u8; MIN_ROM_BYTES];
    bad_type[HEADER_CART_TYPE_ADDR] = 0xFE;
    bad_type[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&bad_type).expect("csum");
    assert!(GameBoyCartridge::from_rom(&bad_type).is_err());

    // 3. Malformed and oversized WCIS streams (> 4 MiB)
    let mut wcis_path = std::env::temp_dir();
    wcis_path.push(format!("play_gb_oversized_{}.wcis", std::process::id()));
    std::fs::write(&wcis_path, b"BADMAGIC1234").expect("write bad wcis");
    assert!(matches!(
        read_and_verify_wcis_stream_file(&wcis_path).expect_err("bad magic"),
        GbHostError::CadenceInput(_)
    ));

    {
        let mut f = std::fs::File::create(&wcis_path).expect("create oversized wcis");
        let chunk = vec![0u8; 65_536];
        let mut total = 0usize;
        while total <= MAX_WCIS_FILE_BYTES {
            f.write_all(&chunk).expect("write chunk");
            total += chunk.len();
        }
    }
    let wcis_err =
        read_and_verify_wcis_stream_file(&wcis_path).expect_err("oversized wcis rejected");
    let _ = std::fs::remove_file(&wcis_path);
    assert_eq!(wcis_err, GbHostError::StreamTooLarge);
}

#[test]
fn bounded_line_reader_blocks_stream_flood_and_recovers_after_long_line() {
    let mut flood = BufReader::new(InfiniteFloodReader::new());
    let err = read_line_bounded(&mut flood, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
        .expect_err("non-newline flood rejected");
    assert_eq!(err, BoundedReadError::StreamFlood);

    let mut payload = vec![b'Z'; MAX_INPUT_LINE_BYTES + 64];
    payload.push(b'\n');
    payload.extend_from_slice(b"step 1\n");
    let mut cur = BufReader::new(Cursor::new(payload));
    assert_eq!(
        read_line_bounded(&mut cur, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES).expect_err("long"),
        BoundedReadError::LineTooLong
    );
    assert_eq!(
        read_line_bounded(&mut cur, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
            .expect("next")
            .as_deref(),
        Some("step 1")
    );
}

#[test]
fn step_with_window_events_is_strictly_atomic_across_all_validation_failures() {
    let bytes = build_demo_rom(DemoRomKind::Testcard).expect("rom");
    let cart = GameBoyCartridge::from_rom(&bytes).expect("cart");
    let mut host = GbShellHost::new(
        "testcard",
        cart,
        44_100,
        DmgPalettePreset::DmgGreen,
        Some(1),
    )
    .expect("host");

    // 1. Batch > 256 events fails atomically
    let flood = vec![
        WindowEvent::RedrawRequested {
            window_id: WindowId(1),
        };
        MAX_EVENTS_PER_FRAME + 1
    ];
    assert_eq!(
        host.step_with_window_events(&flood, 0).expect_err("flood"),
        GbHostError::TooManyEventsInFrame
    );

    // 2. Mixed batch with CloseRequested + hostile PointerMoved(NaN / 1e10)
    for bad_coord in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e10, -1e10] {
        let batch = [
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: bad_coord,
                y: 0.0,
            },
        ];
        assert_eq!(
            host.step_with_window_events(&batch, 0)
                .expect_err("bad coord"),
            GbHostError::InvalidEventCoordinate
        );
        assert!(!host.close_requested());
        assert_eq!(host.bus().total_cycles(), 0);
    }

    // 3. Mixed batch with CloseRequested + out-of-range Resized (0, 16385, NaN)
    for (lw, lh, pw, ph, sf) in [
        (0.0, 144.0, 0, 144, 1.0),
        (160.0, 144.0, 16385, 144, 1.0),
        (f64::NAN, 144.0, 160, 144, 1.0),
        (160.0, 144.0, 160, 144, 0.0),
    ] {
        let batch = [
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::Resized {
                window_id: WindowId(1),
                logical_size: LogicalSize::new(lw, lh),
                physical_size: PhysicalSize::new(pw, ph),
                scale_factor: sf,
            },
        ];
        assert_eq!(
            host.step_with_window_events(&batch, 0)
                .expect_err("bad resize"),
            GbHostError::InvalidResizeDimensions
        );
        assert!(!host.close_requested());
        assert_eq!(host.bus().total_cycles(), 0);
    }

    // 4. First valid step succeeds at t=1_000_000_000 (proves scheduler was NOT anchored on errors!)
    host.step_with_window_events(&[], 1_000_000_000)
        .expect("first valid step");
    let cycles_after_1 = host.bus().total_cycles();
    assert!(cycles_after_1 > 0);
    assert_eq!(host.recorder().expect("rec").stream_recorder_len(), 1);

    // 5. dt_ns > HARD_MAX_DELTA_NS fails atomically (with CloseRequested in batch)
    let huge_dt_batch = [WindowEvent::CloseRequested {
        window_id: WindowId(1),
    }];
    let err = host
        .step_with_window_events(&huge_dt_batch, 1_000_000_000 + HARD_MAX_DELTA_NS + 1)
        .expect_err("huge dt_ns");
    assert!(matches!(err, GbHostError::FrameDeltaTooLarge { .. }));
    assert!(!host.close_requested());
    assert_eq!(host.bus().total_cycles(), cycles_after_1);

    // 6. Non-monotonic timestamp fails atomically
    assert!(matches!(
        host.step_with_window_events(&huge_dt_batch, 500)
            .expect_err("non-monotonic"),
        GbHostError::CadenceInput(_)
    ));
    assert!(!host.close_requested());
    assert_eq!(host.bus().total_cycles(), cycles_after_1);

    // 7. Full recorder capacity fails atomically without mutating close_requested or bus
    let err = host
        .step_with_window_events(&huge_dt_batch, 1_000_000_000 + 16_666_667)
        .expect_err("recorder full");
    assert_eq!(err, GbHostError::RecorderFull);
    assert!(!host.close_requested());
    assert_eq!(host.bus().total_cycles(), cycles_after_1);
}

#[test]
fn hud_label_sanitizes_ansi_escapes_and_control_bytes() {
    let dirty = "\x1b[31mevil\n\r|rom\x07";
    let clean = sanitize_hud_label(dirty, 32);
    assert!(!clean.contains('\x1b'));
    assert!(!clean.contains('\n'));
    assert!(!clean.contains('\r'));
    assert!(!clean.contains('|'));
    assert!(!clean.contains('\x07'));
}

#[test]
fn seeded_500_case_hostile_fuzz_campaign() {
    let mut rng: u64 = 0xDEAD_BEEF_CAFE_6001;
    let mut next_u64 = || -> u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    let rgba = vec![128u8; FRAME_RGBA_BYTES];
    let hud = HudMetadata {
        rom_label: "fuzz\x1b[0m",
        frame: 1,
        pc: 0x0150,
        vblank_count: 1,
        stat_count: 0,
        timer_count: 0,
        pad_mask: 0,
        frame_sha256: [0xAB; 32],
    };

    for _ in 0..500 {
        let len = (next_u64() % 96) as usize;
        let mut raw = Vec::with_capacity(len);
        for _ in 0..len {
            raw.push((next_u64() & 0x7F) as u8);
        }
        let s = String::from_utf8_lossy(&raw).into_owned();

        let _ = parse_cli_args_os([OsString::from(&s)]);
        let _ = parse_script_command(&s);
        let _ = parse_pad_mask(&s);
        let _ = sanitize_hud_label(&s, 24);
        let _ = parse_cartridge_header(&raw);

        let mut cur = BufReader::new(Cursor::new(raw));
        let _ = read_line_bounded(&mut cur, 32, 64);

        let cols = (next_u64() % 200) as u16;
        let rows = (next_u64() % 80) as u16;
        let _ = render_rgba_to_ascii(&rgba, cols, rows, &hud);
    }
}
