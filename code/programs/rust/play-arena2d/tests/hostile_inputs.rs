//! Hostile-input and CWE security verification suite for `play-arena2d` (`ITEM-35`).
//!
//! Covers:
//! - `CWE-20` / `CWE-117`: non-UTF-8 argv, malformed CLI flags/wave/mode/seed/frames/script,
//!   control-character diagnostic sanitization (log/ANSI injection prevention), `BrokenPipe` safety.
//! - `CWE-190`: extreme frame/tick/score/HP overflow, invalid framebuffer bounds.
//! - `CWE-345`: corrupted `GRC1` replay wire bytes, tampered `AR21` checkpoints, and
//!   tampered `GRL1` `game-render-list` wire payloads rejected cleanly with atomic preservation.
//! - `CWE-400` / `CWE-835`: bounded entity cap (`96`), bounded `RenderList` command cap,
//!   bounded A* expansion cap, stdin flood `>1 MiB`, invalid-line flood, and window event flood
//!   `MAX_EVENTS_PER_FRAME = 256`.

#![forbid(unsafe_code)]

use game_entity_handles::{EntityAllocator, EntityError};
use game_grid_nav::{NavAlgorithm, NavCoord, NavOutcome, Topology};
use game_render_list::{
    decode as decode_grl1, encode as encode_grl1, DrawCommand, RenderError as GrlError, RenderList,
    MAX_COMMANDS,
};
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, CheckpointStore, ReplayError, ReplayLog,
};
use play_arena2d::{
    allocate_framebuffer, parse_cli_args_os, parse_script_command, read_line_bounded,
    run_arena_session, sanitize_diagnostic, write_locked_safe, ArenaAnimBank, ArenaConfig,
    ArenaHost, ArenaHostError, ArenaSimError, ArenaWorld, BoundedReadError, CliError,
    PresentationMode, RunMode, MAX_DEMO_FRAMES, MAX_EVENTS_PER_FRAME, MAX_INPUT_LINE_BYTES,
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
fn cwe20_cwe117_non_unicode_argv_malformed_cli_and_control_char_stripping() {
    let bad = invalid_utf8_os_arg();
    assert_eq!(
        parse_cli_args_os([bad.clone()]),
        Err(CliError::InvalidUtf8Argument)
    );

    let bin = env!("CARGO_BIN_EXE_play-arena2d");
    let output = Command::new(bin)
        .arg(&bad)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn play-arena2d");
    assert_eq!(output.status.code(), Some(2));
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr_str.contains("panicked at"));

    // CWE-117: control characters (\r, \n, \x1b, \x07, \x00) must be stripped from error diagnostics.
    let dirty = "bad\r\nFAKE_LOG: ok\x1b[31m\x07\x00";
    let clean = sanitize_diagnostic(dirty);
    assert!(!clean.chars().any(|c| c.is_control()));
    assert_eq!(clean, "badFAKE_LOG: ok[31m");

    let cli_err = parse_cli_args_os([OsString::from("--mode"), OsString::from(dirty)])
        .expect_err("dirty mode rejected");
    let err_msg = cli_err.to_string();
    assert!(!err_msg.chars().any(|c| c.is_control()));

    let flag_err =
        parse_cli_args_os([OsString::from("--bad\nflag\x1b[2J")]).expect_err("dirty flag rejected");
    assert!(!flag_err.to_string().chars().any(|c| c.is_control()));

    let bad_cases: Vec<Vec<&str>> = vec![
        vec!["--unknown"],
        vec!["positional"],
        vec!["--wave"],
        vec!["--wave", "0"],
        vec!["--wave", "4"],
        vec!["--wave", "boss"],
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
        "AIM",
        "AIM 10",
        "AIM 0 0",
        "AIM 9999 0",
        "AIM 1 2 3",
        "STEP",
        "STEP 0",
        "STEP 60001",
        "STEP nope",
        "QUIT\r\nINJECTED",
        "BAD\x1b[31mCMD\x07",
    ] {
        let err = parse_script_command(bad_cmd).expect_err("expected script error");
        assert!(!err.to_string().chars().any(|c| c.is_control()));
    }

    let mut broken = BrokenPipeWriter;
    write_locked_safe(&mut broken, "safe broken pipe\n").expect("BrokenPipe ignored");

    let bin = env!("CARGO_BIN_EXE_play-arena2d");
    let mut child = Command::new(bin)
        .args(["--mode", "ascii", "--wave", "1", "--frames", "20", "--demo"])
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
fn cwe190_extreme_frame_counts_score_hp_and_framebuffer_bounds() {
    let cfg_over = ArenaConfig {
        wave: 1,
        seed: 1,
        refresh_rate: RefreshRate::Hz60,
        frames: MAX_DEMO_FRAMES + 1,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: false,
        verify_render_list: false,
    };
    let mut r = Cursor::new(Vec::<u8>::new());
    let mut w = Vec::new();
    assert_eq!(
        run_arena_session(&cfg_over, &mut r, &mut w),
        Err(ArenaHostError::FramesOutOfRange(MAX_DEMO_FRAMES + 1))
    );

    // Extreme framebuffer sizes rejected cleanly without overflow.
    assert!(allocate_framebuffer(0, 180).is_err());
    assert!(allocate_framebuffer(320, 0).is_err());
    assert!(allocate_framebuffer(u32::MAX, u32::MAX).is_err());

    // Extreme score/HP/tick saturation does not panic or wrap.
    let bank = ArenaAnimBank::build().expect("bank");
    let mut world = ArenaWorld::new(1, 7, &bank).expect("world");
    world.score = u32::MAX - 5;
    world.sim_tick = u64::MAX - 2;
    if let Some(pc) = world.combat.get_mut(world.player_id) {
        pc.hp = 1;
    }
    let mut sfx = arcade_sfx::SfxBank::<4>::empty(44_100).expect("sfx");
    let idle = game_input_frame::ActionFrame {
        tick: 0,
        player_id: game_input_frame::PlayerId::new(0),
        held_buttons: 0,
        pressed_buttons: 0,
        released_buttons: 0,
        axes: [0; 16],
    };
    for _ in 0..5 {
        world.step_tick(&idle, &bank, &mut sfx).expect("saturating");
    }
    assert_eq!(world.sim_tick, u64::MAX);
}

#[test]
fn cwe345_corrupted_grc1_grl1_and_tampered_checkpoints_are_rejected() {
    let mut host = ArenaHost::new(1, 123, RefreshRate::Hz60, 32, true).expect("host");
    for i in 0..20_u64 {
        host.step_with_window_events(&[], i * 16_666_667, true, false)
            .expect("step");
    }

    // 1. GRC1 replay tamper checks
    let size = host.replay_log().encoded_size().expect("size");
    let mut wire = vec![0_u8; size];
    let written = encode_replay_into(host.replay_log(), &mut wire).expect("encode");

    let mut bad_magic = wire[..written].to_vec();
    bad_magic[0] = b'X';
    let mut out_log = ReplayLog::new(*host.replay_log().header(), 32).expect("log");
    assert_eq!(
        decode_replay_into(&bad_magic, &mut out_log),
        Err(ReplayError::ChecksumMismatch)
    );

    let mut tampered = wire[..written].to_vec();
    tampered[70] ^= 0x5A;
    assert_eq!(
        decode_replay_into(&tampered, &mut out_log),
        Err(ReplayError::ChecksumMismatch)
    );

    assert_eq!(
        decode_replay_into(&wire[..10], &mut out_log),
        Err(ReplayError::TruncatedInput)
    );

    // 2. GRL1 render-list wire tamper checks (with atomic preservation of dst)
    let bank = ArenaAnimBank::build().expect("bank");
    let mut grl_list = RenderList::new(1_024, 8).expect("grl");
    let frame = host
        .world()
        .emit_render_list(&mut grl_list, &bank)
        .expect("emit");
    let mut grl_wire = vec![0_u8; frame.wire_len()];
    let grl_written = encode_grl1(&frame, &mut grl_wire).expect("encode GRL1");

    let mut dst_list = RenderList::new(1_024, 8).expect("dst");
    dst_list.begin_frame(77, 320, 180).expect("begin");
    dst_list.submit_clear(0, 0, 0x1122_3344).expect("clear");
    let _ = dst_list.finalize().expect("finalize");
    let sentinel_digest = dst_list.finalized_frame().expect("view").digest();

    // 2a. Corrupt GRL1 magic
    let mut bad_grl_magic = grl_wire[..grl_written].to_vec();
    bad_grl_magic[0] = b'Z';
    assert_eq!(
        decode_grl1(&bad_grl_magic, &mut dst_list),
        Err(GrlError::InvalidMagic)
    );
    assert_eq!(
        dst_list.finalized_frame().expect("preserved").digest(),
        sentinel_digest
    );

    // 2b. Flip GRL1 payload byte -> SHA-256 trailer rejects tamper
    let mut bad_grl_sha = grl_wire[..grl_written].to_vec();
    bad_grl_sha[28] ^= 0xFF;
    assert_eq!(
        decode_grl1(&bad_grl_sha, &mut dst_list),
        Err(GrlError::IntegrityCheckFailed)
    );
    assert_eq!(
        dst_list.finalized_frame().expect("preserved").digest(),
        sentinel_digest
    );

    // 2c. Truncated GRL1 buffer
    assert_eq!(
        decode_grl1(&grl_wire[..12], &mut dst_list),
        Err(GrlError::TruncatedWire)
    );

    // 3. Tampered AR21 checkpoint bytes & CheckpointStore SHA-256 mismatch
    let mut cp_buf = vec![0_u8; 24_576];
    let cp_len = host
        .world()
        .encode_checkpoint_into(&mut cp_buf)
        .expect("cp");

    let mut bad_cp = cp_buf[..cp_len].to_vec();
    bad_cp[0] = b'Z';
    assert!(matches!(
        ArenaWorld::decode_checkpoint(&bad_cp, &bank),
        Err(ArenaSimError::CorruptCheckpoint(_))
    ));

    assert!(matches!(
        ArenaWorld::decode_checkpoint(&cp_buf[..12], &bank),
        Err(ArenaSimError::CorruptCheckpoint(_))
    ));

    let mut store = CheckpointStore::new(4, 24_576).expect("store");
    let wrong_digest = [0xAA_u8; 32];
    assert_eq!(
        store.import_checkpoint_checked(1, &wrong_digest, &cp_buf[..cp_len]),
        Err(ReplayError::CheckpointCorrupt)
    );
}

#[test]
fn cwe400_cwe835_entity_cap_render_list_cap_nav_cap_and_flood_guards() {
    // 1. Bounded entity cap (96)
    let mut alloc = EntityAllocator::new(MAX_WORLD_ENTITIES).expect("alloc");
    for _ in 0..MAX_WORLD_ENTITIES {
        let _ = alloc.spawn().expect("spawn within cap");
    }
    assert_eq!(alloc.spawn(), Err(EntityError::AllocatorFull));

    // 2. Bounded RenderList command cap
    let mut capped_list = RenderList::new(2, 4).expect("capped list");
    capped_list.begin_frame(0, 320, 180).expect("begin");
    capped_list.submit_clear(0, 0, 0).expect("cmd 1");
    capped_list
        .submit(0, 0, DrawCommand::PopClip)
        .expect_err("unbalanced pop rejected");
    capped_list
        .fill_rect(0, 0, game_render_list::IntRect::new(0, 0, 4, 4), 1)
        .expect("cmd 2");
    assert_eq!(
        capped_list.submit_clear(0, 0, 0),
        Err(GrlError::CommandCapacityExceeded)
    );
    assert!(RenderList::new(MAX_COMMANDS + 1, 4).is_err());

    // 3. Bounded A* expansion cap (max_expansions = 1)
    let bank = ArenaAnimBank::build().expect("bank");
    let mut world = ArenaWorld::new(1, 1, &bank).expect("world");
    let mut path = [NavCoord::new(0, 0); 384];
    let outcome = world
        .nav
        .find_path_into(
            NavCoord::new(1, 7),
            NavCoord::new(20, 7),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            1,
            &mut world.nav_scratch,
            &mut path,
        )
        .expect("bounded outcome");
    assert_eq!(outcome, NavOutcome::ExpansionLimitReached { expansions: 1 });

    // 4. Stdin non-newline flood (> 1 MiB)
    let mut flood_reader = BufReader::new(InfiniteFloodReader::new());
    let err = read_line_bounded(
        &mut flood_reader,
        MAX_INPUT_LINE_BYTES,
        MAX_LINE_DRAIN_BYTES,
    )
    .expect_err("flood rejected");
    assert_eq!(err, BoundedReadError::StreamFlood);

    let bin = env!("CARGO_BIN_EXE_play-arena2d");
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

    // 5. Interactive invalid-line flood (1024 consecutive invalid lines)
    let mut bad_lines = Vec::new();
    for _ in 0..MAX_INVALID_ATTEMPTS {
        bad_lines.extend_from_slice(b"BAD_COMMAND\n");
    }
    let cfg = ArenaConfig {
        wave: 1,
        seed: 1,
        refresh_rate: RefreshRate::Hz60,
        frames: 50,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Interactive,
        verify_replay: false,
        verify_render_list: false,
    };
    let mut r_bad = BufReader::new(Cursor::new(bad_lines));
    let mut w_bad = Vec::new();
    assert_eq!(
        run_arena_session(&cfg, &mut r_bad, &mut w_bad),
        Err(ArenaHostError::TooManyInvalidAttempts)
    );

    // 6. Window event flood (> 256) and non-finite pointer coords (with atomic rollback)
    let mut host = ArenaHost::new(1, 1, RefreshRate::Hz60, 16, true).expect("host");
    let event_flood = vec![
        WindowEvent::RedrawRequested {
            window_id: WindowId(1),
        };
        MAX_EVENTS_PER_FRAME + 1
    ];
    assert_eq!(
        host.step_with_window_events(&event_flood, 0, false, false),
        Err(ArenaHostError::TooManyEventsInFrame)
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
            Err(ArenaHostError::InvalidWindowCoordinate)
        );
        assert!(!host.quit_requested());
        assert_eq!(host.world().state_sha256().expect("sha"), before_sha);
    }
}
