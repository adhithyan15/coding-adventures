//! Integration tests for `play-gameboy` (Playable Shell 6).

#![forbid(unsafe_code)]

use play_gameboy::{
    build_demo_rom, help_text, parse_cli_args_os, parse_pad_mask, run_gb_demo_showcase,
    run_gb_session, run_with_io, run_with_window_backend, version_text, CliAction, DemoRomKind,
    GbCliConfig, GbShellHost, PresentationMode, RomSource, RunMode, GB_BTN_A, GB_BTN_B,
    GB_BTN_DOWN, GB_BTN_LEFT, GB_BTN_RIGHT, GB_BTN_SELECT, GB_BTN_START, GB_BTN_UP,
};
use sim_gameboy_apu_mbc::{GameBoyCartridge, MbcKind};
use sim_gameboy_ppu::DmgPalettePreset;
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::io::Cursor;
use std::path::PathBuf;
use window_core::{
    BrowserCanvasRenderTarget, ElementState, Key, LogicalSize, ModifiersState, MountTarget,
    NamedKey, PhysicalSize, RenderTarget, Window, WindowAttributes, WindowBackend, WindowError,
    WindowEvent, WindowId,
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
            mount_target: MountTarget::Native,
            logical_size: self.logical_size,
            physical_size: self.physical_size,
            device_pixel_ratio: 1.0,
        })
    }
}

struct MockBackend {
    batches: Vec<Vec<WindowEvent>>,
    cursor: usize,
    created_titles: Vec<String>,
}

impl MockBackend {
    fn new(batches: Vec<Vec<WindowEvent>>) -> Self {
        Self {
            batches,
            cursor: 0,
            created_titles: Vec::new(),
        }
    }
}

impl WindowBackend for MockBackend {
    type Window = MockWindow;

    fn backend_name(&self) -> &'static str {
        "mock-gb-window"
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
        if self.cursor < self.batches.len() {
            let out = self.batches[self.cursor].clone();
            self.cursor += 1;
            Ok(out)
        } else {
            Ok(Vec::new())
        }
    }
}

fn temp_file_path(tag: &str, ext: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("play_gb_integ_{tag}_{}.{ext}", std::process::id()));
    p
}

#[test]
fn host_stack_size_is_within_8kib() {
    assert!(
        std::mem::size_of::<GbShellHost>() <= 8_192,
        "GbShellHost size {} exceeded 8192 bytes",
        std::mem::size_of::<GbShellHost>()
    );
}

#[test]
fn cli_parses_all_supported_options() {
    let args = [
        "--rom",
        "stat-raster",
        "--mode",
        "headless",
        "--frames",
        "12",
        "--sample-rate",
        "48000",
        "--width",
        "100",
        "--height",
        "32",
        "--palette",
        "grey",
        "--audio-meter",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(args).expect("valid args");
    assert_eq!(
        action,
        CliAction::Run(GbCliConfig {
            rom_source: RomSource::BuiltIn(DemoRomKind::StatRaster),
            mode: PresentationMode::Headless,
            run_mode: RunMode::Run,
            frames: 12,
            sample_rate_hz: 48_000,
            width: 100,
            height: 32,
            palette: DmgPalettePreset::DmgGrey,
            scripted: None,
            record_stream: None,
            replay_stream: None,
            audio_meter: true,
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
    assert!(help_text().contains("play-gameboy"));
    assert!(version_text().contains("0.1.0"));
}

#[test]
fn all_three_demo_roms_are_deterministic_and_active() {
    for (kind, expected_mbc) in [
        (DemoRomKind::Testcard, MbcKind::RomOnly),
        (DemoRomKind::SpriteMover, MbcKind::Mbc1),
        (DemoRomKind::StatRaster, MbcKind::Mbc5),
    ] {
        let cfg = GbCliConfig {
            rom_source: RomSource::BuiltIn(kind),
            mode: PresentationMode::Ascii,
            run_mode: RunMode::Run,
            frames: 4,
            sample_rate_hz: 44_100,
            width: 80,
            height: 24,
            palette: DmgPalettePreset::DmgGreen,
            scripted: None,
            record_stream: None,
            replay_stream: None,
            audio_meter: true,
        };

        let mut in_a = Cursor::new(Vec::<u8>::new());
        let mut out_a = Vec::new();
        let sum_a = run_gb_session(&cfg, &mut in_a, &mut out_a).expect("run a");

        let mut in_b = Cursor::new(Vec::<u8>::new());
        let mut out_b = Vec::new();
        let sum_b = run_gb_session(&cfg, &mut in_b, &mut out_b).expect("run b");

        assert_eq!(sum_a, sum_b, "determinism failed for {kind}");
        assert_eq!(out_a, out_b);
        assert_eq!(sum_a.mbc_kind, expected_mbc);
        assert_eq!(sum_a.frames_rendered, 4);
        assert!(sum_a.vblank_count >= 3, "expected VBlank IRQs for {kind}");
        assert!(sum_a.audio_samples_mixed > 0, "expected audio for {kind}");
        assert!(sum_a.audio_meter_line.is_some());

        let ascii = sum_a.final_ascii.as_deref().expect("ascii output");
        let lines: Vec<&str> = ascii.lines().collect();
        assert_eq!(lines.len(), 24, "expected 24 lines (23 art + 1 HUD)");
        let hud = lines[23];
        assert!(hud.contains(kind.slug()));
        assert!(hud.contains("f=4"));
    }
}

#[test]
fn stat_raster_fires_stat_and_timer_irqs_and_demo_showcases_all_three() {
    let cfg_stat = GbCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::StatRaster),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Run,
        frames: 3,
        ..GbCliConfig::default()
    };
    let mut r = Cursor::new(Vec::<u8>::new());
    let mut w = Vec::new();
    let sum_stat = run_gb_session(&cfg_stat, &mut r, &mut w).expect("stat-raster");
    assert!(
        sum_stat.stat_count >= 3,
        "stat-raster should dispatch STAT LYC=LY IRQs, got {}",
        sum_stat.stat_count
    );
    assert!(
        sum_stat.timer_count >= 10,
        "stat-raster should dispatch TIMA Timer IRQs, got {}",
        sum_stat.timer_count
    );
    assert!(sum_stat.audio_peak > 0.0, "stat-raster should emit audio");

    // --demo showcases all 3 ROMs
    let demo_cfg = GbCliConfig {
        run_mode: RunMode::Demo,
        mode: PresentationMode::Ascii,
        frames: 2,
        audio_meter: true,
        ..GbCliConfig::default()
    };
    let mut demo_out = Vec::new();
    let summaries = run_gb_demo_showcase(&demo_cfg, &mut demo_out).expect("demo showcase");
    assert_eq!(summaries.len(), 3);
    assert_eq!(summaries[0].rom_label, "testcard");
    assert_eq!(summaries[1].rom_label, "sprite-mover");
    assert_eq!(summaries[2].rom_label, "stat-raster");
    assert_ne!(summaries[0].frame_sha256, summaries[1].frame_sha256);
    assert_ne!(summaries[1].frame_sha256, summaries[2].frame_sha256);

    let out_str = String::from_utf8(demo_out).expect("utf8");
    assert!(out_str.contains("rom=testcard"));
    assert!(out_str.contains("rom=sprite-mover"));
    assert!(out_str.contains("rom=stat-raster"));
}

#[test]
fn sprite_mover_moves_oam_sprite_and_plays_sfx_on_joypad_input() {
    let bytes = build_demo_rom(DemoRomKind::SpriteMover).expect("rom");

    let cart_idle = GameBoyCartridge::from_rom(&bytes).expect("cart");
    let mut host_idle = GbShellHost::new(
        "sprite-mover",
        cart_idle,
        44_100,
        DmgPalettePreset::DmgGreen,
        None,
    )
    .expect("host idle");
    for _ in 0..4 {
        host_idle.step_gb_frame_with_pad(0).expect("step idle");
    }
    let idle_sum = host_idle
        .summary(RunMode::Run, PresentationMode::Headless, 80, 24, true, None)
        .expect("sum idle");

    let cart_move = GameBoyCartridge::from_rom(&bytes).expect("cart");
    let mut host_move = GbShellHost::new(
        "sprite-mover",
        cart_move,
        44_100,
        DmgPalettePreset::DmgGreen,
        None,
    )
    .expect("host move");
    for _ in 0..4 {
        host_move
            .step_gb_frame_with_pad(GB_BTN_RIGHT | GB_BTN_DOWN | GB_BTN_A)
            .expect("step move");
    }
    let move_sum = host_move
        .summary(RunMode::Run, PresentationMode::Headless, 80, 24, true, None)
        .expect("sum move");

    assert_ne!(
        idle_sum.frame_sha256, move_sum.frame_sha256,
        "Joypad input must visibly move sprite 0 on screen"
    );
    assert_ne!(
        idle_sum.audio_sha256, move_sum.audio_sha256,
        "A button press must trigger CH1 SFX"
    );
    assert!(move_sum.audio_peak > 0.0);
    // OAM Sprite 0 Y/X bytes ($FE00/$FE01) moved from initial (84, 84)
    let y_idle = host_idle.bus().ppu.ppu_read_oam_direct(0).expect("oam y");
    let x_idle = host_idle.bus().ppu.ppu_read_oam_direct(1).expect("oam x");
    let y_move = host_move.bus().ppu.ppu_read_oam_direct(0).expect("oam y");
    let x_move = host_move.bus().ppu.ppu_read_oam_direct(1).expect("oam x");
    assert!(x_move > x_idle);
    assert!(y_move > y_idle);
}

#[test]
fn scripted_pad_press_release_reset_quit_and_wcis_replay_are_bit_exact() {
    let wcis_path = temp_file_path("scripted_replay", "wcis");
    let _ = std::fs::remove_file(&wcis_path);

    let script = "pad Right+A; step 2; press B; release A; step 2; reset; step 1; quit";
    let rec_cfg = GbCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::SpriteMover),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        frames: 8,
        sample_rate_hz: 44_100,
        width: 80,
        height: 24,
        palette: DmgPalettePreset::DmgGreen,
        scripted: Some(script.to_string()),
        record_stream: Some(wcis_path.clone()),
        replay_stream: None,
        audio_meter: true,
    };

    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let rec_sum = run_gb_session(&rec_cfg, &mut r1, &mut w1).expect("record");
    assert_eq!(rec_sum.frames_rendered, 5);
    assert!(rec_sum.stream_digest_fnv1a.is_some());

    // Verify pad_mask parser covers all 8 DMG buttons
    assert_eq!(
        parse_pad_mask("A+B+Sel+Start+U+D+L+R").expect("mask"),
        GB_BTN_A
            | GB_BTN_B
            | GB_BTN_SELECT
            | GB_BTN_START
            | GB_BTN_UP
            | GB_BTN_DOWN
            | GB_BTN_LEFT
            | GB_BTN_RIGHT
    );

    // Pure WCIS record -> replay parity (without mid-script reset)
    let script_no_reset = "pad Right+A; step 2; press B; release A; step 2; quit";
    let wcis_path2 = temp_file_path("pure_replay", "wcis");
    let _ = std::fs::remove_file(&wcis_path2);
    let rec_cfg2 = GbCliConfig {
        scripted: Some(script_no_reset.to_string()),
        record_stream: Some(wcis_path2.clone()),
        ..rec_cfg
    };
    let mut r2 = Cursor::new(Vec::<u8>::new());
    let mut w2 = Vec::new();
    let rec_sum2 = run_gb_session(&rec_cfg2, &mut r2, &mut w2).expect("record 2");

    let rep_cfg = GbCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::SpriteMover),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Replay,
        frames: 8,
        sample_rate_hz: 44_100,
        width: 80,
        height: 24,
        palette: DmgPalettePreset::DmgGreen,
        scripted: None,
        record_stream: None,
        replay_stream: Some(wcis_path2.clone()),
        audio_meter: true,
    };
    let mut r3 = Cursor::new(Vec::<u8>::new());
    let mut w3 = Vec::new();
    let rep_sum = run_gb_session(&rep_cfg, &mut r3, &mut w3).expect("replay");

    let _ = std::fs::remove_file(&wcis_path);
    let _ = std::fs::remove_file(&wcis_path2);

    assert_eq!(rep_sum.frames_rendered, rec_sum2.frames_rendered);
    assert_eq!(rep_sum.frame_sha256, rec_sum2.frame_sha256);
    assert_eq!(rep_sum.audio_sha256, rec_sum2.audio_sha256);
    assert_eq!(rep_sum.stream_digest_fnv1a, rec_sum2.stream_digest_fnv1a);
}

#[test]
fn external_gb_file_matches_built_in_rom() {
    let rom_bytes = build_demo_rom(DemoRomKind::Testcard).expect("rom bytes");
    let gb_path = temp_file_path("testcard", "gb");
    std::fs::write(&gb_path, &rom_bytes).expect("write .gb");

    let builtin_cfg = GbCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::Testcard),
        mode: PresentationMode::Headless,
        frames: 2,
        ..GbCliConfig::default()
    };
    let ext_cfg = GbCliConfig {
        rom_source: RomSource::ExternalGb(gb_path.clone()),
        mode: PresentationMode::Headless,
        frames: 2,
        ..GbCliConfig::default()
    };

    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let sum_a = run_gb_session(&builtin_cfg, &mut r1, &mut w1).expect("builtin");

    let mut r2 = Cursor::new(Vec::<u8>::new());
    let mut w2 = Vec::new();
    let sum_b = run_gb_session(&ext_cfg, &mut r2, &mut w2).expect("external");
    let _ = std::fs::remove_file(&gb_path);

    assert_eq!(sum_a.frame_sha256, sum_b.frame_sha256);
    assert_eq!(sum_a.audio_sha256, sum_b.audio_sha256);
    assert_eq!(sum_a.t_cycles, sum_b.t_cycles);
}

#[test]
fn window_mode_maps_all_gb_keys_and_emits_audio_meter() {
    let id = WindowId(1);
    let shift_mods = ModifiersState {
        shift: true,
        control: false,
        alt: false,
        meta: false,
    };
    let no_mods = ModifiersState::default();

    let mut backend = MockBackend::new(vec![
        vec![
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("z".to_string()),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
            WindowEvent::Key {
                window_id: id,
                key: Key::Named(NamedKey::ArrowRight),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
        ],
        vec![WindowEvent::CloseRequested { window_id: id }],
    ]);

    let cfg = GbCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::StatRaster),
        mode: PresentationMode::Window,
        run_mode: RunMode::Run,
        frames: 10,
        sample_rate_hz: 44_100,
        width: 80,
        height: 24,
        palette: DmgPalettePreset::DmgGreen,
        scripted: None,
        record_stream: None,
        replay_stream: None,
        audio_meter: true,
    };

    let mut out = Vec::new();
    let summary = run_with_window_backend(&cfg, &mut backend, &mut out).expect("window run");
    assert_eq!(summary.frames_rendered, 2);
    assert_eq!(summary.presentation, PresentationMode::Window);
    let out_str = String::from_utf8(out).expect("utf8");
    assert!(
        out_str.contains("audio-meter rate=44100Hz"),
        "window mode must emit audio-meter line: {out_str}"
    );
    assert!(out_str.contains("play-gameboy rom=stat-raster"));

    let bytes = build_demo_rom(DemoRomKind::SpriteMover).expect("rom");
    let cart = GameBoyCartridge::from_rom(&bytes).expect("cart");
    let mut host = GbShellHost::new(
        "sprite-mover",
        cart,
        44_100,
        DmgPalettePreset::DmgGreen,
        None,
    )
    .expect("host");
    host.step_with_window_events(
        &[
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("z".to_string()),
                state: ElementState::Pressed,
                modifiers: no_mods,
                text: None,
            },
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("x".to_string()),
                state: ElementState::Pressed,
                modifiers: no_mods,
                text: None,
            },
            WindowEvent::Key {
                window_id: id,
                key: Key::Named(NamedKey::Enter),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("w".to_string()),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("a".to_string()),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
        ],
        0,
    )
    .expect("step");
    assert_eq!(
        host.pad_mask(),
        GB_BTN_A | GB_BTN_B | GB_BTN_SELECT | GB_BTN_START | GB_BTN_UP | GB_BTN_LEFT
    );

    let mut r = Cursor::new(Vec::<u8>::new());
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = run_with_io(
        [
            "--mode",
            "window",
            "--rom",
            "stat-raster",
            "--frames",
            "2",
            "--audio-meter",
        ]
        .into_iter()
        .map(OsString::from),
        &mut r,
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, 0);
    let stdout_s = String::from_utf8(stdout).expect("utf8");
    assert!(stdout_s.contains("audio-meter"));
}
