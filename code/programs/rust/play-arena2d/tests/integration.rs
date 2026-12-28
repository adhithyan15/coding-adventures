//! Integration tests for `play-arena2d` (`ITEM-35`).

#![forbid(unsafe_code)]

use game_grid_nav::{NavAlgorithm, NavCoord, NavOutcome, Topology};
use game_input_frame::{InputState, PlayerId};
use game_render_list::{decode as decode_grl1, encode as encode_grl1, DrawCommand, RenderList};
use game_replay_checkpoint::{decode_replay_into, encode_replay_into, ReplayLog};
use play_arena2d::{
    allocate_framebuffer, help_text, load_wave_layout, parse_cli_args_os,
    rasterize_finalized_frame, run_arena_session, run_with_window_backend, verify_replay_roundtrip,
    version_text, ArenaAnimBank, ArenaAssets, ArenaConfig, ArenaHost, ArenaWorld, CellKind,
    CliAction, EntityKind, GameStatus, PresentationMode, RunMode, SpawnKind, ARENA_CELLS,
    BTN_RIGHT, MAX_DEMO_FRAMES, MAX_NAV_EXPANSIONS, MAX_RENDER_LIST_CLIP_DEPTH,
    MAX_RENDER_LIST_COMMANDS, VIEWPORT_HEIGHT_PX, VIEWPORT_WIDTH_PX,
};
use sprite_oam::OamTable;
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::io::Cursor;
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
    titles: RefCell<Vec<String>>,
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
        self.titles.borrow_mut().push(title.to_string());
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
        "mock-arena2d"
    }

    fn create_window(&mut self, attributes: WindowAttributes) -> Result<Self::Window, WindowError> {
        self.created_titles.push(attributes.title.clone());
        Ok(MockWindow {
            id: WindowId(1),
            logical_size: attributes.initial_size,
            physical_size: attributes.initial_size.to_physical(1.0)?,
            redraw_count: Cell::new(0),
            titles: RefCell::new(vec![attributes.title]),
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

#[test]
fn cli_parses_all_supported_flags() {
    let args = [
        "--mode",
        "headless",
        "--wave",
        "2",
        "--frames",
        "240",
        "--seed",
        "777",
        "--hz",
        "120",
        "--demo",
        "--verify-replay",
        "--verify-render-list",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(args).expect("valid args");
    assert_eq!(
        action,
        CliAction::Run(ArenaConfig {
            wave: 2,
            seed: 777,
            refresh_rate: RefreshRate::Hz120,
            frames: 240,
            mode: PresentationMode::Headless,
            run_mode: RunMode::Demo,
            verify_replay: true,
            verify_render_list: true,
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
    assert!(help_text().contains("play-arena2d"));
    assert!(version_text().contains("0.1.0"));
}

#[test]
fn demo_clears_all_three_waves_and_verifies_grc1_and_grl1() {
    let cfg = ArenaConfig {
        wave: 1,
        seed: 2026,
        refresh_rate: RefreshRate::Hz60,
        frames: 2_400,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: true,
        verify_render_list: true,
    };

    let mut reader = Cursor::new(Vec::<u8>::new());
    let mut writer = Vec::new();
    let summary = run_arena_session(&cfg, &mut reader, &mut writer).expect("demo campaign");
    assert_eq!(summary.start_wave, 1);
    assert_eq!(summary.final_wave, 3);
    assert_eq!(summary.status, GameStatus::Victory);
    assert!(summary.replay_verified);
    assert!(summary.render_list_verified);
    assert!(summary.rewinds_performed >= 1);
    assert!(summary.enemies_defeated >= 10);
    assert!(summary.score > 2_000);
    assert!(summary.hp.0 > 0);
    assert!(summary.render_commands > 10);

    let report = String::from_utf8(writer).expect("utf8");
    assert!(report.contains("render_hash="));
    assert!(report.contains("state_hash="));
    assert!(report.contains("replay_verified=true"));
    assert!(report.contains("render_list_verified=true"));
}

#[test]
fn grl1_render_list_roundtrip_and_host_rasterizer_parity() {
    let bank = ArenaAnimBank::build().expect("bank");
    let assets = ArenaAssets::build().expect("assets");
    // Wave 2 includes coolant, hazard, dashers, and sniper laser telegraph lines!
    let mut world = ArenaWorld::new(2, 99, &bank).expect("wave2");
    let mut sfx = arcade_sfx::SfxBank::<4>::empty(44_100).expect("sfx");
    let idle = game_input_frame::ActionFrame {
        tick: 0,
        player_id: PlayerId::new(0),
        held_buttons: 1_u64 << play_arena2d::BTN_FIRE,
        pressed_buttons: 1_u64 << play_arena2d::BTN_FIRE,
        released_buttons: 0,
        axes: [0; 16],
    };
    for _ in 0..35 {
        world.step_tick(&idle, &bank, &mut sfx).expect("step");
    }

    let mut list_a =
        RenderList::new(MAX_RENDER_LIST_COMMANDS, MAX_RENDER_LIST_CLIP_DEPTH).expect("list_a");
    let frame_a = world
        .emit_render_list(&mut list_a, &bank)
        .expect("emit render list");

    // Verify all command families are emitted cleanly: Clear, TileSpan, Sprite, Line, PushClip, PopClip, FillRect.
    let mut has_clear = false;
    let mut has_tile = false;
    let mut has_sprite = false;
    let mut has_line = false;
    let mut has_clip = false;
    let mut has_fill = false;
    for item in frame_a.items() {
        match item.command {
            DrawCommand::Clear { .. } => has_clear = true,
            DrawCommand::TileSpan { .. } => has_tile = true,
            DrawCommand::Sprite { .. } => has_sprite = true,
            DrawCommand::Line { .. } => has_line = true,
            DrawCommand::PushClip { .. } => has_clip = true,
            DrawCommand::FillRect { .. } => has_fill = true,
            DrawCommand::PopClip => {}
        }
    }
    assert!(has_clear && has_tile && has_sprite && has_line && has_clip && has_fill);

    // Encode to GRL1 wire and decode into a separate RenderList.
    let mut wire = vec![0_u8; frame_a.wire_len()];
    let written = encode_grl1(&frame_a, &mut wire).expect("encode GRL1");
    let mut list_b =
        RenderList::new(MAX_RENDER_LIST_COMMANDS, MAX_RENDER_LIST_CLIP_DEPTH).expect("list_b");
    let frame_b = decode_grl1(&wire[..written], &mut list_b).expect("decode GRL1");

    assert_eq!(frame_a.digest(), frame_b.digest());
    assert_eq!(frame_a.items(), frame_b.items());

    // Rasterize both frames independently and assert bit-identical framebuffers.
    let mut oam_a = OamTable::blank_table();
    let mut oam_b = OamTable::blank_table();
    let mut fb_a =
        allocate_framebuffer(u32::from(VIEWPORT_WIDTH_PX), u32::from(VIEWPORT_HEIGHT_PX))
            .expect("fb_a");
    let mut fb_b =
        allocate_framebuffer(u32::from(VIEWPORT_WIDTH_PX), u32::from(VIEWPORT_HEIGHT_PX))
            .expect("fb_b");

    let (hash_a, sprites_a) =
        rasterize_finalized_frame(&frame_a, &assets, &mut oam_a, &mut fb_a).expect("rast a");
    let (hash_b, sprites_b) =
        rasterize_finalized_frame(&frame_b, &assets, &mut oam_b, &mut fb_b).expect("rast b");

    assert_eq!(hash_a, hash_b);
    assert_eq!(sprites_a, sprites_b);
    assert_eq!(fb_a.data, fb_b.data);
}

#[test]
fn grc1_replay_roundtrip_produces_bit_identical_hashes_across_waves_and_rates() {
    for wave in 1..=3_u8 {
        for rate in [RefreshRate::Hz60, RefreshRate::Hz120, RefreshRate::Hz240] {
            let cfg = ArenaConfig {
                wave,
                seed: 42 + u64::from(wave),
                refresh_rate: rate,
                frames: 120,
                mode: PresentationMode::Headless,
                run_mode: RunMode::Demo,
                verify_replay: true,
                verify_render_list: true,
            };

            let mut in_a = Cursor::new(Vec::<u8>::new());
            let mut out_a = Vec::new();
            let sum_a = run_arena_session(&cfg, &mut in_a, &mut out_a).expect("run a");

            let mut in_b = Cursor::new(Vec::<u8>::new());
            let mut out_b = Vec::new();
            let sum_b = run_arena_session(&cfg, &mut in_b, &mut out_b).expect("run b");

            assert_eq!(sum_a, sum_b);
            assert_eq!(out_a, out_b);
            assert!(sum_a.replay_verified);
            assert!(sum_a.render_list_verified);
            assert_ne!(sum_a.fb_hash, 0);
            assert_ne!(sum_a.audio_hash, 0);
        }
    }
}

#[test]
fn checkpoint_rewind_restores_exact_sha256_state() {
    let mut host = ArenaHost::new(1, 2026, RefreshRate::Hz60, 128, true).expect("host");
    let move_right = InputState {
        player_id: PlayerId::new(0),
        held_buttons: 1_u64 << BTN_RIGHT,
        axes: [0; 16],
    };

    for _ in 0..20 {
        host.step_with_input_state(move_right.clone(), false)
            .expect("step");
    }
    let sha_at_20 = host.world().state_sha256().expect("sha20");
    let tick_at_20 = host.world().sim_tick;
    let pos_at_20 = host
        .world()
        .bodies
        .get(host.world().player_id)
        .expect("player")
        .x;

    for _ in 0..8 {
        host.step_with_input_state(move_right.clone(), false)
            .expect("step");
    }
    assert_ne!(host.world().state_sha256().expect("sha28"), sha_at_20);

    host.perform_rewind().expect("rewind");
    assert_eq!(host.world().sim_tick, tick_at_20);
    assert_eq!(
        host.world()
            .bodies
            .get(host.world().player_id)
            .expect("player")
            .x,
        pos_at_20
    );
    assert_eq!(host.world().state_sha256().expect("sha_after"), sha_at_20);
}

#[test]
fn wave2_coolant_cost_influences_astar_and_wave3_spawns_boss() {
    let bank = ArenaAnimBank::build().expect("bank");
    let mut world2 = ArenaWorld::new(2, 1, &bank).expect("wave2");

    let start = NavCoord::new(8, 3);
    let goal = NavCoord::new(14, 3);
    let mut path = [NavCoord::new(0, 0); ARENA_CELLS];
    let outcome = world2
        .nav
        .find_path_into(
            start,
            goal,
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_NAV_EXPANSIONS,
            &mut world2.nav_scratch,
            &mut path,
        )
        .expect("astar");
    match outcome {
        NavOutcome::Found {
            path_len,
            total_cost,
            ..
        } => {
            assert!(path_len >= 7);
            // Detouring north around the coolant pool (cost=4) beats wading straight through.
            assert!(total_cost < 180);
        }
        other => panic!("expected path on wave 2, got {other:?}"),
    }

    let layout3 = load_wave_layout(3).expect("layout3");
    assert!(layout3.spawns.iter().any(|s| s.kind == SpawnKind::Boss));
    assert_eq!(world2.cell_at(NavCoord::new(9, 3)), Some(CellKind::Coolant));
    let world3 = ArenaWorld::new(3, 1, &bank).expect("wave3");
    assert!(world3.kinds.iter().any(|&(_, k)| k == EntityKind::Boss));
}

#[test]
fn ascii_and_scripted_and_window_modes_work_end_to_end() {
    // 1. ASCII mode
    let ascii_cfg = ArenaConfig {
        wave: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: 25,
        mode: PresentationMode::Ascii,
        run_mode: RunMode::Demo,
        verify_replay: false,
        verify_render_list: true,
    };
    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let sum1 = run_arena_session(&ascii_cfg, &mut r1, &mut w1).expect("ascii");
    let ascii = sum1.final_ascii.expect("ascii board");
    assert!(ascii.contains('@'));
    assert!(ascii.contains('#'));

    // 2. Scripted mode with AIM, FIRE, DASH, STEP, REWIND, QUIT
    let script = b"RIGHT\nAIM 32 0\nSTEP 12\nDASH\nFIRE\nREWIND\nQUIT\n";
    let script_cfg = ArenaConfig {
        wave: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: MAX_DEMO_FRAMES,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        verify_replay: true,
        verify_render_list: true,
    };
    let mut r2 = Cursor::new(&script[..]);
    let mut w2 = Vec::new();
    let sum2 = run_arena_session(&script_cfg, &mut r2, &mut w2).expect("scripted");
    assert!(sum2.replay_verified);
    assert!(sum2.render_list_verified);
    assert_eq!(sum2.rewinds_performed, 1);

    // 3. Window mode with MockBackend + pointer aim + primary fire + live HUD title bar
    let win_id = WindowId(1);
    let mods = ModifiersState::default();
    let batches = vec![
        vec![WindowEvent::PointerMoved {
            window_id: win_id,
            x: 240.0,
            y: 90.0,
        }],
        vec![WindowEvent::PointerButton {
            window_id: win_id,
            button: PointerButton::Primary,
            state: ElementState::Pressed,
        }],
        vec![WindowEvent::Key {
            window_id: win_id,
            key: Key::Named(NamedKey::Tab),
            state: ElementState::Pressed,
            modifiers: mods,
            text: None,
        }],
        vec![WindowEvent::CloseRequested { window_id: win_id }],
    ];
    let mut backend = MockBackend::new(batches);
    let win_cfg = ArenaConfig {
        wave: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: 20,
        mode: PresentationMode::Window,
        run_mode: RunMode::Interactive,
        verify_replay: false,
        verify_render_list: true,
    };
    let mut w3 = Vec::new();
    let sum3 = run_with_window_backend(&win_cfg, &mut backend, &mut w3).expect("window");
    assert_eq!(sum3.frames_rendered, 4);
    assert_eq!(sum3.presentation, PresentationMode::Window);
    assert!(backend.created_titles[0].contains("play-arena2d"));
}

#[test]
fn manual_grc1_encode_decode_verify_roundtrip() {
    let cfg = ArenaConfig {
        wave: 1,
        seed: 55,
        refresh_rate: RefreshRate::Hz60,
        frames: 40,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: true,
        verify_render_list: true,
    };
    let mut host = ArenaHost::new(cfg.wave, cfg.seed, cfg.refresh_rate, 64, true).expect("host");
    for i in 0..cfg.frames {
        host.step_with_window_events(&[], u64::from(i) * 16_666_667, true, false)
            .expect("step");
    }
    verify_replay_roundtrip(&host, &cfg).expect("manual roundtrip");

    let size = host.replay_log().encoded_size().expect("size");
    let mut wire = vec![0_u8; size];
    let written = encode_replay_into(host.replay_log(), &mut wire).expect("encode");
    let mut decoded =
        ReplayLog::new(*host.replay_log().header(), host.replay_log().capacity()).expect("log");
    decode_replay_into(&wire[..written], &mut decoded).expect("decode");
    assert_eq!(decoded.len(), host.replay_log().len());
}
