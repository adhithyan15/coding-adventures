//! Integration tests for `play-arcade` (`ITEM-20`).

#![forbid(unsafe_code)]

use paint_instructions::{PaintInstruction, PaintRect, PaintScene};
use play_arcade::{
    allocate_framebuffer, help_text, parse_cli_args_os, rasterize_scene_into_framebuffer,
    run_arcade_session, run_with_window_backend, version_text, ArcadeConfig, ArcadeHost,
    ArcadeTitle, CliAction, PresentationMode, RunMode, MAX_DEMO_FRAMES,
};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::io::Cursor;
use std::path::PathBuf;
use window_cadence_input::RefreshRate;
use window_core::{
    BrowserCanvasRenderTarget, ElementState, Key, LogicalSize, ModifiersState, NamedKey,
    PhysicalSize, RenderTarget, Window, WindowAttributes, WindowBackend, WindowError, WindowEvent,
    WindowId,
};

#[derive(Debug, Clone)]
struct MockWindow {
    id: WindowId,
    logical_size: LogicalSize,
    physical_size: PhysicalSize,
    redraw_count: Cell<u32>,
    title: RefCell<String>,
}

impl Window for MockWindow {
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

struct MockBackend {
    scripted_batches: Vec<Vec<WindowEvent>>,
    cursor: usize,
    created_titles: Vec<String>,
}

impl MockBackend {
    fn new(scripted_batches: Vec<Vec<WindowEvent>>) -> Self {
        Self {
            scripted_batches,
            cursor: 0,
            created_titles: Vec::new(),
        }
    }
}

impl WindowBackend for MockBackend {
    type Window = MockWindow;

    fn backend_name(&self) -> &'static str {
        "mock-arcade"
    }

    fn create_window(&mut self, attributes: WindowAttributes) -> Result<Self::Window, WindowError> {
        self.created_titles.push(attributes.title.clone());
        Ok(MockWindow {
            id: WindowId(1),
            logical_size: attributes.initial_size,
            physical_size: attributes.initial_size.to_physical(1.0)?,
            redraw_count: Cell::new(0),
            title: RefCell::new(attributes.title),
        })
    }

    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        if self.cursor < self.scripted_batches.len() {
            let out = self.scripted_batches[self.cursor].clone();
            self.cursor += 1;
            Ok(out)
        } else {
            Ok(Vec::new())
        }
    }
}

fn temp_wcis_path(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let pid = std::process::id();
    p.push(format!("play_arcade_integ_{tag}_{pid}.wcis"));
    p
}

#[test]
fn cli_parses_all_supported_options() {
    let args = [
        "--game", "breakout", "--seed", "42", "--hz", "120", "--frames", "240", "--mode", "ascii",
        "--demo",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(args).expect("valid args");
    assert_eq!(
        action,
        CliAction::Run(ArcadeConfig {
            title: ArcadeTitle::Breakout,
            seed: 42,
            refresh_rate: RefreshRate::Hz120,
            frames: 240,
            mode: PresentationMode::Ascii,
            run_mode: RunMode::Demo,
            record_stream: None,
            replay_stream: None,
        })
    );

    assert_eq!(
        parse_cli_args_os([OsString::from("--help")]).expect("help"),
        CliAction::Help
    );
    assert_eq!(
        parse_cli_args_os([OsString::from("-V")]).expect("version"),
        CliAction::Version
    );
    assert!(help_text().contains("play-arcade"));
    assert!(version_text().contains("0.1.0"));
}

#[test]
fn demo_runs_are_deterministic_across_all_three_titles_and_cadences() {
    let titles = [
        ArcadeTitle::Pong,
        ArcadeTitle::Breakout,
        ArcadeTitle::MonsterRpg,
    ];
    let rates = [RefreshRate::Hz60, RefreshRate::Hz120, RefreshRate::Hz240];

    for title in titles {
        for rate in rates {
            let cfg = ArcadeConfig {
                title,
                seed: 1972,
                refresh_rate: rate,
                frames: 45,
                mode: PresentationMode::Headless,
                run_mode: RunMode::Demo,
                record_stream: None,
                replay_stream: None,
            };

            let mut in_a = Cursor::new(Vec::<u8>::new());
            let mut out_a = Vec::new();
            let sum_a = run_arcade_session(&cfg, &mut in_a, &mut out_a).expect("run a");

            let mut in_b = Cursor::new(Vec::<u8>::new());
            let mut out_b = Vec::new();
            let sum_b = run_arcade_session(&cfg, &mut in_b, &mut out_b).expect("run b");

            assert_eq!(sum_a, sum_b, "determinism failed for {title} @ {rate:?}");
            assert_eq!(sum_a.frames_rendered, 45);
            assert!(sum_a.sim_ticks > 0);
            assert!(sum_a.audio_samples_mixed > 0);
            assert!(sum_a.final_sprite_count > 0);
            assert_ne!(sum_a.final_framebuffer_digest, 0);
            assert_eq!(out_a, out_b);
        }
    }
}

#[test]
fn ascii_presentation_mode_renders_all_three_games() {
    for title in [
        ArcadeTitle::Pong,
        ArcadeTitle::Breakout,
        ArcadeTitle::MonsterRpg,
    ] {
        let cfg = ArcadeConfig {
            title,
            seed: 7,
            refresh_rate: RefreshRate::Hz60,
            frames: 15,
            mode: PresentationMode::Ascii,
            run_mode: RunMode::Demo,
            record_stream: None,
            replay_stream: None,
        };
        let mut reader = Cursor::new(Vec::<u8>::new());
        let mut writer = Vec::new();
        let summary = run_arcade_session(&cfg, &mut reader, &mut writer).expect("ascii run");
        let ascii = summary.final_ascii.expect("ascii output present");
        assert!(!ascii.is_empty());
        assert!(
            ascii.contains('\u{2588}'),
            "expected filled sprite blocks in ASCII output for {title}"
        );
    }
}

#[test]
fn scripted_mode_drives_simulation_and_stops_on_quit() {
    let script = b"UP\nUP\nSTEP 10\nP2_DOWN\nACTION\nQUIT\n";
    let cfg = ArcadeConfig {
        title: ArcadeTitle::Pong,
        seed: 99,
        refresh_rate: RefreshRate::Hz60,
        frames: MAX_DEMO_FRAMES,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        record_stream: None,
        replay_stream: None,
    };

    let mut reader = Cursor::new(&script[..]);
    let mut writer = Vec::new();
    let summary = run_arcade_session(&cfg, &mut reader, &mut writer).expect("scripted pong");
    assert_eq!(summary.frames_rendered, 15);
    assert_eq!(summary.sim_ticks, 13);
}

#[test]
fn window_backend_session_processes_keyboard_pointer_and_close_events() {
    let win_id = WindowId(1);
    let mods = ModifiersState::default();
    let batches = vec![
        vec![WindowEvent::Key {
            window_id: win_id,
            key: Key::Named(NamedKey::Space),
            state: ElementState::Pressed,
            modifiers: mods,
            text: None,
        }],
        vec![WindowEvent::PointerMoved {
            window_id: win_id,
            x: 120.0,
            y: 340.0,
        }],
        vec![WindowEvent::Key {
            window_id: win_id,
            key: Key::Named(NamedKey::ArrowRight),
            state: ElementState::Pressed,
            modifiers: mods,
            text: None,
        }],
        vec![WindowEvent::CloseRequested { window_id: win_id }],
    ];

    let mut backend = MockBackend::new(batches);
    let cfg = ArcadeConfig {
        title: ArcadeTitle::Breakout,
        seed: 123,
        refresh_rate: RefreshRate::Hz60,
        frames: 20,
        mode: PresentationMode::Window,
        run_mode: RunMode::Interactive,
        record_stream: None,
        replay_stream: None,
    };

    let mut writer = Vec::new();
    let summary = run_with_window_backend(&cfg, &mut backend, &mut writer).expect("window run");
    assert_eq!(backend.created_titles, vec!["Arcade Breakout".to_string()]);
    // Stopped early on CloseRequested at frame index 3 (4 frames rendered).
    assert_eq!(summary.frames_rendered, 4);
    assert_eq!(summary.presentation, PresentationMode::Window);
}

#[test]
fn wcis_record_and_replay_produce_bit_exact_results() {
    let stream_path = temp_wcis_path("roundtrip");
    let _ = std::fs::remove_file(&stream_path);

    let script = b"LEFT\nLEFT\nACTION\nSTEP 20\nRIGHT\nRIGHT\n";
    let record_cfg = ArcadeConfig {
        title: ArcadeTitle::Breakout,
        seed: 2026,
        refresh_rate: RefreshRate::Hz60,
        frames: 30,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        record_stream: Some(stream_path.clone()),
        replay_stream: None,
    };

    let mut rec_in = Cursor::new(&script[..]);
    let mut rec_out = Vec::new();
    let rec_summary = run_arcade_session(&record_cfg, &mut rec_in, &mut rec_out).expect("record");
    assert!(rec_summary.stream_digest_fnv1a.is_some());

    let replay_cfg = ArcadeConfig {
        title: ArcadeTitle::Breakout,
        seed: 2026,
        refresh_rate: RefreshRate::Hz60,
        frames: 30,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Replay,
        record_stream: None,
        replay_stream: Some(stream_path.clone()),
    };

    let mut rep_in = Cursor::new(Vec::<u8>::new());
    let mut rep_out = Vec::new();
    let rep_summary = run_arcade_session(&replay_cfg, &mut rep_in, &mut rep_out).expect("replay");

    let _ = std::fs::remove_file(&stream_path);

    assert_eq!(
        rec_summary.stream_digest_fnv1a,
        rep_summary.stream_digest_fnv1a
    );
    assert_eq!(
        rec_summary.final_framebuffer_digest,
        rep_summary.final_framebuffer_digest
    );
    assert_eq!(
        rec_summary.audio_digest_fnv1a,
        rep_summary.audio_digest_fnv1a
    );
    assert_eq!(rec_summary.game_status, rep_summary.game_status);
}

#[test]
fn framebuffer_and_pcm_audio_pipeline_render_expected_pixels_and_samples() {
    let mut host = ArcadeHost::new(ArcadeTitle::Pong, 55, RefreshRate::Hz60, None).expect("host");
    for i in 0..10_u64 {
        let now_ns = i * 16_666_667;
        host.step_with_window_events(&[], now_ns, true, false)
            .expect("step");
    }

    assert_eq!(host.framebuffer().width, 800);
    assert_eq!(host.framebuffer().height, 600);
    assert_eq!(host.framebuffer().byte_count(), 800 * 600 * 4);

    let pcm = host
        .audio()
        .last_mixed_pcm_audio(735)
        .expect("export pcm audio");
    assert_eq!(pcm.format().channel_count(), 1);
    assert_eq!(pcm.format().sample_rate_hz(), 44_100.0);

    // Direct scene rasterization sanity check.
    let mut fb = allocate_framebuffer(16, 16).expect("fb");
    let scene = PaintScene {
        width: 16.0,
        height: 16.0,
        background: "#102030".to_string(),
        instructions: vec![PaintInstruction::Rect(PaintRect::filled(
            2.0, 2.0, 4.0, 4.0, "#ff0080",
        ))],
        id: None,
        metadata: None,
    };
    let digest = rasterize_scene_into_framebuffer(&scene, &mut fb).expect("rasterize");
    assert_ne!(digest, 0);
    assert_eq!(fb.pixel_at(0, 0), (0x10, 0x20, 0x30, 255));
    assert_eq!(fb.pixel_at(3, 3), (0xff, 0x00, 0x80, 255));
}
