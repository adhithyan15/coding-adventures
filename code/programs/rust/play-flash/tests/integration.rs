//! Integration tests for `play-flash` (`SWF07`, `SWF08`, `UI11b`, `P2D02`, `MUS08`).

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, Cursor, ErrorKind, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use flash_player_host::{FsCommandOutcome, PaintInstruction, PaintScene, SecurityAuditKind};
use paint_instructions::{
    GlyphPosition, GradientKind, GradientStop, ImageSrc, PaintBase, PaintClip, PaintEllipse,
    PaintGlyphRun, PaintGradient, PaintGroup, PaintImage, PaintLayer, PaintLine, PaintPath,
    PaintRect, PaintText, PathCommand, PixelContainer, TextAlign,
};
use paint_vm_ascii::{render as ascii_render, AsciiOptions};
use play_flash::{
    lower_flash_scene_to_ascii_scene, parse_cli_args, parse_cli_args_os, render_ascii_frame,
    run_with_io, FlashShellHost, RunAction, ShellError, ShellMode, MAX_LOWER_DEPTH,
};
use swf_conformance_corpus::{CorpusId, CorpusRunner};
use window_cadence_input::{decode_stream_from_bytes, replay_stream_verify};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempFileGuard {
    path: PathBuf,
}

impl TempFileGuard {
    fn new(prefix: &str, ext: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("play_flash_{prefix}_{pid}_{seq}.{ext}"));
        Self { path }
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

struct BrokenPipeWriter;

impl Write for BrokenPipeWriter {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            ErrorKind::BrokenPipe,
            "simulated pipe close",
        ))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(
            ErrorKind::BrokenPipe,
            "simulated pipe close",
        ))
    }
}

#[test]
fn host_struct_size_within_8kib_budget() {
    assert!(
        std::mem::size_of::<FlashShellHost>() <= 8 * 1024,
        "FlashShellHost exceeded 8 KiB: {} bytes",
        std::mem::size_of::<FlashShellHost>()
    );
}

#[test]
fn all_six_builtin_corpus_movies_step_and_lower_to_ascii() {
    let slugs = [
        ("shapes", CorpusId::Shapes),
        ("timeline", CorpusId::Timeline),
        ("buttons", CorpusId::Buttons),
        ("avm1", CorpusId::Avm1Math),
        ("avm2", CorpusId::Avm2Oop),
        ("audio", CorpusId::StreamingAudio),
    ];

    for (slug, id) in slugs {
        let cfg = parse_cli_args([
            "--movie", slug, "--frames", "2", "--width", "64", "--height", "16",
        ])
        .expect("valid movie CLI");
        assert_eq!(cfg.movie, Some(id));
        assert_eq!(cfg.action(), RunAction::Playback);

        let mut input = Cursor::new(Vec::<u8>::new());
        let mut output = Vec::<u8>::new();
        let summary = run_with_io(&cfg, &mut input, &mut output).expect("movie playback succeeds");
        assert_eq!(summary.frames_stepped, 2);
        assert!(summary.final_scene_digest_hex.is_some());

        let text = String::from_utf8(output).expect("utf8 output");
        assert!(text.contains("scene_sha256="), "missing digest for {slug}");
        assert!(text.contains("step=2"), "missing step 2 for {slug}");
    }
}

#[test]
fn lower_flash_scene_handles_every_paint_instruction_and_depth_64() {
    let mut scene = PaintScene::new(400.0, 300.0);
    scene.background = "#102030".to_string();

    let pixels = PixelContainer::new(4, 4);
    let leaf_group = PaintInstruction::Group(PaintGroup {
        base: PaintBase::default(),
        transform: Some([1.0, 0.0, 0.0, 1.0, 10.0, 10.0]),
        opacity: Some(0.9),
        children: vec![
            PaintInstruction::Rect(PaintRect::filled(0.0, 0.0, 40.0, 30.0, "#ff0000")),
            PaintInstruction::Ellipse(PaintEllipse {
                base: PaintBase::default(),
                cx: 120.0,
                cy: 60.0,
                rx: 25.0,
                ry: 15.0,
                fill: Some("#00ff00".to_string()),
                stroke: None,
                stroke_width: None,
                stroke_dash: None,
                stroke_dash_offset: None,
            }),
            PaintInstruction::Line(PaintLine {
                base: PaintBase::default(),
                x1: 10.0,
                y1: 200.0,
                x2: 200.0,
                y2: 220.0,
                stroke: "#ffffff".to_string(),
                stroke_width: Some(2.0),
                stroke_cap: None,
                stroke_dash: None,
                stroke_dash_offset: None,
            }),
            PaintInstruction::Path(PaintPath {
                base: PaintBase::default(),
                commands: vec![
                    PathCommand::MoveTo { x: 200.0, y: 20.0 },
                    PathCommand::LineTo { x: 280.0, y: 20.0 },
                    PathCommand::QuadTo {
                        cx: 320.0,
                        cy: 60.0,
                        x: 280.0,
                        y: 100.0,
                    },
                    PathCommand::CubicTo {
                        cx1: 260.0,
                        cy1: 110.0,
                        cx2: 220.0,
                        cy2: 110.0,
                        x: 200.0,
                        y: 100.0,
                    },
                    PathCommand::ArcTo {
                        rx: 10.0,
                        ry: 10.0,
                        x_rotation: 0.0,
                        large_arc: false,
                        sweep: true,
                        x: 200.0,
                        y: 20.0,
                    },
                    PathCommand::Close,
                ],
                fill: Some("#0088ff".to_string()),
                fill_rule: None,
                stroke: None,
                stroke_width: None,
                stroke_cap: None,
                stroke_join: None,
                stroke_dash: None,
                stroke_dash_offset: None,
            }),
            PaintInstruction::Text(PaintText {
                base: PaintBase::default(),
                x: 20.0,
                y: 240.0,
                text: "HELLO".to_string(),
                font_ref: None,
                font_size: 12.0,
                fill: Some("#ffff00".to_string()),
                text_align: Some(TextAlign::Left),
            }),
            PaintInstruction::GlyphRun(PaintGlyphRun {
                base: PaintBase::default(),
                glyphs: vec![GlyphPosition {
                    glyph_id: 1,
                    x: 300.0,
                    y: 220.0,
                }],
                font_ref: "default".to_string(),
                font_size: 12.0,
                fill: Some("#ffffff".to_string()),
            }),
            PaintInstruction::Image(PaintImage {
                base: PaintBase::default(),
                x: 320.0,
                y: 150.0,
                width: 40.0,
                height: 40.0,
                src: ImageSrc::Pixels(pixels),
                opacity: None,
            }),
            PaintInstruction::Gradient(PaintGradient {
                base: PaintBase::default(),
                kind: GradientKind::Linear {
                    x1: 0.0,
                    y1: 0.0,
                    x2: 100.0,
                    y2: 0.0,
                },
                stops: vec![GradientStop {
                    offset: 0.0,
                    color: "#000000".to_string(),
                }],
            }),
        ],
    });

    let layered = PaintInstruction::Layer(PaintLayer {
        base: PaintBase::default(),
        children: vec![PaintInstruction::Clip(PaintClip {
            base: PaintBase::default(),
            x: 0.0,
            y: 0.0,
            width: 390.0,
            height: 290.0,
            path: None,
            children: vec![leaf_group],
        })],
        filters: None,
        blend_mode: None,
        opacity: None,
        transform: None,
    });
    scene.instructions.push(layered);

    let lowered = lower_flash_scene_to_ascii_scene(&scene, 80, 24).expect("lower succeeds");
    assert!(lowered
        .instructions
        .iter()
        .all(|instr| { matches!(instr, PaintInstruction::Rect(_) | PaintInstruction::Text(_)) }));
    let rendered = ascii_render(
        &lowered,
        AsciiOptions {
            scale_x: 1,
            scale_y: 1,
        },
    )
    .expect("paint_vm_ascii renders Rect+Text cleanly");
    assert!(rendered.contains("HELLO"));
    assert!(rendered.contains("FLASH 400x300"));

    // Depth == MAX_LOWER_DEPTH (64) must succeed
    let mut deep_node = PaintInstruction::Rect(PaintRect::filled(10.0, 10.0, 50.0, 50.0, "#fff"));
    for _ in 0..MAX_LOWER_DEPTH {
        deep_node = PaintInstruction::Group(PaintGroup {
            base: PaintBase::default(),
            children: vec![deep_node],
            transform: None,
            opacity: None,
        });
    }
    let mut deep_scene = PaintScene::new(100.0, 100.0);
    deep_scene.instructions.push(deep_node);
    let rendered_deep =
        render_ascii_frame(&deep_scene, 40, 12, Some("DEPTH=64")).expect("depth 64 allowed");
    assert!(rendered_deep.contains("DEPTH=64"));
}

#[test]
fn demo_and_verify_corpus_modes_complete_with_expected_artifacts() {
    let demo_cfg = parse_cli_args(["--demo"]).expect("demo cfg");
    let mut input = Cursor::new(Vec::<u8>::new());
    let mut demo_out = Vec::<u8>::new();
    let demo_summary = run_with_io(&demo_cfg, &mut input, &mut demo_out).expect("demo runs");
    assert_eq!(demo_summary.action, RunAction::Demo);
    assert!(demo_summary.frames_stepped >= 9);
    let demo_text = String::from_utf8(demo_out).expect("utf8");
    assert!(demo_text.contains("PLAY-FLASH DETERMINISTIC DEMO"));
    assert!(demo_text.contains("sum=42"));
    assert!(demo_text.contains("pcm_sha256="));
    assert!(demo_text.contains("patch=(+"));

    let verify_cfg = parse_cli_args(["--verify-corpus"]).expect("verify cfg");
    let mut verify_out = Vec::<u8>::new();
    let verify_summary =
        run_with_io(&verify_cfg, &mut input, &mut verify_out).expect("verify-corpus runs");
    assert_eq!(verify_summary.corpus_cases_verified, 6);
    assert_eq!(verify_summary.adversarial_cases_verified, 9);
    let verify_text = String::from_utf8(verify_out).expect("utf8");
    assert!(verify_text.contains("[PASS] corpus-01-shapes"));
    assert!(verify_text.contains("[PASS] corpus-06-streaming-audio"));
    assert!(verify_text.contains("[BLOCKED] adv-01-cwe409-decompression-bomb"));
    assert!(verify_text.contains("[BLOCKED] adv-09-cwe94-dangerous-uris"));
}

#[test]
fn scripted_buttons_security_audit_and_wcis_stream_round_trip() {
    let stream_guard = TempFileGuard::new("stream", "wcis");
    let stream_path = stream_guard.path.to_str().expect("temp path utf8");

    let cfg = parse_cli_args([
        "--movie",
        "buttons",
        "--mode",
        "headless",
        "--scripted",
        "step; move 80 70; click 80 70; step; key Enter; fscommand fullscreen true; fscommand exec cmd.exe; url https://example.com; url javascript:alert(1); quit",
        "--record-stream",
        stream_path,
    ])
    .expect("valid scripted + record-stream cfg");

    let mut input = Cursor::new(Vec::<u8>::new());
    let mut output = Vec::<u8>::new();
    let summary = run_with_io(&cfg, &mut input, &mut output).expect("scripted run succeeds");
    assert_eq!(summary.action, RunAction::Scripted);
    assert_eq!(summary.frames_stepped, 6);
    assert_eq!(summary.audit_event_count, 4);

    let out_str = String::from_utf8(output).expect("utf8");
    assert!(out_str.contains("FsCommandHandled"));
    assert!(out_str.contains("FsCommandExecBlocked"));
    assert!(out_str.contains("UriAllowed"));
    assert!(out_str.contains("UriBlocked"));

    // Verify the recorded WCIS file directly via UI11b
    let raw_stream = fs::read(&stream_guard.path).expect("stream written");
    let decoded = decode_stream_from_bytes(&raw_stream).expect("valid WCIS stream");
    let verified = replay_stream_verify(&decoded).expect("WCIS stream verifies");
    assert_eq!(verified.frames_verified, 6);

    // Replay the recorded stream through the CLI runner
    let replay_cfg = parse_cli_args([
        "--movie",
        "buttons",
        "--mode",
        "headless",
        "--replay-stream",
        stream_path,
    ])
    .expect("valid replay cfg");
    let mut replay_out = Vec::<u8>::new();
    let replay_summary =
        run_with_io(&replay_cfg, &mut input, &mut replay_out).expect("replay succeeds");
    assert_eq!(replay_summary.action, RunAction::ReplayStream);
    assert_eq!(replay_summary.frames_stepped, 6);
}

#[test]
fn external_swf_audio_meter_and_window_mode_work() {
    let swf_guard = TempFileGuard::new("shapes", "swf");
    let shapes_bytes = CorpusRunner::runner_build_swf(CorpusId::Shapes).expect("build shapes swf");
    fs::write(&swf_guard.path, &shapes_bytes).expect("write temp swf");
    let swf_path_str = swf_guard.path.to_str().expect("utf8 path");

    // External --swf + --mode window
    let win_cfg = parse_cli_args([
        "--swf",
        swf_path_str,
        "--mode",
        "window",
        "--frames",
        "2",
        "--width",
        "60",
        "--height",
        "16",
    ])
    .expect("window mode cfg");
    assert_eq!(win_cfg.mode, ShellMode::Window);
    let mut input = Cursor::new(Vec::<u8>::new());
    let mut win_out = Vec::<u8>::new();
    let win_summary = run_with_io(&win_cfg, &mut input, &mut win_out).expect("window run ok");
    assert_eq!(win_summary.frames_stepped, 2);
    let win_text = String::from_utf8(win_out).expect("utf8");
    assert!(win_text.contains("WINDOW SESSION"));

    // --movie audio --audio-meter
    let audio_cfg = parse_cli_args([
        "--movie",
        "audio",
        "--frames",
        "3",
        "--audio-meter",
        "--fps",
        "24",
    ])
    .expect("audio meter cfg");
    let mut audio_out = Vec::<u8>::new();
    let audio_summary = run_with_io(&audio_cfg, &mut input, &mut audio_out).expect("audio ok");
    assert_eq!(audio_summary.frames_stepped, 3);
    let audio_text = String::from_utf8(audio_out).expect("utf8");
    assert!(audio_text.contains("audio ["));
    assert!(audio_text.contains("pcm_sha256="));

    // --mode window --movie audio --audio-meter --frames 2 must emit audio meter + pcm_sha256
    let win_audio_cfg = parse_cli_args([
        "--mode",
        "window",
        "--movie",
        "audio",
        "--audio-meter",
        "--frames",
        "2",
    ])
    .expect("window audio meter cfg");
    let mut win_audio_out = Vec::<u8>::new();
    let win_audio_summary =
        run_with_io(&win_audio_cfg, &mut input, &mut win_audio_out).expect("window audio ok");
    assert_eq!(win_audio_summary.frames_stepped, 2);
    let win_audio_text = String::from_utf8(win_audio_out).expect("utf8");
    assert!(win_audio_text.contains("WINDOW SESSION"));
    assert!(win_audio_text.contains("audio ["));
    assert!(win_audio_text.contains("pcm_sha256="));
}

#[test]
fn interactive_mode_and_broken_pipe_handling() {
    let cfg = parse_cli_args(["--mode", "headless"]).expect("interactive cfg");
    assert_eq!(cfg.action(), RunAction::Interactive);

    let mut input = Cursor::new(b"step\nmove 10 10\nquit\n".as_slice());
    let mut output = Vec::new();
    let summary = run_with_io(&cfg, &mut input, &mut output).expect("interactive exits on quit");
    assert_eq!(summary.frames_stepped, 3);
    let out_text = String::from_utf8(output).expect("utf8");
    assert!(out_text.contains("play-flash interactive"));

    // BrokenPipe on stdout writer must return ShellError::BrokenPipe cleanly
    let demo_cfg = parse_cli_args(["--demo"]).expect("demo");
    let mut pipe_writer = BrokenPipeWriter;
    let res = run_with_io(&demo_cfg, &mut Cursor::new(Vec::new()), &mut pipe_writer);
    assert_eq!(res, Err(ShellError::BrokenPipe));
}

#[test]
fn binary_cli_smoke_tests() {
    let bin = env!("CARGO_BIN_EXE_play-flash");

    let help_out = Command::new(bin)
        .arg("--help")
        .output()
        .expect("spawn --help");
    assert!(help_out.status.success());

    let shapes_out = Command::new(bin)
        .args(["--movie", "shapes", "--frames", "2"])
        .output()
        .expect("spawn --movie shapes");
    assert!(shapes_out.status.success());

    let bad_cli = Command::new(bin)
        .arg("--unknown-flag")
        .output()
        .expect("spawn invalid flag");
    assert_eq!(bad_cli.status.code(), Some(2));
}

#[test]
fn invalid_utf8_os_argument_returns_exit_2_semantics() {
    #[cfg(windows)]
    let bad_os = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[0xD800])
    };
    #[cfg(unix)]
    let bad_os = {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(vec![0xFF, 0xFE])
    };

    assert_eq!(
        parse_cli_args_os([bad_os]),
        Err(play_flash::CliError::InvalidUtf8Argument)
    );
}

#[test]
fn direct_host_security_methods_surface_audit_events() {
    let swf = CorpusRunner::runner_build_swf(CorpusId::Shapes).expect("shapes swf");
    let mut host = FlashShellHost::from_swf_bytes(&swf, 24, false).expect("host");

    assert_eq!(
        host.dispatch_fscommand("exec", "calc.exe"),
        FsCommandOutcome::BlockedNoOp
    );
    assert_eq!(
        host.dispatch_fscommand("allowscale", "false"),
        FsCommandOutcome::HandledNoOp
    );
    assert_eq!(
        host.navigate_url("https://example.com/game", "_blank")
            .as_deref(),
        Ok("https://example.com/game")
    );
    assert!(host.navigate_url("javascript:alert(1)", "_self").is_err());

    let kinds: Vec<SecurityAuditKind> = host.audit_events().iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            SecurityAuditKind::FsCommandExecBlocked,
            SecurityAuditKind::FsCommandHandled,
            SecurityAuditKind::UriAllowed,
            SecurityAuditKind::UriBlocked,
        ]
    );
}
