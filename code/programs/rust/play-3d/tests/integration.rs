//! Integration tests for `play-3d` (`ITEM-23`).

#![forbid(unsafe_code)]

use play_3d::{
    allocate_framebuffer, help_text, help_text_for, parse_cli_args_os, parse_cli_args_os_for,
    run_shell_session, run_with_window_backend, version_text, version_text_for, BinaryKind,
    CliAction, FlightCamera, FlightScenario, GameTitle, LabyrinthRenderer, PresentationMode,
    RunMode, ShellConfig, ShellHost, MAX_DEMO_FRAMES,
};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use window_cadence_input::RefreshRate;
use window_core::{
    BrowserCanvasRenderTarget, ElementState, Key, LogicalSize, ModifiersState, NamedKey,
    PhysicalSize, PointerButton, RenderTarget, Window, WindowAttributes, WindowBackend,
    WindowError, WindowEvent, WindowId,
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
        "mock-play-3d"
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

fn temp_file_path(tag: &str, ext: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let pid = std::process::id();
    p.push(format!("play_3d_integ_{tag}_{pid}.{ext}"));
    p
}

#[test]
fn cli_parses_all_three_binaries_and_options() {
    let launcher_args = [
        "--game",
        "flight",
        "--seed",
        "77",
        "--terrain-seed",
        "99",
        "--hz",
        "120",
        "--frames",
        "150",
        "--width",
        "256",
        "--height",
        "192",
        "--scenario",
        "level",
        "--camera",
        "chase",
        "--mode",
        "ascii",
        "--demo",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(launcher_args).expect("valid launcher args");
    assert_eq!(
        action,
        CliAction::Run(ShellConfig {
            title: GameTitle::FlightSim,
            seed: 77,
            terrain_seed: 99,
            refresh_rate: RefreshRate::Hz120,
            frames: 150,
            width: 256,
            height: 192,
            renderer: LabyrinthRenderer::Raycast25d,
            scenario: FlightScenario::Level,
            camera: FlightCamera::Chase,
            mode: PresentationMode::Ascii,
            run_mode: RunMode::Demo,
            record_stream: None,
            replay_stream: None,
            record_fdr: None,
            replay_fdr: None,
        })
    );

    let lab_action = parse_cli_args_os_for(
        ["--renderer", "soft3d", "--demo"]
            .into_iter()
            .map(OsString::from),
        BinaryKind::Labyrinth3d,
    )
    .expect("valid labyrinth args");
    match lab_action {
        CliAction::Run(cfg) => {
            assert_eq!(cfg.title, GameTitle::Labyrinth3d);
            assert_eq!(cfg.renderer, LabyrinthRenderer::Soft3d);
        }
        other => panic!("unexpected action: {other:?}"),
    }

    let flt_action = parse_cli_args_os_for(
        ["--scenario", "runway", "--demo"]
            .into_iter()
            .map(OsString::from),
        BinaryKind::FlightSim,
    )
    .expect("valid flight args");
    match flt_action {
        CliAction::Run(cfg) => {
            assert_eq!(cfg.title, GameTitle::FlightSim);
            assert_eq!(cfg.scenario, FlightScenario::Runway);
        }
        other => panic!("unexpected action: {other:?}"),
    }

    assert_eq!(
        parse_cli_args_os([OsString::from("--help")]).expect("help"),
        CliAction::Help(BinaryKind::Launcher)
    );
    assert_eq!(
        parse_cli_args_os([OsString::from("-V")]).expect("version"),
        CliAction::Version(BinaryKind::Launcher)
    );
    assert!(help_text().contains("play-3d"));
    assert!(help_text_for(BinaryKind::Labyrinth3d).contains("play-labyrinth3d"));
    assert!(help_text_for(BinaryKind::FlightSim).contains("play-flight-sim"));
    assert!(version_text().contains("0.1.0"));
    assert!(version_text_for(BinaryKind::Labyrinth3d).contains("play-labyrinth3d"));
    assert!(version_text_for(BinaryKind::FlightSim).contains("play-flight-sim"));
}

#[test]
fn shell_host_stack_footprint_is_compact() {
    assert!(
        std::mem::size_of::<ShellHost>() <= 8_192,
        "ShellHost stack size {} bytes exceeds 8 KiB budget",
        std::mem::size_of::<ShellHost>()
    );
}

#[test]
fn labyrinth_demo_is_deterministic_across_renderers_and_cadences() {
    let renderers = [LabyrinthRenderer::Raycast25d, LabyrinthRenderer::Soft3d];
    let rates = [RefreshRate::Hz60, RefreshRate::Hz120, RefreshRate::Hz240];

    for rate in rates {
        let mut digests = Vec::new();
        for renderer in renderers {
            let mut cfg = ShellConfig::default_for(BinaryKind::Labyrinth3d);
            cfg.refresh_rate = rate;
            cfg.frames = 25;
            cfg.width = 160;
            cfg.height = 100;
            cfg.renderer = renderer;
            cfg.run_mode = RunMode::Demo;

            let mut in_a = Cursor::new(Vec::<u8>::new());
            let mut out_a = Vec::new();
            let sum_a = run_shell_session(&cfg, &mut in_a, &mut out_a).expect("run a");

            let mut in_b = Cursor::new(Vec::<u8>::new());
            let mut out_b = Vec::new();
            let sum_b = run_shell_session(&cfg, &mut in_b, &mut out_b).expect("run b");

            assert_eq!(sum_a, sum_b);
            assert_eq!(out_a, out_b);
            assert_eq!(sum_a.frames_rendered, 25);
            assert!(sum_a.sim_ticks > 0);
            assert_ne!(sum_a.final_framebuffer_digest, 0);
            digests.push(sum_a.final_framebuffer_digest);
        }
        assert_ne!(
            digests[0], digests[1],
            "Raycast25D and Software3D should emit distinct frame digests"
        );
    }
}

#[test]
fn flight_sim_demo_is_deterministic_across_scenarios_cameras_and_cadences() {
    let scenarios = [FlightScenario::Runway, FlightScenario::Level];
    let cameras = [FlightCamera::Cockpit, FlightCamera::Chase];
    let rates = [RefreshRate::Hz60, RefreshRate::Hz120, RefreshRate::Hz240];

    for scenario in scenarios {
        for camera in cameras {
            for rate in rates {
                let mut cfg = ShellConfig::default_for(BinaryKind::FlightSim);
                cfg.refresh_rate = rate;
                cfg.frames = 20;
                cfg.width = 160;
                cfg.height = 100;
                cfg.scenario = scenario;
                cfg.camera = camera;
                cfg.run_mode = RunMode::Demo;

                let mut in_a = Cursor::new(Vec::<u8>::new());
                let mut out_a = Vec::new();
                let sum_a = run_shell_session(&cfg, &mut in_a, &mut out_a).expect("flight a");

                let mut in_b = Cursor::new(Vec::<u8>::new());
                let mut out_b = Vec::new();
                let sum_b = run_shell_session(&cfg, &mut in_b, &mut out_b).expect("flight b");

                assert_eq!(sum_a, sum_b);
                assert_eq!(out_a, out_b);
                assert_eq!(sum_a.frames_rendered, 20);
                assert!(sum_a.sim_ticks > 0);
                assert_ne!(sum_a.final_framebuffer_digest, 0);
            }
        }
    }
}

#[test]
fn ascii_presentation_renders_labyrinth_and_flight_cockpit_hud() {
    for renderer in [LabyrinthRenderer::Raycast25d, LabyrinthRenderer::Soft3d] {
        let mut cfg = ShellConfig::default_for(BinaryKind::Labyrinth3d);
        cfg.frames = 10;
        cfg.width = 160;
        cfg.height = 100;
        cfg.renderer = renderer;
        cfg.mode = PresentationMode::Ascii;
        cfg.run_mode = RunMode::Demo;

        let mut reader = Cursor::new(Vec::<u8>::new());
        let mut writer = Vec::new();
        let sum = run_shell_session(&cfg, &mut reader, &mut writer).expect("labyrinth ascii");
        let ascii = sum.final_ascii.expect("ascii present");
        assert!(ascii.contains("LABYRINTH3D"));
    }

    for scenario in [FlightScenario::Runway, FlightScenario::Level] {
        let mut cfg = ShellConfig::default_for(BinaryKind::FlightSim);
        cfg.frames = 10;
        cfg.width = 320;
        cfg.height = 200;
        cfg.scenario = scenario;
        cfg.mode = PresentationMode::Ascii;
        cfg.run_mode = RunMode::Demo;

        let mut reader = Cursor::new(Vec::<u8>::new());
        let mut writer = Vec::new();
        let sum = run_shell_session(&cfg, &mut reader, &mut writer).expect("flight ascii");
        let ascii = sum.final_ascii.expect("ascii present");
        assert!(ascii.contains("FLIGHTSIM"));
        // Verify cockpit-hud-paint text labels survived lowering through paint-vm-ascii.
        assert!(
            ascii.contains("PFD+HUD") && ascii.contains("AOA") && ascii.contains("RA"),
            "expected cockpit-hud-paint PFD/HUD telemetry in ASCII output:\n{ascii}"
        );
    }
}

#[test]
fn scripted_mode_drives_labyrinth_and_flight_and_stops_on_quit() {
    let lab_script = b"FORWARD\nTURN_RIGHT\nACTION\nSTEP 10\nQUIT\n";
    let mut lab_cfg = ShellConfig::default_for(BinaryKind::Labyrinth3d);
    lab_cfg.frames = MAX_DEMO_FRAMES;
    lab_cfg.width = 128;
    lab_cfg.height = 96;
    lab_cfg.run_mode = RunMode::Scripted;

    let mut lab_in = Cursor::new(&lab_script[..]);
    let mut lab_out = Vec::new();
    let lab_sum = run_shell_session(&lab_cfg, &mut lab_in, &mut lab_out).expect("lab scripted");
    assert_eq!(lab_sum.frames_rendered, 14);
    assert_eq!(lab_sum.sim_ticks, 12);

    let flt_script = b"THROTTLE_UP\nSTEP 8\nBACKWARD\nFLAPS\nQUIT\n";
    let mut flt_cfg = ShellConfig::default_for(BinaryKind::FlightSim);
    flt_cfg.frames = MAX_DEMO_FRAMES;
    flt_cfg.width = 128;
    flt_cfg.height = 96;
    flt_cfg.run_mode = RunMode::Scripted;

    let mut flt_in = Cursor::new(&flt_script[..]);
    let mut flt_out = Vec::new();
    let flt_sum = run_shell_session(&flt_cfg, &mut flt_in, &mut flt_out).expect("flight scripted");
    assert_eq!(flt_sum.frames_rendered, 12);
    assert!(flt_sum.sim_ticks > 0);
}

#[test]
fn window_backend_session_drives_both_titles_and_handles_events() {
    let win_id = WindowId(1);
    let mods = ModifiersState::default();

    for (title, expected_name) in [
        (GameTitle::Labyrinth3d, "Labyrinth 3D"),
        (GameTitle::FlightSim, "6-DOF Flight Simulator"),
    ] {
        let batches = vec![
            vec![WindowEvent::Key {
                window_id: win_id,
                key: Key::Named(NamedKey::ArrowUp),
                state: ElementState::Pressed,
                modifiers: mods,
                text: None,
            }],
            vec![WindowEvent::PointerMoved {
                window_id: win_id,
                x: 80.0,
                y: 50.0,
            }],
            vec![WindowEvent::PointerButton {
                window_id: win_id,
                button: PointerButton::Primary,
                state: ElementState::Pressed,
            }],
            vec![WindowEvent::CloseRequested { window_id: win_id }],
        ];
        let mut backend = MockBackend::new(batches);
        let cfg = ShellConfig {
            title,
            width: 160,
            height: 100,
            frames: 20,
            mode: PresentationMode::Window,
            run_mode: RunMode::Interactive,
            ..ShellConfig::default()
        };

        let mut writer = Vec::new();
        let summary = run_with_window_backend(&cfg, &mut backend, &mut writer).expect("window run");
        assert_eq!(backend.created_titles, vec![expected_name.to_string()]);
        assert_eq!(summary.frames_rendered, 4);
        assert_eq!(summary.presentation, PresentationMode::Window);
    }
}

#[test]
fn wcis_record_and_replay_bit_exact_for_labyrinth_and_flight() {
    for (title, tag) in [
        (GameTitle::Labyrinth3d, "lab"),
        (GameTitle::FlightSim, "flt"),
    ] {
        let stream_path = temp_file_path(tag, "wcis");
        let _ = std::fs::remove_file(&stream_path);

        let script = b"FORWARD\nACTION\nSTEP 12\nTURN_RIGHT\nBACKWARD\n";
        let rec_cfg = ShellConfig {
            title,
            width: 160,
            height: 100,
            frames: 20,
            renderer: LabyrinthRenderer::Soft3d,
            run_mode: RunMode::Scripted,
            record_stream: Some(stream_path.clone()),
            ..ShellConfig::default()
        };

        let mut rec_in = Cursor::new(&script[..]);
        let mut rec_out = Vec::new();
        let rec_sum = run_shell_session(&rec_cfg, &mut rec_in, &mut rec_out).expect("record wcis");
        assert!(rec_sum.stream_digest_fnv1a.is_some());

        let mut rep_cfg = rec_cfg.clone();
        rep_cfg.record_stream = None;
        rep_cfg.replay_stream = Some(stream_path.clone());
        rep_cfg.run_mode = RunMode::ReplayStream;

        let mut rep_in = Cursor::new(Vec::<u8>::new());
        let mut rep_out = Vec::new();
        let rep_sum = run_shell_session(&rep_cfg, &mut rep_in, &mut rep_out).expect("replay wcis");
        let _ = std::fs::remove_file(&stream_path);

        assert_eq!(rec_sum.stream_digest_fnv1a, rep_sum.stream_digest_fnv1a);
        assert_eq!(
            rec_sum.final_framebuffer_digest,
            rep_sum.final_framebuffer_digest
        );
        assert_eq!(rec_sum.final_state_digest, rep_sum.final_state_digest);
        assert_eq!(rec_sum.game_status, rep_sum.game_status);
    }
}

#[test]
fn gfdr_black_box_record_and_replay_bit_exact_for_flight_sim() {
    for (scenario, tag) in [
        (FlightScenario::Runway, "rwy"),
        (FlightScenario::Level, "lvl"),
    ] {
        let fdr_path = temp_file_path(tag, "gfdr");
        let _ = std::fs::remove_file(&fdr_path);

        let mut rec_cfg = ShellConfig::default_for(BinaryKind::FlightSim);
        rec_cfg.width = 160;
        rec_cfg.height = 100;
        rec_cfg.frames = 25;
        rec_cfg.scenario = scenario;
        rec_cfg.run_mode = RunMode::Demo;
        rec_cfg.record_fdr = Some(fdr_path.clone());

        let mut rec_in = Cursor::new(Vec::<u8>::new());
        let mut rec_out = Vec::new();
        let rec_sum = run_shell_session(&rec_cfg, &mut rec_in, &mut rec_out).expect("record gfdr");
        assert!(rec_sum.fdr_digest_fnv1a.is_some());

        let mut rep_cfg = rec_cfg.clone();
        rep_cfg.record_fdr = None;
        rep_cfg.replay_fdr = Some(fdr_path.clone());
        rep_cfg.run_mode = RunMode::ReplayFdr;

        let mut rep_in = Cursor::new(Vec::<u8>::new());
        let mut rep_out = Vec::new();
        let rep_sum = run_shell_session(&rep_cfg, &mut rep_in, &mut rep_out).expect("replay gfdr");
        let _ = std::fs::remove_file(&fdr_path);

        assert_eq!(rec_sum.fdr_digest_fnv1a, rep_sum.fdr_digest_fnv1a);
        assert_eq!(rec_sum.final_state_digest, rep_sum.final_state_digest);
        assert_eq!(
            rec_sum.final_framebuffer_digest,
            rep_sum.final_framebuffer_digest
        );
        assert_eq!(rec_sum.sim_ticks, rep_sum.sim_ticks);
        assert_eq!(rec_sum.game_status, rep_sum.game_status);
    }
}

#[test]
fn all_three_binaries_execute_cli_cleanly() {
    for bin in [
        env!("CARGO_BIN_EXE_play-3d"),
        env!("CARGO_BIN_EXE_play-labyrinth3d"),
        env!("CARGO_BIN_EXE_play-flight-sim"),
    ] {
        let ver = Command::new(bin)
            .arg("--version")
            .output()
            .expect("spawn --version");
        assert_eq!(ver.status.code(), Some(0));

        let demo = Command::new(bin)
            .args(["--demo", "--frames", "5", "--mode", "headless"])
            .output()
            .expect("spawn --demo");
        assert_eq!(demo.status.code(), Some(0));
        let stdout = String::from_utf8_lossy(&demo.stdout);
        assert!(stdout.contains("play-3d game="));
    }

    let fb = allocate_framebuffer(64, 64).expect("fb");
    assert_eq!(fb.byte_count(), 64 * 64 * 4);
}
