//! Hostile-input, atomicity, and 500-case fuzz verification suite for `play-gba`.

#![forbid(unsafe_code)]

use play_gba::{
    build_demo_rom, compute_gba_header_checksum, load_cartridge_from_gba_file, parse_cli_args_os,
    parse_gba_header, parse_pad_mask, parse_script_command, read_and_verify_wcis_stream_file,
    read_line_bounded, render_rgba_to_ascii, run_gba_session, run_with_io, sanitize_hud_label,
    write_locked_safe, BoundedReadError, CliError, DemoRomKind, GbaBusError, GbaCartridge,
    GbaCliConfig, GbaHostError, GbaShellHost, HudMetadata, PresentationMode, RomSource, RunMode,
    GBA_FRAME_RGBA_BYTES, HEADER_CHECKSUM_ADDR, HEADER_FIXED_UNIT_ADDR, MAX_EVENTS_PER_FRAME,
    MAX_GBA_FILE_BYTES, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES, MAX_SCRIPT_BYTES,
    MAX_WCIS_FILE_BYTES, MIN_GBA_ROM_BYTES,
};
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

    let bin = env!("CARGO_BIN_EXE_play-gba");
    let output = Command::new(bin)
        .arg(&bad)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn play-gba with non-UTF-8 arg");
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
        ["--rom", "mode3-bars", "--frames", "1"]
            .into_iter()
            .map(OsString::from),
        &mut r,
        &mut broken,
        &mut err_buf,
    );
    assert_eq!(code, 0);

    let bin = env!("CARGO_BIN_EXE_play-gba");
    let mut child = Command::new(bin)
        .args(["--rom", "mode3-bars", "--frames", "2", "--audio-meter"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn play-gba");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait child");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked at"));
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn rejects_all_conflicting_flag_combinations_with_exit_2() {
    let conflict_cases: Vec<Vec<&str>> = vec![
        vec!["--rom", "mode3-bars", "--gba", "game.gba"],
        vec!["--demo", "--rom", "mode3-bars"],
        vec!["--demo", "--gba", "game.gba"],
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
    let huge_script = "a".repeat(MAX_SCRIPT_BYTES + 1);
    let bad_cases: Vec<Vec<&str>> = vec![
        vec!["--unknown"],
        vec!["positional"],
        vec!["--rom"],
        vec!["--rom", "pokemon-emerald"],
        vec!["--mode", "vulkan"],
        vec!["--frames", "0"],
        vec!["--frames", "1025"],
        vec!["--frames", "abc"],
        vec!["--sample-rate", "7999"],
        vec!["--sample-rate", "192001"],
        vec!["--width", "15"],
        vec!["--width", "161"],
        vec!["--height", "7"],
        vec!["--height", "65"],
        vec!["--gba", ""],
        vec!["--record-stream", ""],
        vec!["--replay-stream", ""],
        vec!["--scripted", huge_script.as_str()],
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
fn rejects_oversized_gba_rom_malformed_headers_and_oversized_wcis_streams() {
    // 1. Oversized .gba file (> 32 MiB)
    let mut gba_path = std::env::temp_dir();
    gba_path.push(format!("play_gba_oversized_{}.gba", std::process::id()));
    {
        let mut f = std::fs::File::create(&gba_path).expect("create oversized gba");
        let chunk = vec![0u8; 1024 * 1024];
        let mut total = 0usize;
        while total <= MAX_GBA_FILE_BYTES {
            f.write_all(&chunk).expect("write chunk");
            total += chunk.len();
        }
    }
    let gba_err = load_cartridge_from_gba_file(&gba_path).expect_err("oversized .gba rejected");
    let _ = std::fs::remove_file(&gba_path);
    assert_eq!(gba_err, GbaHostError::RomTooLarge);

    // 2. Truncated & malformed GBA headers
    let truncated = vec![0u8; MIN_GBA_ROM_BYTES - 1];
    assert!(matches!(
        GbaCartridge::from_rom(&truncated).expect_err("truncated"),
        GbaBusError::RomTooSmall { .. }
    ));

    let mut bad_csum = vec![0u8; MIN_GBA_ROM_BYTES];
    bad_csum[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes());
    bad_csum[HEADER_FIXED_UNIT_ADDR] = 0x96;
    bad_csum[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&bad_csum)
        .expect("csum")
        .wrapping_add(1);
    assert!(matches!(
        GbaCartridge::from_rom(&bad_csum).expect_err("bad checksum"),
        GbaBusError::InvalidHeaderChecksum { .. }
    ));

    let mut bad_unit = vec![0u8; MIN_GBA_ROM_BYTES];
    bad_unit[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes());
    bad_unit[HEADER_FIXED_UNIT_ADDR] = 0x00;
    bad_unit[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&bad_unit).expect("csum");
    assert!(matches!(
        GbaCartridge::from_rom(&bad_unit).expect_err("bad fixed byte"),
        GbaBusError::InvalidFixedUnit { .. }
    ));

    let mut bad_entry = vec![0u8; MIN_GBA_ROM_BYTES];
    bad_entry[HEADER_FIXED_UNIT_ADDR] = 0x96;
    bad_entry[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&bad_entry).expect("csum");
    assert!(matches!(
        GbaCartridge::from_rom(&bad_entry).expect_err("zero entry"),
        GbaBusError::InvalidEntryPoint { .. }
    ));

    // 3. Malformed and oversized WCIS streams (> 4 MiB)
    let mut wcis_path = std::env::temp_dir();
    wcis_path.push(format!("play_gba_oversized_{}.wcis", std::process::id()));
    std::fs::write(&wcis_path, b"BADMAGIC1234").expect("write bad wcis");
    assert!(matches!(
        read_and_verify_wcis_stream_file(&wcis_path).expect_err("bad magic"),
        GbaHostError::CadenceInput(_)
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
    assert_eq!(wcis_err, GbaHostError::StreamTooLarge);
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

    // Invalid UTF-8 line rejected
    let bad_utf8 = vec![0xFF, 0xFE, b'\n'];
    let mut bad_cur = BufReader::new(Cursor::new(bad_utf8));
    assert_eq!(
        read_line_bounded(&mut bad_cur, MAX_INPUT_LINE_BYTES, MAX_LINE_DRAIN_BYTES)
            .expect_err("invalid utf8"),
        BoundedReadError::InvalidUtf8
    );
}

#[test]
fn scripted_frame_cap_and_undefined_opcode_fail_cleanly() {
    let cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::Mode3Bars),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        scripted: Some("step 600; step 600".to_string()),
        ..GbaCliConfig::default()
    };
    let mut r = Cursor::new(Vec::<u8>::new());
    let mut w = Vec::new();
    let err = run_gba_session(&cfg, &mut r, &mut w).expect_err("step cap exceeded");
    assert_eq!(err, GbaHostError::FramesOutOfRange(1200));

    // Undefined ARM opcode (0xF000_0000) fails cleanly with GbaBusError::Cpu without panic
    let mut undef_rom = vec![0u8; MIN_GBA_ROM_BYTES];
    undef_rom[0..4].copy_from_slice(&0xF000_0000u32.to_le_bytes());
    undef_rom[HEADER_FIXED_UNIT_ADDR] = 0x96;
    undef_rom[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&undef_rom).expect("csum");
    let cart = GbaCartridge::from_rom(&undef_rom).expect("cart");
    let mut host = GbaShellHost::new("undef", cart, 32_768, None).expect("host");
    let undef_err = host
        .step_gba_frame_with_keys(0)
        .expect_err("undefined opcode");
    assert!(matches!(undef_err, GbaHostError::Bus(GbaBusError::Cpu(_))));

    // Unsupported Thumb SWI reports exact Thumb instruction PC (pc - 2)
    let mut thumb_swi_rom = vec![0u8; MIN_GBA_ROM_BYTES + 16];
    thumb_swi_rom[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes()); // B 0x0800_00C0
    thumb_swi_rom[HEADER_FIXED_UNIT_ADDR] = 0x96;
    thumb_swi_rom[HEADER_CHECKSUM_ADDR] =
        compute_gba_header_checksum(&thumb_swi_rom).expect("csum");
    thumb_swi_rom[0xC0..0xC4].copy_from_slice(&0xE28F_0001u32.to_le_bytes()); // ADD R0, PC, #1
    thumb_swi_rom[0xC4..0xC8].copy_from_slice(&0xE12F_FF10u32.to_le_bytes()); // BX R0
    thumb_swi_rom[0xC8..0xCA].copy_from_slice(&0xDF99u16.to_le_bytes()); // SWI 0x99
    let ts_cart = GbaCartridge::from_rom(&thumb_swi_rom).expect("thumb swi cart");
    let mut ts_host = GbaShellHost::new("thumb-swi", ts_cart, 32_768, None).expect("host");
    let ts_err = ts_host
        .step_gba_frame_with_keys(0)
        .expect_err("unsupported thumb swi");
    assert_eq!(
        ts_err,
        GbaHostError::Bus(GbaBusError::Cpu(
            arm7tdmi_simulator::Arm7TdmiError::UnsupportedException {
                immediate: 0x99,
                pc: 0x0800_00C8,
            }
        ))
    );
}

#[test]
fn cwe835_swi_cpufastset_and_immediate_dma_amplification_are_cycle_bounded() {
    // 1. Adversarial SWI 0x0C (CpuFastSet) loop with max 0x10000 words
    let mut swi_rom = vec![0u8; MIN_GBA_ROM_BYTES + 32];
    swi_rom[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes()); // B 0x0800_00C0
    swi_rom[HEADER_FIXED_UNIT_ADDR] = 0x96;
    swi_rom[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&swi_rom).expect("csum");
    let swi_code: [u32; 5] = [
        0xE3A0_0302, // MOV R0, #0x0800_0000
        0xE3A0_1402, // MOV R1, #0x0200_0000
        0xE3A0_2801, // MOV R2, #0x10000
        0xEF00_000C, // SWI 0x0C (CpuFastSet)
        0xEAFF_FFFD, // B 0x0800_00CC
    ];
    for (idx, word) in swi_code.iter().enumerate() {
        let off = 0xC0 + idx * 4;
        swi_rom[off..off + 4].copy_from_slice(&word.to_le_bytes());
    }
    let cart_a = GbaCartridge::from_rom(&swi_rom).expect("swi cart");
    let mut host_a = GbaShellHost::new("swi-dos", cart_a, 32_768, None).expect("host a");
    host_a.step_gba_frame_with_keys(0).expect("bounded swi");
    let sum_a = host_a
        .summary(
            RunMode::Run,
            PresentationMode::Headless,
            80,
            24,
            false,
            None,
        )
        .expect("sum a");
    assert_eq!(sum_a.master_cycles, 280_896);
    assert!(
        sum_a.dma_bytes <= 600_000,
        "SWI 0x0C loop amplified to {} bytes in one frame",
        sum_a.dma_bytes
    );

    // 2. Adversarial STRB immediate DMA3 loop via 0x0400_00DF
    let mut dma_rom = vec![0u8; MIN_GBA_ROM_BYTES + 64];
    dma_rom[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes()); // B 0x0800_00C0
    dma_rom[HEADER_FIXED_UNIT_ADDR] = 0x96;
    dma_rom[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&dma_rom).expect("csum");
    let dma_code: [u32; 11] = [
        0xE3A0_0301, // MOV R0, #0x0400_0000
        0xE280_00DC, // ADD R0, R0, #0xDC -> 0x0400_00DC
        0xE3A0_1302, // MOV R1, #0x0800_0000
        0xE500_1008, // STR R1, [R0, #-8] -> DMA3SAD
        0xE3A0_2402, // MOV R2, #0x0200_0000
        0xE500_2004, // STR R2, [R0, #-4] -> DMA3DAD
        0xE3A0_3901, // MOV R3, #0x4000
        0xE1C0_30B0, // STRH R3, [R0, #0] -> DMA3CNT_L = 0x4000
        0xE3A0_4084, // MOV R4, #0x84
        0xE5C0_4003, // STRB R4, [R0, #3] -> 0x0400_00DF (Enable | 32-bit | Immediate)
        0xEAFF_FFFD, // B 0x0800_00E4
    ];
    for (idx, word) in dma_code.iter().enumerate() {
        let off = 0xC0 + idx * 4;
        dma_rom[off..off + 4].copy_from_slice(&word.to_le_bytes());
    }
    let cart_b = GbaCartridge::from_rom(&dma_rom).expect("dma cart");
    let mut host_b = GbaShellHost::new("dma-dos", cart_b, 32_768, None).expect("host b");
    host_b.step_gba_frame_with_keys(0).expect("bounded dma");
    let sum_b = host_b
        .summary(
            RunMode::Run,
            PresentationMode::Headless,
            80,
            24,
            false,
            None,
        )
        .expect("sum b");
    assert_eq!(sum_b.master_cycles, 280_896);
    assert!(
        sum_b.dma_bytes >= 65_536 && sum_b.dma_bytes <= 600_000,
        "STRB immediate DMA3 must run and remain bounded, got {} bytes",
        sum_b.dma_bytes
    );
}

#[test]
fn step_with_window_events_is_strictly_atomic_across_all_validation_failures() {
    let bytes = build_demo_rom(DemoRomKind::Mode3Bars).expect("rom");
    let cart = GbaCartridge::from_rom(&bytes).expect("cart");
    let mut host = GbaShellHost::new("mode3-bars", cart, 32_768, Some(1)).expect("host");

    // 1. Batch > 256 events fails atomically
    let flood = vec![
        WindowEvent::RedrawRequested {
            window_id: WindowId(1),
        };
        MAX_EVENTS_PER_FRAME + 1
    ];
    assert_eq!(
        host.step_with_window_events(&flood, 0).expect_err("flood"),
        GbaHostError::TooManyEventsInFrame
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
            GbaHostError::InvalidEventCoordinate
        );
        assert!(!host.close_requested());
        assert_eq!(host.bus().mem.total_cycles(), 0);
    }

    // 3. Mixed batch with CloseRequested + out-of-range Resized (0, 16385, NaN)
    for (lw, lh, pw, ph, sf) in [
        (0.0, 160.0, 0, 160, 1.0),
        (240.0, 160.0, 16385, 160, 1.0),
        (f64::NAN, 160.0, 240, 160, 1.0),
        (240.0, 160.0, 240, 160, 0.0),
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
            GbaHostError::InvalidResizeDimensions
        );
        assert!(!host.close_requested());
        assert_eq!(host.bus().mem.total_cycles(), 0);
    }

    // 4. First valid step succeeds at t=1_000_000_000 (proves scheduler was NOT anchored on errors!)
    host.step_with_window_events(&[], 1_000_000_000)
        .expect("first valid step");
    let cycles_after_1 = host.bus().mem.total_cycles();
    assert!(cycles_after_1 > 0);
    assert_eq!(host.recorder().expect("rec").stream_recorder_len(), 1);

    // 5. dt_ns > HARD_MAX_DELTA_NS fails atomically (with CloseRequested in batch)
    let huge_dt_batch = [WindowEvent::CloseRequested {
        window_id: WindowId(1),
    }];
    let err = host
        .step_with_window_events(&huge_dt_batch, 1_000_000_000 + HARD_MAX_DELTA_NS + 1)
        .expect_err("huge dt_ns");
    assert!(matches!(err, GbaHostError::FrameDeltaTooLarge { .. }));
    assert!(!host.close_requested());
    assert_eq!(host.bus().mem.total_cycles(), cycles_after_1);

    // 6. Non-monotonic timestamp fails atomically
    assert!(matches!(
        host.step_with_window_events(&huge_dt_batch, 500)
            .expect_err("non-monotonic"),
        GbaHostError::CadenceInput(_)
    ));
    assert!(!host.close_requested());
    assert_eq!(host.bus().mem.total_cycles(), cycles_after_1);

    // 7. Full recorder capacity fails atomically without mutating close_requested or bus
    let err = host
        .step_with_window_events(&huge_dt_batch, 1_000_000_000 + 16_666_667)
        .expect_err("recorder full");
    assert_eq!(err, GbaHostError::RecorderFull);
    assert!(!host.close_requested());
    assert_eq!(host.bus().mem.total_cycles(), cycles_after_1);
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
    let mut rng: u64 = 0xDEAD_BEEF_CAFE_7001;
    let mut next_u64 = || -> u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    let rgba = vec![128u8; GBA_FRAME_RGBA_BYTES];
    let hud = HudMetadata {
        rom_label: "fuzz\x1b[0m",
        frame: 1,
        pc: 0x0800_00C0,
        vblank_count: 1,
        hblank_count: 0,
        timer_count: 0,
        key_mask: 0,
        frame_sha256: [0xAB; 32],
    };

    for _ in 0..500 {
        let len = (next_u64() % 256) as usize;
        let mut raw = Vec::with_capacity(len);
        for _ in 0..len {
            raw.push((next_u64() & 0x7F) as u8);
        }
        let s = String::from_utf8_lossy(&raw).into_owned();

        let _ = parse_cli_args_os([OsString::from(&s)]);
        let _ = parse_script_command(&s);
        let _ = parse_pad_mask(&s);
        let _ = sanitize_hud_label(&s, 24);
        let _ = parse_gba_header(&raw);

        let mut cur = BufReader::new(Cursor::new(raw));
        let _ = read_line_bounded(&mut cur, 32, 64);

        let cols = (next_u64() % 200) as u16;
        let rows = (next_u64() % 80) as u16;
        let _ = render_rgba_to_ascii(&rgba, cols, rows, &hud);
    }
}
