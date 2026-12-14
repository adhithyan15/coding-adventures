//! Integration tests for `play-gba` (Playable Shell 7).

#![forbid(unsafe_code)]

use play_gba::{
    build_demo_rom, compute_gba_header_checksum, help_text, parse_cli_args_os, parse_pad_mask,
    run_gba_demo_showcase, run_gba_session, run_with_io, run_with_window_backend, version_text,
    CliAction, DemoRomKind, GbaCartridge, GbaCliConfig, GbaShellHost, PresentationMode, RomSource,
    RunMode, GBA_BTN_A, GBA_BTN_B, GBA_BTN_DOWN, GBA_BTN_L, GBA_BTN_LEFT, GBA_BTN_R, GBA_BTN_RIGHT,
    GBA_BTN_SELECT, GBA_BTN_START, GBA_BTN_UP, HEADER_CHECKSUM_ADDR, HEADER_FIXED_UNIT_ADDR,
    MIN_GBA_ROM_BYTES,
};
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
        "mock-gba-window"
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
    p.push(format!("play_gba_integ_{tag}_{}.{ext}", std::process::id()));
    p
}

#[test]
fn host_stack_size_is_within_8kib() {
    assert!(
        std::mem::size_of::<GbaShellHost>() <= 8_192,
        "GbaShellHost size {} exceeded 8192 bytes",
        std::mem::size_of::<GbaShellHost>()
    );
}

#[test]
fn cli_parses_all_supported_options() {
    let args = [
        "--rom",
        "dma-directsound",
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
        "--audio-meter",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(args).expect("valid args");
    assert_eq!(
        action,
        CliAction::Run(GbaCliConfig {
            rom_source: RomSource::BuiltIn(DemoRomKind::DmaDirectSound),
            mode: PresentationMode::Headless,
            run_mode: RunMode::Run,
            frames: 12,
            sample_rate_hz: 48_000,
            width: 100,
            height: 32,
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
    assert!(help_text().contains("play-gba"));
    assert!(version_text().contains("0.1.0"));
}

#[test]
fn all_three_demo_roms_are_deterministic_and_active() {
    for kind in DemoRomKind::all() {
        let cfg = GbaCliConfig {
            rom_source: RomSource::BuiltIn(kind),
            mode: PresentationMode::Ascii,
            run_mode: RunMode::Run,
            frames: 4,
            sample_rate_hz: 32_768,
            width: 80,
            height: 24,
            scripted: None,
            record_stream: None,
            replay_stream: None,
            audio_meter: true,
        };

        let mut in_a = Cursor::new(Vec::<u8>::new());
        let mut out_a = Vec::new();
        let sum_a = run_gba_session(&cfg, &mut in_a, &mut out_a).expect("run a");

        let mut in_b = Cursor::new(Vec::<u8>::new());
        let mut out_b = Vec::new();
        let sum_b = run_gba_session(&cfg, &mut in_b, &mut out_b).expect("run b");

        assert_eq!(sum_a, sum_b, "determinism failed for {kind}");
        assert_eq!(out_a, out_b);
        assert_eq!(sum_a.frames_rendered, 4);
        assert!(sum_a.vblank_count >= 3, "expected VBlank IRQs for {kind}");
        assert!(sum_a.audio_samples_mixed > 0, "expected audio for {kind}");
        if kind != DemoRomKind::SpriteMover {
            assert!(
                sum_a.audio_peak > 0.0,
                "expected non-silent audio peak for {kind}"
            );
        }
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
fn dma_directsound_uses_dma_and_bldy_and_demo_showcases_all_three() {
    let bytes = build_demo_rom(DemoRomKind::DmaDirectSound).expect("rom");
    let cart = GbaCartridge::from_rom(&bytes).expect("cart");
    let mut host = GbaShellHost::new("dma-directsound", cart, 32_768, None).expect("host");

    host.step_gba_frame_with_keys(0).expect("frame 0");
    let s1 = host
        .summary(RunMode::Run, PresentationMode::Headless, 80, 24, true, None)
        .expect("sum 1");
    host.step_gba_frame_with_keys(0).expect("frame 1");
    host.step_gba_frame_with_keys(0).expect("frame 2");
    let s3 = host
        .summary(RunMode::Run, PresentationMode::Headless, 80, 24, true, None)
        .expect("sum 3");

    assert!(
        s3.dma_bytes > 38_400,
        "dma-directsound must perform DMA3 VRAM blit + DMA1 FIFO A refills, got {} bytes",
        s3.dma_bytes
    );
    assert!(s3.audio_peak > 0.0, "DirectSound FIFO A must emit audio");
    assert_ne!(
        s1.frame_sha256, s3.frame_sha256,
        "BLDY brightness fade must animate framebuffer across frames"
    );

    // --demo showcases all 3 ROMs
    let demo_cfg = GbaCliConfig {
        run_mode: RunMode::Demo,
        mode: PresentationMode::Ascii,
        frames: 2,
        audio_meter: true,
        ..GbaCliConfig::default()
    };
    let mut demo_out = Vec::new();
    let summaries = run_gba_demo_showcase(&demo_cfg, &mut demo_out).expect("demo showcase");
    assert_eq!(summaries.len(), 3);
    assert_eq!(summaries[0].rom_label, "mode3-bars");
    assert_eq!(summaries[1].rom_label, "sprite-mover");
    assert_eq!(summaries[2].rom_label, "dma-directsound");
    assert_ne!(summaries[0].frame_sha256, summaries[1].frame_sha256);
    assert_ne!(summaries[1].frame_sha256, summaries[2].frame_sha256);

    let out_str = String::from_utf8(demo_out).expect("utf8");
    assert!(out_str.contains("rom=mode3-bars"));
    assert!(out_str.contains("rom=sprite-mover"));
    assert!(out_str.contains("rom=dma-directsound"));
}

#[test]
fn sprite_mover_moves_oam_sprite_and_plays_sfx_on_keyinput() {
    let bytes = build_demo_rom(DemoRomKind::SpriteMover).expect("rom");

    let cart_idle = GbaCartridge::from_rom(&bytes).expect("cart");
    let mut host_idle = GbaShellHost::new("sprite-mover", cart_idle, 32_768, None).expect("idle");
    for _ in 0..4 {
        host_idle.step_gba_frame_with_keys(0).expect("step idle");
    }
    let idle_sum = host_idle
        .summary(RunMode::Run, PresentationMode::Headless, 80, 24, true, None)
        .expect("sum idle");

    let cart_move = GbaCartridge::from_rom(&bytes).expect("cart");
    let mut host_move = GbaShellHost::new("sprite-mover", cart_move, 32_768, None).expect("move");
    for _ in 0..4 {
        host_move
            .step_gba_frame_with_keys(GBA_BTN_RIGHT | GBA_BTN_DOWN | GBA_BTN_A)
            .expect("step move");
    }
    let move_sum = host_move
        .summary(RunMode::Run, PresentationMode::Headless, 80, 24, true, None)
        .expect("sum move");

    assert_ne!(
        idle_sum.frame_sha256, move_sum.frame_sha256,
        "KEYINPUT must visibly move OAM sprite 0 on screen"
    );
    assert_ne!(
        idle_sum.audio_sha256, move_sum.audio_sha256,
        "A button press must trigger DMG CH1 SFX"
    );
    assert!(move_sum.audio_peak > 0.0);

    // OAM slot 0 attr0 (Y) and attr1 (X) moved from initial (72, 112)
    let y_idle = host_idle.bus().mem.sys.ppu.read_oam_u16(0).expect("oam y") & 0xFF;
    let x_idle = host_idle.bus().mem.sys.ppu.read_oam_u16(2).expect("oam x") & 0x1FF;
    let y_move = host_move.bus().mem.sys.ppu.read_oam_u16(0).expect("oam y") & 0xFF;
    let x_move = host_move.bus().mem.sys.ppu.read_oam_u16(2).expect("oam x") & 0x1FF;
    assert!(x_move > x_idle);
    assert!(y_move > y_idle);
}

#[test]
fn scripted_pad_press_release_reset_quit_and_wcis_replay_are_bit_exact() {
    let wcis_path = temp_file_path("scripted_replay", "wcis");
    let _ = std::fs::remove_file(&wcis_path);

    let script = "pad Right+A; step 2; press B; release A; step 2; reset; step 1; quit";
    let rec_cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::SpriteMover),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        frames: 8,
        sample_rate_hz: 32_768,
        width: 80,
        height: 24,
        scripted: Some(script.to_string()),
        record_stream: Some(wcis_path.clone()),
        replay_stream: None,
        audio_meter: true,
    };

    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let rec_sum = run_gba_session(&rec_cfg, &mut r1, &mut w1).expect("record");
    assert_eq!(rec_sum.frames_rendered, 5);
    assert!(rec_sum.stream_digest_fnv1a.is_some());

    // Verify pad_mask parser covers all 10 GBA buttons
    assert_eq!(
        parse_pad_mask("A+B+Sel+Start+U+D+Left+Right+L+R").expect("mask"),
        GBA_BTN_A
            | GBA_BTN_B
            | GBA_BTN_SELECT
            | GBA_BTN_START
            | GBA_BTN_UP
            | GBA_BTN_DOWN
            | GBA_BTN_LEFT
            | GBA_BTN_RIGHT
            | GBA_BTN_L
            | GBA_BTN_R
    );

    // Pure WCIS record -> replay parity (without mid-script reset)
    let script_no_reset = "pad Sel+Start+Right+A+L; step 2; press B+R; release A; step 2; quit";
    let wcis_path2 = temp_file_path("pure_replay", "wcis");
    let _ = std::fs::remove_file(&wcis_path2);
    let rec_cfg2 = GbaCliConfig {
        scripted: Some(script_no_reset.to_string()),
        record_stream: Some(wcis_path2.clone()),
        ..rec_cfg
    };
    let mut r2 = Cursor::new(Vec::<u8>::new());
    let mut w2 = Vec::new();
    let rec_sum2 = run_gba_session(&rec_cfg2, &mut r2, &mut w2).expect("record 2");

    let rep_cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::SpriteMover),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Replay,
        frames: 8,
        sample_rate_hz: 32_768,
        width: 80,
        height: 24,
        scripted: None,
        record_stream: None,
        replay_stream: Some(wcis_path2.clone()),
        audio_meter: true,
    };
    let mut r3 = Cursor::new(Vec::<u8>::new());
    let mut w3 = Vec::new();
    let rep_sum = run_gba_session(&rep_cfg, &mut r3, &mut w3).expect("replay");

    let _ = std::fs::remove_file(&wcis_path);
    let _ = std::fs::remove_file(&wcis_path2);

    assert_eq!(rep_sum.frames_rendered, rec_sum2.frames_rendered);
    assert_eq!(rep_sum.frame_sha256, rec_sum2.frame_sha256);
    assert_eq!(rep_sum.audio_sha256, rec_sum2.audio_sha256);
    assert_eq!(rep_sum.stream_digest_fnv1a, rec_sum2.stream_digest_fnv1a);

    // 0-frame WCIS stream record + replay edge case
    let wcis_zero = temp_file_path("zero_frames", "wcis");
    let _ = std::fs::remove_file(&wcis_zero);
    let zero_rec_cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::Mode3Bars),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        scripted: Some("quit".to_string()),
        record_stream: Some(wcis_zero.clone()),
        ..GbaCliConfig::default()
    };
    let mut rz1 = Cursor::new(Vec::<u8>::new());
    let mut wz1 = Vec::new();
    let z_rec = run_gba_session(&zero_rec_cfg, &mut rz1, &mut wz1).expect("0-frame record");
    assert_eq!(z_rec.frames_rendered, 0);

    let zero_rep_cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::Mode3Bars),
        mode: PresentationMode::Headless,
        run_mode: RunMode::Replay,
        replay_stream: Some(wcis_zero.clone()),
        ..GbaCliConfig::default()
    };
    let mut rz2 = Cursor::new(Vec::<u8>::new());
    let mut wz2 = Vec::new();
    let z_rep = run_gba_session(&zero_rep_cfg, &mut rz2, &mut wz2).expect("0-frame replay");
    let _ = std::fs::remove_file(&wcis_zero);
    assert_eq!(z_rep.frames_rendered, 0);
    assert_eq!(z_rep.frame_sha256, z_rec.frame_sha256);
}

#[test]
fn external_gba_file_matches_built_in_rom() {
    let rom_bytes = build_demo_rom(DemoRomKind::Mode3Bars).expect("rom bytes");
    let gba_path = temp_file_path("mode3_bars", "gba");
    std::fs::write(&gba_path, &rom_bytes).expect("write .gba");

    let builtin_cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::Mode3Bars),
        mode: PresentationMode::Headless,
        frames: 2,
        ..GbaCliConfig::default()
    };
    let ext_cfg = GbaCliConfig {
        rom_source: RomSource::ExternalGba(gba_path.clone()),
        mode: PresentationMode::Headless,
        frames: 2,
        ..GbaCliConfig::default()
    };

    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let sum_a = run_gba_session(&builtin_cfg, &mut r1, &mut w1).expect("builtin");

    let mut r2 = Cursor::new(Vec::<u8>::new());
    let mut w2 = Vec::new();
    let sum_b = run_gba_session(&ext_cfg, &mut r2, &mut w2).expect("external");
    let _ = std::fs::remove_file(&gba_path);

    assert_eq!(sum_a.frame_sha256, sum_b.frame_sha256);
    assert_eq!(sum_a.audio_sha256, sum_b.audio_sha256);
    assert_eq!(sum_a.master_cycles, sum_b.master_cycles);
}

#[test]
fn window_mode_maps_all_gba_keys_and_emits_audio_meter() {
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

    let cfg = GbaCliConfig {
        rom_source: RomSource::BuiltIn(DemoRomKind::DmaDirectSound),
        mode: PresentationMode::Window,
        run_mode: RunMode::Run,
        frames: 10,
        sample_rate_hz: 32_768,
        width: 80,
        height: 24,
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
        out_str.contains("audio-meter rate=32768Hz"),
        "window mode must emit audio-meter line: {out_str}"
    );
    assert!(out_str.contains("play-gba rom=dma-directsound"));

    let bytes = build_demo_rom(DemoRomKind::SpriteMover).expect("rom");
    let cart = GbaCartridge::from_rom(&bytes).expect("cart");
    let mut host = GbaShellHost::new("sprite-mover", cart, 32_768, None).expect("host");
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
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("l".to_string()),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
            WindowEvent::Key {
                window_id: id,
                key: Key::Character("r".to_string()),
                state: ElementState::Pressed,
                modifiers: shift_mods,
                text: None,
            },
        ],
        0,
    )
    .expect("step");
    assert_eq!(
        host.key_mask(),
        GBA_BTN_A
            | GBA_BTN_B
            | GBA_BTN_SELECT
            | GBA_BTN_START
            | GBA_BTN_UP
            | GBA_BTN_LEFT
            | GBA_BTN_L
            | GBA_BTN_R
    );

    let mut r = Cursor::new(Vec::<u8>::new());
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = run_with_io(
        [
            "--mode",
            "window",
            "--rom",
            "dma-directsound",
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

#[test]
fn ascii_renderer_bounds_and_cwe835_tight_loop_roms_complete_cleanly() {
    for (w, h) in [(16u16, 8u16), (160u16, 64u16)] {
        let cfg = GbaCliConfig {
            rom_source: RomSource::BuiltIn(DemoRomKind::Mode3Bars),
            mode: PresentationMode::Ascii,
            frames: 1,
            width: w,
            height: h,
            ..GbaCliConfig::default()
        };
        let mut r = Cursor::new(Vec::<u8>::new());
        let mut out = Vec::new();
        let sum = run_gba_session(&cfg, &mut r, &mut out).expect("ascii");
        let ascii = sum.final_ascii.expect("ascii");
        let lines: Vec<&str> = ascii.lines().collect();
        assert_eq!(lines.len(), h as usize);
        assert_eq!(lines[0].len(), w as usize);
    }

    // Tight infinite branch loop (`B .` at 0x0800_0000) must stay bounded (CWE-835)
    let mut loop_rom = vec![0u8; MIN_GBA_ROM_BYTES];
    loop_rom[0..4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes()); // B .
    loop_rom[HEADER_FIXED_UNIT_ADDR] = 0x96;
    loop_rom[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&loop_rom).expect("csum");
    let cart = GbaCartridge::from_rom(&loop_rom).expect("loop cart");
    let mut host = GbaShellHost::new("loop", cart, 32_768, None).expect("host");
    host.step_gba_frame_with_keys(0)
        .expect("bounded loop frame");
    assert_eq!(host.bus().mem.total_cycles(), 280_896);
}

#[test]
fn thumb_push_pop_preserves_non_contiguous_registers_and_pc() {
    let mut rom = vec![0u8; 0x100];
    // Entry B 0x0800_00C0
    rom[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes());
    rom[HEADER_FIXED_UNIT_ADDR] = 0x96;
    rom[HEADER_CHECKSUM_ADDR] = compute_gba_header_checksum(&rom).expect("csum");

    // 0x00C0: ADD R0, PC, #1; BX R0 (enter Thumb at 0x0800_00C8)
    rom[0xC0..0xC4].copy_from_slice(&0xE28F_0001u32.to_le_bytes());
    rom[0xC4..0xC8].copy_from_slice(&0xE12F_FF10u32.to_le_bytes());

    let thumb_words: [(usize, u16); 12] = [
        (0xC8, 0x2255), // MOV R2, #0x55
        (0xCA, 0x24AB), // MOV R4, #0xAB
        (0xCC, 0xF000), // BL prefix -> 0x00DC
        (0xCE, 0xF806), // BL suffix
        (0xD0, 0x2577), // MOV R5, #0x77
        (0xD2, 0xDF00), // SWI 0 (halt)
        (0xD4, 0x46C0), // NOP
        (0xD6, 0x46C0), // NOP
        (0xDC, 0xB514), // PUSH {R2, R4, LR}
        (0xDE, 0x2200), // MOV R2, #0
        (0xE0, 0x2400), // MOV R4, #0
        (0xE2, 0xBD14), // POP {R2, R4, PC}
    ];
    for (off, hw) in thumb_words {
        rom[off..off + 2].copy_from_slice(&hw.to_le_bytes());
    }

    let cart = GbaCartridge::from_rom(&rom).expect("thumb cart");
    let mut host = GbaShellHost::new("thumb-pop", cart, 32_768, None).expect("host");
    host.step_gba_frame_with_keys(0).expect("step");

    let st = host.bus().cpu_state();
    assert!(st.halted);
    assert_eq!(st.registers.common_r0_r7[2], 0x55);
    assert_eq!(st.registers.common_r0_r7[4], 0xAB);
    assert_eq!(st.registers.common_r0_r7[5], 0x77);
}
