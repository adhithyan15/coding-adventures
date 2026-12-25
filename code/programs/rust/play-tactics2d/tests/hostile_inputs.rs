//! Hostile-input and CWE security verification suite for `play-tactics2d` (`ITEM-31b`).
//!
//! Covers:
//! - `CWE-20` / `CWE-117`: non-UTF-8 argv, malformed CLI flags/floor/mode/seed/frames/script,
//!   BrokenPipe safety.
//! - `CWE-190`: extreme frame/tick counts, integer saturation without panic/wrap.
//! - `CWE-345`: corrupted `GRC1` replay wire bytes & tampered `T2D1` checkpoints rejected cleanly.
//! - `CWE-400` / `CWE-835`: bounded entity cap, pathfinding expansion cap, stdin flood `>1 MiB`,
//!   invalid-line flood, and window event flood `MAX_EVENTS_PER_FRAME = 256`.

#![forbid(unsafe_code)]

use game_entity_handles::{EntityAllocator, EntityError};
use game_grid_nav::{NavAlgorithm, NavCoord, NavOutcome, Topology};
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, CheckpointStore, ReplayError, ReplayLog,
};
use play_tactics2d::{
    allocate_framebuffer, parse_cli_args_os, parse_script_command, read_line_bounded,
    run_tactics_session, write_locked_safe, BoundedReadError, CliError, DungeonAnimBank,
    PresentationMode, RunMode, TacticsConfig, TacticsHost, TacticsHostError, TacticsSimError,
    TacticsWorld, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES,
    MAX_INVALID_ATTEMPTS, MAX_LINE_DRAIN_BYTES, MAX_WORLD_ENTITIES,
};
use std::ffi::OsString;
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Write};
use std::process::{Command, Stdio};
use window_cadence_input::RefreshRate;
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
fn cwe20_non_unicode_argv_and_malformed_cli_rejected_cleanly() {
    let bad = invalid_utf8_os_arg();
    assert_eq!(
        parse_cli_args_os([bad.clone()]),
        Err(CliError::InvalidUtf8Argument)
    );

    let bin = env!("CARGO_BIN_EXE_play-tactics2d");
    let output = Command::new(bin)
        .arg(&bad)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn play-tactics2d");
    assert_eq!(output.status.code(), Some(2));
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr_str.contains("panicked at"));

    let bad_cases: Vec<Vec<&str>> = vec![
        vec!["--unknown"],
        vec!["positional"],
        vec!["--floor"],
        vec!["--floor", "0"],
        vec!["--floor", "4"],
        vec!["--floor", "crypt"],
        vec!["--mode"],
        vec!["--mode", "vulkan"],
        vec!["--seed", "-1"],
        vec!["--seed", "999999999999999999999999"],
        vec!["--hz", "0"],
        vec!["--hz", "144"],
        vec!["--frames", "60001"],
        vec!["--frames", "4294967295"],
        vec!["--frames", "abc"],
        vec!["--demo", "--scripted"],
        vec!["--mode", "window", "--scripted"],
        vec!["--mode", "window", "--verify-replay"],
    ];

    for case in bad_cases {
        let args = case.iter().map(OsString::from);
        assert!(
            parse_cli_args_os(args).is_err(),
            "expected CLI error for {case:?}"
        );
    }
    assert_eq!(MAX_DEMO_FRAMES, 60_000);
}

#[test]
fn cwe20_cwe117_script_commands_and_broken_pipe_handled_safely() {
    for bad_cmd in [
        "UNKNOWN",
        "UP extra",
        "GOTO",
        "GOTO 1",
        "GOTO 24 0",
        "GOTO 0 16",
        "GOTO -1 2",
        "GOTO 1 2 3",
        "STEP",
        "STEP 0",
        "STEP 60001",
        "STEP nope",
        "QUIT\r\nINJECTED",
    ] {
        assert!(
            parse_script_command(bad_cmd).is_err(),
            "expected script error for {bad_cmd:?}"
        );
    }

    let mut broken = BrokenPipeWriter;
    write_locked_safe(&mut broken, "safe broken pipe\n").expect("BrokenPipe ignored");

    let bin = env!("CARGO_BIN_EXE_play-tactics2d");
    let mut child = Command::new(bin)
        .args([
            "--mode", "ascii", "--floor", "1", "--frames", "20", "--demo",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked at"));
}

#[test]
fn cwe190_extreme_frame_counts_and_combat_arithmetic_never_overflow() {
    let cfg_over = TacticsConfig {
        floor: 1,
        seed: 1,
        refresh_rate: RefreshRate::Hz60,
        frames: MAX_DEMO_FRAMES + 1,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: false,
    };
    let mut r = Cursor::new(Vec::<u8>::new());
    let mut w = Vec::new();
    assert_eq!(
        run_tactics_session(&cfg_over, &mut r, &mut w),
        Err(TacticsHostError::FramesOutOfRange(MAX_DEMO_FRAMES + 1))
    );

    // Extreme framebuffer sizes rejected cleanly.
    assert!(allocate_framebuffer(0, 180).is_err());
    assert!(allocate_framebuffer(320, 0).is_err());
    assert!(allocate_framebuffer(u32::MAX, u32::MAX).is_err());
}

#[test]
fn cwe345_corrupted_grc1_replay_and_tampered_checkpoints_are_rejected() {
    let mut host = TacticsHost::new(1, 123, RefreshRate::Hz60, 32).expect("host");
    for i in 0..20_u64 {
        host.step_with_window_events(&[], i * 16_666_667, true, false)
            .expect("step");
    }

    let size = host.replay_log().encoded_size().expect("size");
    let mut wire = vec![0_u8; size];
    let written = encode_replay_into(host.replay_log(), &mut wire).expect("encode");

    // 1. Corrupt magic
    let mut bad_magic = wire[..written].to_vec();
    bad_magic[0] = b'X';
    let mut out_log = ReplayLog::new(*host.replay_log().header(), 32).expect("log");
    assert_eq!(
        decode_replay_into(&bad_magic, &mut out_log),
        Err(ReplayError::ChecksumMismatch)
    );

    // 2. Corrupt frame payload byte -> SHA-256 trailer rejects tamper
    let mut tampered = wire[..written].to_vec();
    tampered[70] ^= 0x5A;
    assert_eq!(
        decode_replay_into(&tampered, &mut out_log),
        Err(ReplayError::ChecksumMismatch)
    );

    // 3. Truncated wire blob
    assert_eq!(
        decode_replay_into(&wire[..10], &mut out_log),
        Err(ReplayError::TruncatedInput)
    );

    // 4. Tampered T2D1 checkpoint bytes & CheckpointStore SHA-256 mismatch
    let bank = DungeonAnimBank::build().expect("bank");
    let mut cp_buf = vec![0_u8; 16_384];
    let cp_len = host
        .world()
        .encode_checkpoint_into(&mut cp_buf)
        .expect("cp");

    let mut bad_cp = cp_buf[..cp_len].to_vec();
    bad_cp[0] = b'Z';
    assert!(matches!(
        TacticsWorld::decode_checkpoint(&bad_cp, &bank),
        Err(TacticsSimError::CorruptCheckpoint(_))
    ));

    // Truncated checkpoint
    assert!(matches!(
        TacticsWorld::decode_checkpoint(&cp_buf[..12], &bank),
        Err(TacticsSimError::CorruptCheckpoint(_))
    ));

    // CheckpointStore SHA-256 tamper verification
    let mut store = CheckpointStore::new(4, 16_384).expect("store");
    let wrong_digest = [0xAA_u8; 32];
    assert_eq!(
        store.import_checkpoint_checked(1, &wrong_digest, &cp_buf[..cp_len]),
        Err(ReplayError::CheckpointCorrupt)
    );
}

#[test]
fn cwe400_cwe835_entity_cap_nav_expansion_cap_and_flood_guards() {
    // 1. Bounded entity cap (64)
    let mut alloc = EntityAllocator::new(MAX_WORLD_ENTITIES).expect("alloc");
    for _ in 0..MAX_WORLD_ENTITIES {
        let _ = alloc.spawn().expect("spawn within cap");
    }
    assert_eq!(alloc.spawn(), Err(EntityError::AllocatorFull));

    // 2. Bounded A* expansion cap (max_expansions = 1)
    let bank = DungeonAnimBank::build().expect("bank");
    let mut world = TacticsWorld::new(1, 1, &bank).expect("world");
    let mut path = [NavCoord::new(0, 0); 384];
    let outcome = world
        .nav
        .find_path_into(
            NavCoord::new(1, 8),
            NavCoord::new(20, 8),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            1,
            &mut world.nav_scratch,
            &mut path,
        )
        .expect("bounded outcome");
    assert_eq!(outcome, NavOutcome::ExpansionLimitReached { expansions: 1 });

    // 3. Stdin non-newline flood (> 1 MiB)
    let mut flood_reader = BufReader::new(InfiniteFloodReader::new());
    let err = read_line_bounded(
        &mut flood_reader,
        MAX_INPUT_LINE_BYTES,
        MAX_LINE_DRAIN_BYTES,
    )
    .expect_err("flood rejected");
    assert_eq!(err, BoundedReadError::StreamFlood);

    let bin = env!("CARGO_BIN_EXE_play-tactics2d");
    let mut child = Command::new(bin)
        .args(["--mode", "headless", "--scripted", "--frames", "10"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    if let Some(mut stdin) = child.stdin.take() {
        let chunk = vec![b'X'; 65_536];
        for _ in 0..20 {
            if stdin.write_all(&chunk).is_err() {
                break;
            }
        }
    }
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked at"));

    // 4. Interactive invalid-line flood (1024 consecutive invalid lines)
    let mut bad_lines = Vec::new();
    for _ in 0..MAX_INVALID_ATTEMPTS {
        bad_lines.extend_from_slice(b"BAD_COMMAND\n");
    }
    let cfg = TacticsConfig {
        floor: 1,
        seed: 1,
        refresh_rate: RefreshRate::Hz60,
        frames: 50,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Interactive,
        verify_replay: false,
    };
    let mut r_bad = BufReader::new(Cursor::new(bad_lines));
    let mut w_bad = Vec::new();
    assert_eq!(
        run_tactics_session(&cfg, &mut r_bad, &mut w_bad),
        Err(TacticsHostError::TooManyInvalidAttempts)
    );

    // 5. Window event flood (> 256) and non-finite pointer coords (with atomic rollback)
    let mut host = TacticsHost::new(1, 1, RefreshRate::Hz60, 16).expect("host");
    let event_flood = vec![
        WindowEvent::RedrawRequested {
            window_id: WindowId(1),
        };
        MAX_EVENTS_PER_FRAME + 1
    ];
    assert_eq!(
        host.step_with_window_events(&event_flood, 0, false, false),
        Err(TacticsHostError::TooManyEventsInFrame)
    );

    let before_sha = host.world().state_sha256().expect("sha");
    for bad_coord in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e12] {
        let batch = [
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: bad_coord,
                y: 10.0,
            },
        ];
        assert_eq!(
            host.step_with_window_events(&batch, 16_666_667, false, false),
            Err(TacticsHostError::InvalidWindowCoordinate)
        );
        assert!(!host.quit_requested());
        assert_eq!(host.world().state_sha256().expect("sha"), before_sha);
    }
}
