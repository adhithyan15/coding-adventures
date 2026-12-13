//! Hostile-input, atomicity, CWE-400/CWE-78/CWE-94, and 500-case deterministic fuzz tests for `play-flash`.

#![forbid(unsafe_code)]

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use flash_player_host::{
    LogicalSize, PaintInstruction, PaintScene, SecurityAuditKind, WindowEvent, WindowId,
};
use paint_instructions::{PaintBase, PaintGroup, PaintRect};
use play_flash::{
    lower_flash_scene_to_ascii_scene, parse_cli_args, parse_script_commands, read_bounded_file,
    read_line_bounded, BoundedReadError, CliError, FlashShellHost, RendererError, ShellError,
    MAX_EVENT_BATCH, MAX_INPUT_LINE_BYTES, MAX_LOWER_DEPTH, MAX_STREAM_FILE_BYTES,
    MAX_SWF_FILE_BYTES,
};
use swf_conformance_corpus::{
    Avm1ActionBuilder, CorpusId, CorpusRunner, SwfBuilder, SwfCompression,
};
use window_cadence_input::decode_stream_from_bytes;
use window_core::PhysicalSize;

static HOSTILE_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempFileGuard {
    path: PathBuf,
}

impl TempFileGuard {
    fn new(prefix: &str, ext: &str) -> Self {
        let seq = HOSTILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path =
            std::env::temp_dir().join(format!("play_flash_hostile_{prefix}_{pid}_{seq}.{ext}"));
        Self { path }
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[test]
fn conflicting_and_out_of_bounds_cli_flags_rejected_upfront() {
    assert_eq!(
        parse_cli_args(["--movie", "shapes", "--swf", "a.swf"]),
        Err(CliError::ConflictingMovieSource)
    );
    assert_eq!(
        parse_cli_args(["--record-stream", "a.wcis", "--replay-stream", "b.wcis"]),
        Err(CliError::ConflictingStreamModes)
    );
    assert!(matches!(
        parse_cli_args(["--demo", "--verify-corpus"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--demo", "--scripted", "step"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--demo", "--mode", "window"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--verify-corpus", "--mode", "window"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--verify-corpus", "--movie", "shapes"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--mode", "window", "--scripted", "step"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--mode", "window", "--replay-stream", "a.wcis"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--mode", "window", "--record-stream", "a.wcis"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--demo", "--record-stream", "a.wcis"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--demo", "--movie", "shapes", "--record-stream", "a.wcis"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--frames", "2", "--scripted", "step"]),
        Err(CliError::ConflictingModes(_))
    ));
    assert!(matches!(
        parse_cli_args(["--frames", "2", "--replay-stream", "a.wcis"]),
        Err(CliError::ConflictingModes(_))
    ));

    assert!(matches!(
        parse_cli_args(["--frames", "0"]),
        Err(CliError::InvalidFrames(_))
    ));
    assert!(matches!(
        parse_cli_args(["--frames", "1025"]),
        Err(CliError::InvalidFrames(_))
    ));
    assert!(matches!(
        parse_cli_args(["--fps", "0"]),
        Err(CliError::InvalidFps(_))
    ));
    assert!(matches!(
        parse_cli_args(["--fps", "241"]),
        Err(CliError::InvalidFps(_))
    ));
    assert!(matches!(
        parse_cli_args(["--width", "15"]),
        Err(CliError::InvalidWidth(_))
    ));
    assert!(matches!(
        parse_cli_args(["--width", "161"]),
        Err(CliError::InvalidWidth(_))
    ));
    assert!(matches!(
        parse_cli_args(["--height", "7"]),
        Err(CliError::InvalidHeight(_))
    ));
    assert!(matches!(
        parse_cli_args(["--height", "65"]),
        Err(CliError::InvalidHeight(_))
    ));
    assert!(matches!(
        parse_cli_args(["--mode", "gl"]),
        Err(CliError::InvalidMode(_))
    ));
    assert!(matches!(
        parse_cli_args(["--movie", "unknown"]),
        Err(CliError::InvalidMovieSlug(_))
    ));
    assert!(matches!(
        parse_cli_args(["--scripted", ""]),
        Err(CliError::InvalidScriptCommand(_))
    ));
    assert!(matches!(
        parse_cli_args(["--scripted", "move NaN 0"]),
        Err(CliError::InvalidScriptCommand(_))
    ));
    assert!(matches!(
        parse_cli_args(["--swf", "bad\0path.swf"]),
        Err(CliError::InvalidPath(_))
    ));
}

#[test]
fn bounded_file_readers_reject_oversized_and_empty_files() {
    let big_swf = TempFileGuard::new("oversized", "swf");
    let oversized = vec![0x46_u8; MAX_SWF_FILE_BYTES + 128];
    fs::write(&big_swf.path, oversized).expect("write oversized swf");
    assert_eq!(
        read_bounded_file(&big_swf.path, MAX_SWF_FILE_BYTES),
        Err(BoundedReadError::FileTooLarge {
            limit: MAX_SWF_FILE_BYTES
        })
    );

    let big_stream = TempFileGuard::new("oversized", "wcis");
    let stream_blob = vec![0_u8; MAX_STREAM_FILE_BYTES + 64];
    fs::write(&big_stream.path, stream_blob).expect("write oversized stream");
    assert_eq!(
        read_bounded_file(&big_stream.path, MAX_STREAM_FILE_BYTES),
        Err(BoundedReadError::FileTooLarge {
            limit: MAX_STREAM_FILE_BYTES
        })
    );

    let empty = TempFileGuard::new("empty", "swf");
    fs::write(&empty.path, []).expect("write empty");
    assert_eq!(
        read_bounded_file(&empty.path, MAX_SWF_FILE_BYTES),
        Err(BoundedReadError::EmptyFile)
    );
}

#[test]
fn bounded_line_reader_rejects_flood_and_invalid_utf8() {
    let mut long_line = vec![b'a'; MAX_INPUT_LINE_BYTES + 50];
    long_line.push(b'\n');
    let mut cursor = Cursor::new(long_line);
    assert_eq!(
        read_line_bounded(&mut cursor, MAX_INPUT_LINE_BYTES),
        Err(BoundedReadError::LineTooLong)
    );

    let mut bad_utf8 = Cursor::new(b"\xff\xfe\xfd\n".as_slice());
    assert_eq!(
        read_line_bounded(&mut bad_utf8, MAX_INPUT_LINE_BYTES),
        Err(BoundedReadError::InvalidUtf8)
    );
}

#[test]
fn lower_flash_scene_rejects_depth_over_64_and_non_finite_geometry() {
    let mut node = PaintInstruction::Rect(PaintRect::filled(0.0, 0.0, 10.0, 10.0, "#ffffff"));
    for _ in 0..=MAX_LOWER_DEPTH {
        node = PaintInstruction::Group(PaintGroup {
            base: PaintBase::default(),
            children: vec![node],
            transform: None,
            opacity: None,
        });
    }
    let mut deep_scene = PaintScene::new(100.0, 100.0);
    deep_scene.instructions.push(node);

    assert_eq!(
        lower_flash_scene_to_ascii_scene(&deep_scene, 80, 24),
        Err(RendererError::DepthLimitExceeded {
            depth: MAX_LOWER_DEPTH + 1,
            max: MAX_LOWER_DEPTH,
        })
    );

    let mut nan_scene = PaintScene::new(100.0, 100.0);
    nan_scene
        .instructions
        .push(PaintInstruction::Rect(PaintRect::filled(
            f64::NAN,
            0.0,
            10.0,
            10.0,
            "#ffffff",
        )));
    assert_eq!(
        lower_flash_scene_to_ascii_scene(&nan_scene, 80, 24),
        Err(RendererError::NonFiniteSceneGeometry)
    );

    // Wholly off-stage shapes (above Y=0 or below Y=stage_h) must be culled cleanly
    let mut offstage_scene = PaintScene::new(320.0, 240.0);
    offstage_scene
        .instructions
        .push(PaintInstruction::Rect(PaintRect::filled(
            10.0, -50.0, 20.0, 10.0, "#ffffff",
        )));
    offstage_scene
        .instructions
        .push(PaintInstruction::Rect(PaintRect::filled(
            10.0, 300.0, 20.0, 10.0, "#ffffff",
        )));
    let lowered_offstage =
        lower_flash_scene_to_ascii_scene(&offstage_scene, 80, 24).expect("offstage culls");
    assert!(lowered_offstage
        .instructions
        .iter()
        .all(|inst| !matches!(inst, PaintInstruction::Rect(_))));
}

#[test]
fn step_with_window_events_is_atomic_across_close_scheduler_recorder_and_player() {
    let swf = CorpusRunner::runner_build_swf(CorpusId::Buttons).expect("buttons swf");
    let mut host = FlashShellHost::from_swf_bytes(&swf, 60, false).expect("host");
    let dt_ns = host.nominal_dt_ns().expect("dt");

    // Step once cleanly so baseline state is non-zero
    let _ = host.step_with_window_events(&[], dt_ns).expect("step 1");
    let base_steps = host.step_count();
    let base_ticks = host.scheduler().scheduler_stats().sim_ticks;
    let base_rec_len = host.recorder().stream_recorder_len();
    let base_digest = host.player().player_scene_digest_hex();

    let hostile_batches = [
        vec![
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: f64::NAN,
                y: 10.0,
            },
        ],
        vec![
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::PointerMoved {
                window_id: WindowId(1),
                x: 2.0e9,
                y: 0.0,
            },
        ],
        vec![
            WindowEvent::CloseRequested {
                window_id: WindowId(1),
            },
            WindowEvent::Resized {
                window_id: WindowId(1),
                logical_size: LogicalSize::new(0.0, 100.0),
                physical_size: PhysicalSize::new(100, 100),
                scale_factor: 1.0,
            },
        ],
        vec![
            WindowEvent::Destroyed {
                window_id: WindowId(1),
            },
            WindowEvent::Resized {
                window_id: WindowId(1),
                logical_size: LogicalSize::new(16_385.0, 100.0),
                physical_size: PhysicalSize::new(16_385, 100),
                scale_factor: 1.0,
            },
        ],
    ];

    for batch in hostile_batches {
        assert!(host.step_with_window_events(&batch, dt_ns).is_err());
        assert!(!host.close_requested());
        assert!(!host.player().player_close_requested());
        assert_eq!(host.step_count(), base_steps);
        assert_eq!(host.scheduler().scheduler_stats().sim_ticks, base_ticks);
        assert_eq!(host.recorder().stream_recorder_len(), base_rec_len);
        assert_eq!(host.player().player_scene_digest_hex(), base_digest);
    }

    // Batch > MAX_EVENT_BATCH rejected atomically
    let oversized_batch = vec![
        WindowEvent::RedrawRequested {
            window_id: WindowId(1),
        };
        MAX_EVENT_BATCH + 1
    ];
    assert!(matches!(
        host.step_with_window_events(&oversized_batch, dt_ns),
        Err(ShellError::EventBatchTooLarge { .. })
    ));

    // Infinite AVM1 loop with CloseRequested in same batch must NOT leak close_requested
    let mut avm = Avm1ActionBuilder::avm1_new();
    avm.avm1_branch_always(-5);
    let mut builder = SwfBuilder::swf_builder_new(8, SwfCompression::Fws, 200, 200, 24).expect("b");
    builder
        .swf_builder_do_action(&avm.avm1_finish())
        .expect("do_action");
    builder.swf_builder_show_frame().expect("show");
    let loop_swf = builder.swf_builder_finish().expect("finish");

    let mut loop_host = FlashShellHost::from_swf_bytes(&loop_swf, 24, false).expect("loop host");
    let loop_dt = loop_host.nominal_dt_ns().expect("dt");
    let close_and_resize_then_loop = [
        WindowEvent::Resized {
            window_id: WindowId(1),
            logical_size: LogicalSize::new(640.0, 480.0),
            physical_size: PhysicalSize::new(640, 480),
            scale_factor: 1.0,
        },
        WindowEvent::CloseRequested {
            window_id: WindowId(1),
        },
    ];
    assert!(loop_host
        .step_with_window_events(&close_and_resize_then_loop, loop_dt)
        .is_err());
    assert!(!loop_host.close_requested());
    assert!(!loop_host.player().player_close_requested());
    assert_eq!(loop_host.recorder().stream_recorder_len(), 0);
    assert_eq!(
        loop_host.player().player_stage().stage_dimensions(),
        (200.0, 200.0)
    );
}

#[test]
fn cwe78_fscommand_and_cwe94_uri_sanitization_enforced() {
    let swf = CorpusRunner::runner_build_swf(CorpusId::Shapes).expect("shapes");
    let mut host = FlashShellHost::from_swf_bytes(&swf, 24, false).expect("host");

    for dangerous in [
        "javascript:alert(1)",
        "java\tscript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
        "//evil.example/spoof",
        "/\\evil.example/spoof",
    ] {
        assert!(
            host.navigate_url(dangerous, "_self").is_err(),
            "expected URI block for {dangerous:?}"
        );
    }

    let _ = host.dispatch_fscommand("  EXEC ", "whoami");
    let _ = host.dispatch_fscommand("save", "/tmp/pwn");

    let blocked_uris = host
        .audit_events()
        .iter()
        .filter(|e| e.kind == SecurityAuditKind::UriBlocked)
        .count();
    let blocked_execs = host
        .audit_events()
        .iter()
        .filter(|e| e.kind == SecurityAuditKind::FsCommandExecBlocked)
        .count();
    assert!(blocked_uris >= 5);
    assert_eq!(blocked_execs, 2);
}

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[test]
fn fuzz_500_hostile_inputs_never_panic() {
    let mut rng = XorShift64(0x5EED_F1A5_4000_0500);
    let base_swf = CorpusRunner::runner_build_swf(CorpusId::Shapes).expect("shapes");
    let mut host = FlashShellHost::from_swf_bytes(&base_swf, 24, true).expect("host");
    let dt_ns = host.nominal_dt_ns().expect("dt");

    for case_idx in 0..500_u64 {
        match case_idx % 5 {
            0 => {
                // Fuzz CLI parser with random flags/values
                let f1 = format!("--{}", rng.next_u64() % 100);
                let f2 = (rng.next_u64() % 4000).to_string();
                let _ = parse_cli_args([f1.as_str(), f2.as_str()]);
                let cmd = match rng.next_u64() % 4 {
                    0 => format!("move {} {}", (rng.next_u64() as i64), "NaN"),
                    1 => format!("click {} {}", rng.next_u64(), rng.next_u64()),
                    2 => format!("url javascript:{}", rng.next_u64()),
                    _ => format!("bogus_{}", rng.next_u64()),
                };
                let _ = parse_script_commands(&cmd);
            }
            1 => {
                // Fuzz WindowEvent batches for atomicity
                let prev_steps = host.step_count();
                let prev_close = host.close_requested();
                let bad_x = match rng.next_u64() % 3 {
                    0 => f64::NAN,
                    1 => f64::INFINITY,
                    _ => 2.0e9 + (rng.next_u64() % 1000) as f64,
                };
                let batch = [
                    WindowEvent::CloseRequested {
                        window_id: WindowId(1),
                    },
                    WindowEvent::PointerMoved {
                        window_id: WindowId(1),
                        x: bad_x,
                        y: 10.0,
                    },
                ];
                let res = host.step_with_window_events(&batch, dt_ns);
                assert!(res.is_err());
                assert_eq!(host.step_count(), prev_steps);
                assert_eq!(host.close_requested(), prev_close);
            }
            2 => {
                // Fuzz mutated SWF byte payloads
                let mut mutated = base_swf.clone();
                for _ in 0..4 {
                    if !mutated.is_empty() {
                        let idx = (rng.next_u64() as usize) % mutated.len();
                        mutated[idx] ^= (rng.next_u64() & 0xFF) as u8;
                    }
                }
                let _ = FlashShellHost::from_swf_bytes(&mutated, 24, false);
            }
            3 => {
                // Fuzz mutated WCIS stream bytes
                let len = ((rng.next_u64() % 200) + 1) as usize;
                let mut blob = Vec::with_capacity(len);
                blob.extend_from_slice(b"WCIS");
                for _ in 4..len {
                    blob.push((rng.next_u64() & 0xFF) as u8);
                }
                let _ = decode_stream_from_bytes(&blob);
            }
            _ => {
                // Fuzz PaintScene depth and coordinates in lower_flash_scene_to_ascii_scene
                let depth = ((rng.next_u64() % 72) + 1) as usize;
                let x = if rng.next_u64().is_multiple_of(4) {
                    f64::NAN
                } else {
                    (rng.next_u64() % 500) as f64
                };
                let mut instr =
                    PaintInstruction::Rect(PaintRect::filled(x, 10.0, 20.0, 20.0, "#fff"));
                for _ in 0..depth {
                    instr = PaintInstruction::Group(PaintGroup {
                        base: PaintBase::default(),
                        children: vec![instr],
                        transform: None,
                        opacity: None,
                    });
                }
                let mut scene = PaintScene::new(320.0, 240.0);
                scene.instructions.push(instr);
                let res = lower_flash_scene_to_ascii_scene(&scene, 64, 16);
                if depth > MAX_LOWER_DEPTH || !x.is_finite() {
                    assert!(res.is_err());
                } else {
                    assert!(res.is_ok());
                }
            }
        }
    }
}
