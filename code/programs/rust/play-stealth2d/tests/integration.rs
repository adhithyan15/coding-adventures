//! Integration tests for `play-stealth2d` (`ITEM-39`).

#![forbid(unsafe_code)]

use game_asset_pack::AssetKind;
use game_grid_nav::{NavAlgorithm, NavCoord, NavOutcome, Topology};
use game_input_frame::{ActionFrame, InputState, PlayerId};
use game_render_list::{decode as decode_grl1, encode as encode_grl1, DrawCommand, RenderList};
use game_replay_checkpoint::{decode_replay_into, encode_replay_into, ReplayLog};
use lighting2d_visibility::{CellOpacity, VisibilityState};
use particles2d_pool::{EmitterSpec, OverflowPolicy, ParticlePool, Q8_ONE};
use play_stealth2d::{
    allocate_framebuffer, asset_path, build_canonical_gap1_wire, decode_and_verify_gap1_wire,
    help_text, load_stage_from_pack, load_verified_gap1_pack, parse_cli_args_os,
    rasterize_finalized_frame, run_stealth_session, run_with_window_backend, verify_gap1_assets,
    verify_replay_roundtrip, version_text, CellKind, CliAction, EntityKind, GameStatus,
    PresentationMode, RunMode, SpawnKind, StealthAnimBank, StealthAssets, StealthConfig,
    StealthHost, StealthWorld, ALL_ASSET_PATHS, BTN_RIGHT, BTN_SMOKE, MAX_DEMO_FRAMES,
    MAX_NAV_EXPANSIONS, MAX_RENDER_LIST_CLIP_DEPTH, MAX_RENDER_LIST_COMMANDS, STAGE_CELLS,
    VIEWPORT_HEIGHT_PX, VIEWPORT_WIDTH_PX,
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
        "mock-stealth2d"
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
        "--stage",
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
        "--verify-assets",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(args).expect("valid args");
    assert_eq!(
        action,
        CliAction::Run(StealthConfig {
            stage: 2,
            seed: 777,
            refresh_rate: RefreshRate::Hz120,
            frames: 240,
            mode: PresentationMode::Headless,
            run_mode: RunMode::Demo,
            verify_replay: true,
            verify_render_list: true,
            verify_assets: true,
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
    assert!(help_text().contains("play-stealth2d"));
    assert!(version_text().contains("0.1.0"));
}

#[test]
fn gap1_asset_pack_roundtrip_and_path_lookups_verify() {
    let wire = build_canonical_gap1_wire().expect("build GAP1");
    let pack = decode_and_verify_gap1_wire(&wire).expect("decode GAP1");
    verify_gap1_assets(&pack).expect("verify assets");

    assert_eq!(pack.len(), ALL_ASSET_PATHS.len());
    for path in ALL_ASSET_PATHS {
        let entry = pack.get_by_path(path).expect("path exists");
        assert!(!pack.payload_of(entry).is_empty());
    }
    assert_eq!(
        pack.get_by_path(asset_path::STAGE_1)
            .expect("stage 1")
            .kind(),
        AssetKind::LevelData
    );
    assert_eq!(
        pack.get_by_path(asset_path::BG_TILES)
            .expect("bg tiles")
            .kind(),
        AssetKind::Tilemap
    );
    assert_eq!(
        pack.get_by_path(asset_path::SPRITE_SHEET)
            .expect("sprites")
            .kind(),
        AssetKind::SpriteSheet
    );

    let s1 = load_stage_from_pack(&pack, 1).expect("stage 1");
    let s2 = load_stage_from_pack(&pack, 2).expect("stage 2");
    let s3 = load_stage_from_pack(&pack, 3).expect("stage 3");
    assert_eq!(s1.name, "Lantern Vault");
    assert_eq!(s2.name, "Shadow Cistern");
    assert_eq!(s3.name, "Obsidian Treasury");
    assert!(s2
        .spawns
        .iter()
        .any(|s| s.kind == SpawnKind::LanternSentinel));
    assert!(s3.spawns.iter().any(|s| s.kind == SpawnKind::LootGem));

    let assets = StealthAssets::load_from_pack(&pack).expect("load graphics from GAP1");
    assert_eq!(assets.bg_palettes.len(), 3);
    assert_eq!(assets.sprite_palettes.len(), 5);
}

#[test]
fn lighting2d_fov_fog_of_war_torchlight_and_smoke_opacity_work() {
    let pack = load_verified_gap1_pack().expect("pack");
    let bank = StealthAnimBank::build().expect("bank");
    let mut world = StealthWorld::new(1, 42, &pack, &bank).expect("world");
    let mut sfx = arcade_sfx::SfxBank::<4>::empty(44_100).expect("sfx");

    let start_tile = world.player_tile();
    assert_eq!(
        world
            .player_fov
            .visibility(i32::from(start_tile.x), i32::from(start_tile.y))
            .expect("vis"),
        VisibilityState::Visible
    );
    // Distant far-right corner starts Unexplored behind stone walls.
    assert_eq!(
        world.player_fov.visibility(22, 14).expect("far corner"),
        VisibilityState::Unexplored
    );
    // Torch tile (3, 1) has high dynamic light intensity, while unlit corner is dimmer.
    let torch_light = world.player_fov.light_level(3, 1).expect("torch light");
    let dim_light = world.player_fov.light_level(1, 13).expect("dim light");
    assert!(torch_light > dim_light);

    // Move right a few steps and verify previously seen tiles transition to Explored!
    let move_right = ActionFrame {
        tick: 0,
        player_id: PlayerId::new(0),
        held_buttons: 1_u64 << BTN_RIGHT,
        pressed_buttons: 1_u64 << BTN_RIGHT,
        released_buttons: 0,
        axes: [0; 16],
    };
    for _ in 0..30 {
        world
            .step_tick(&move_right, &bank, &mut sfx, &pack)
            .expect("step right");
    }
    let has_explored = world
        .player_fov
        .visibility_states()
        .contains(&VisibilityState::Explored);
    assert!(
        has_explored,
        "moving should leave Explored fog-of-war tiles"
    );

    // Deploy a Smoke Bomb and verify smoke tiles become CellOpacity::Opaque and emit particles!
    let smoke_action = ActionFrame {
        tick: 30,
        player_id: PlayerId::new(0),
        held_buttons: 1_u64 << BTN_SMOKE,
        pressed_buttons: 1_u64 << BTN_SMOKE,
        released_buttons: 0,
        axes: [0; 16],
    };
    let smoke_before = world.smoke_bombs;
    world
        .step_tick(&smoke_action, &bank, &mut sfx, &pack)
        .expect("deploy smoke");
    assert_eq!(world.smoke_bombs, smoke_before - 1);
    assert_eq!(world.smoke_clouds.len(), 1);
    assert!(world.particles.live_count() >= 20);

    let pt = world.player_tile();
    assert!(world.is_tile_smoked(pt));
    assert_eq!(
        world
            .guard_los
            .opacity(i32::from(pt.x), i32::from(pt.y))
            .expect("smoke opacity"),
        CellOpacity::Opaque
    );
}

#[test]
fn particles2d_pool_embers_and_bursts_emit_fill_rects_into_render_list() {
    let pack = load_verified_gap1_pack().expect("pack");
    let bank = StealthAnimBank::build().expect("bank");
    let mut world = StealthWorld::new(1, 7, &pack, &bank).expect("world");
    let mut sfx = arcade_sfx::SfxBank::<4>::empty(44_100).expect("sfx");

    let idle = ActionFrame {
        tick: 0,
        player_id: PlayerId::new(0),
        held_buttons: 0,
        pressed_buttons: 0,
        released_buttons: 0,
        axes: [0; 16],
    };
    for _ in 0..12 {
        world
            .step_tick(&idle, &bank, &mut sfx, &pack)
            .expect("step");
    }
    assert!(world.particles.live_count() > 0);
    let digest_a = world.particles.state_digest();

    let mut list =
        RenderList::new(MAX_RENDER_LIST_COMMANDS, MAX_RENDER_LIST_CLIP_DEPTH).expect("list");
    let frame = world.emit_render_list(&mut list, &bank).expect("emit");
    let particle_rects = frame
        .items()
        .iter()
        .filter(|it| {
            it.key.layer == play_stealth2d::LAYER_PARTICLES
                && matches!(it.command, DrawCommand::FillRect { .. })
        })
        .count();
    assert!(
        particle_rects > 0,
        "torch embers in FOV must emit DrawCommand::FillRect into LAYER_PARTICLES"
    );

    // Independent ParticlePool determinism check.
    let mut pool = ParticlePool::new(64, OverflowPolicy::OverwriteOldest).expect("pool");
    let spec = EmitterSpec {
        origin_x_q8: 16 * Q8_ONE,
        origin_y_q8: 16 * Q8_ONE,
        count: 10,
        speed_min_q8: Q8_ONE / 2,
        speed_max_q8: Q8_ONE,
        gravity_y_q8: -4,
        drag_shift: 2,
        ttl_min: 8,
        ttl_max: 14,
        size_px: 2,
        color_start_rgba: 0xFFD0_40FF,
        color_end_rgba: 0xFF40_1000,
        kind: 1,
        spread_mask: 0xFF,
    };
    pool.emit_burst(&spec, 99).expect("burst");
    pool.step(-4, 2).expect("step");
    assert_eq!(pool.live_count(), 10);
    assert_ne!(digest_a, [0_u8; 32]);
}

#[test]
fn demo_clears_all_three_stages_and_verifies_grc1_grl1_and_gap1() {
    let cfg = StealthConfig {
        stage: 1,
        seed: 2026,
        refresh_rate: RefreshRate::Hz60,
        frames: 3_000,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: true,
        verify_render_list: true,
        verify_assets: true,
    };

    let mut reader = Cursor::new(Vec::<u8>::new());
    let mut writer = Vec::new();
    let summary = run_stealth_session(&cfg, &mut reader, &mut writer).expect("demo heist");
    assert_eq!(summary.start_stage, 1);
    assert_eq!(summary.final_stage, 3);
    assert_eq!(summary.status, GameStatus::Victory);
    assert!(summary.replay_verified);
    assert!(summary.render_list_verified);
    assert!(summary.assets_verified);
    assert!(summary.rewinds_performed >= 1);
    assert_eq!(summary.loot_collected, 10);
    assert!(summary.score > 3_000);
    assert!(summary.hp.0 > 0);
    assert!(summary.render_commands > 10);

    let report = String::from_utf8(writer).expect("utf8");
    assert!(report.contains("render_hash="));
    assert!(report.contains("state_hash="));
    assert!(report.contains("pack_hash="));
    assert!(report.contains("replay_verified=true"));
    assert!(report.contains("render_list_verified=true"));
    assert!(report.contains("assets_verified=true"));
}

#[test]
fn grl1_render_list_roundtrip_and_host_rasterizer_parity() {
    let pack = load_verified_gap1_pack().expect("pack");
    let bank = StealthAnimBank::build().expect("bank");
    let assets = StealthAssets::load_from_pack(&pack).expect("assets");
    // Stage 2 has cistern water, laser beams, torches, lantern sentinel, and patrol guards!
    let mut world = StealthWorld::new(2, 99, &pack, &bank).expect("stage2");
    let mut sfx = arcade_sfx::SfxBank::<4>::empty(44_100).expect("sfx");
    let smoke_action = ActionFrame {
        tick: 0,
        player_id: PlayerId::new(0),
        held_buttons: 1_u64 << BTN_SMOKE,
        pressed_buttons: 1_u64 << BTN_SMOKE,
        released_buttons: 0,
        axes: [0; 16],
    };
    world
        .step_tick(&smoke_action, &bank, &mut sfx, &pack)
        .expect("step smoke");
    let idle = ActionFrame {
        tick: 1,
        player_id: PlayerId::new(0),
        held_buttons: 0,
        pressed_buttons: 0,
        released_buttons: 0,
        axes: [0; 16],
    };
    for _ in 0..10 {
        world
            .step_tick(&idle, &bank, &mut sfx, &pack)
            .expect("step");
    }

    let mut list_a =
        RenderList::new(MAX_RENDER_LIST_COMMANDS, MAX_RENDER_LIST_CLIP_DEPTH).expect("list_a");
    let frame_a = world
        .emit_render_list(&mut list_a, &bank)
        .expect("emit render list");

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

    let mut wire = vec![0_u8; frame_a.wire_len()];
    let written = encode_grl1(&frame_a, &mut wire).expect("encode GRL1");
    let mut list_b =
        RenderList::new(MAX_RENDER_LIST_COMMANDS, MAX_RENDER_LIST_CLIP_DEPTH).expect("list_b");
    let frame_b = decode_grl1(&wire[..written], &mut list_b).expect("decode GRL1");

    assert_eq!(frame_a.digest(), frame_b.digest());
    assert_eq!(frame_a.items(), frame_b.items());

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
fn grc1_replay_roundtrip_produces_bit_identical_hashes_across_stages_and_rates() {
    for stage in 1..=3_u8 {
        for rate in [RefreshRate::Hz60, RefreshRate::Hz120, RefreshRate::Hz240] {
            let cfg = StealthConfig {
                stage,
                seed: 42 + u64::from(stage),
                refresh_rate: rate,
                frames: 120,
                mode: PresentationMode::Headless,
                run_mode: RunMode::Demo,
                verify_replay: true,
                verify_render_list: true,
                verify_assets: true,
            };

            let mut in_a = Cursor::new(Vec::<u8>::new());
            let mut out_a = Vec::new();
            let sum_a = run_stealth_session(&cfg, &mut in_a, &mut out_a).expect("run a");

            let mut in_b = Cursor::new(Vec::<u8>::new());
            let mut out_b = Vec::new();
            let sum_b = run_stealth_session(&cfg, &mut in_b, &mut out_b).expect("run b");

            assert_eq!(sum_a, sum_b);
            assert_eq!(out_a, out_b);
            assert!(sum_a.replay_verified);
            assert!(sum_a.render_list_verified);
            assert!(sum_a.assets_verified);
            assert_ne!(sum_a.fb_hash, 0);
            assert_ne!(sum_a.audio_hash, 0);
        }
    }
}

#[test]
fn checkpoint_rewind_restores_exact_sha256_state() {
    let mut host = StealthHost::new(1, 2026, RefreshRate::Hz60, 128, true).expect("host");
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
fn stage2_cistern_cost_influences_astar_and_stage3_loads_sentinels() {
    let pack = load_verified_gap1_pack().expect("pack");
    let bank = StealthAnimBank::build().expect("bank");
    let mut world2 = StealthWorld::new(2, 1, &pack, &bank).expect("stage2");

    let start = NavCoord::new(6, 2);
    let goal = NavCoord::new(17, 2);
    let mut path = [NavCoord::new(0, 0); STAGE_CELLS];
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
        NavOutcome::Found { path_len, .. } => assert!(path_len >= 10),
        other => panic!("expected path on stage 2, got {other:?}"),
    }
    assert_eq!(world2.cell_at(NavCoord::new(7, 2)), Some(CellKind::Cistern));

    let world3 = StealthWorld::new(3, 1, &pack, &bank).expect("stage3");
    assert!(world3
        .kinds
        .iter()
        .any(|&(_, k)| k == EntityKind::LanternSentinel));
}

#[test]
fn ascii_and_scripted_and_window_modes_work_end_to_end() {
    let ascii_cfg = StealthConfig {
        stage: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: 30,
        mode: PresentationMode::Ascii,
        run_mode: RunMode::Demo,
        verify_replay: false,
        verify_render_list: true,
        verify_assets: true,
    };
    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let sum1 = run_stealth_session(&ascii_cfg, &mut r1, &mut w1).expect("ascii");
    let ascii = sum1.final_ascii.expect("ascii board");
    assert!(ascii.contains('@'));
    assert!(ascii.contains('#'));

    let script = b"RIGHT\nAIM 32 0\nSTEP 12\nSMOKE\nDASH\nREWIND\nQUIT\n";
    let script_cfg = StealthConfig {
        stage: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: MAX_DEMO_FRAMES,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        verify_replay: true,
        verify_render_list: true,
        verify_assets: true,
    };
    let mut r2 = Cursor::new(&script[..]);
    let mut w2 = Vec::new();
    let sum2 = run_stealth_session(&script_cfg, &mut r2, &mut w2).expect("scripted");
    assert!(sum2.replay_verified);
    assert!(sum2.render_list_verified);
    assert!(sum2.assets_verified);
    assert_eq!(sum2.rewinds_performed, 1);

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
    let win_cfg = StealthConfig {
        stage: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: 20,
        mode: PresentationMode::Window,
        run_mode: RunMode::Interactive,
        verify_replay: false,
        verify_render_list: true,
        verify_assets: true,
    };
    let mut w3 = Vec::new();
    let sum3 = run_with_window_backend(&win_cfg, &mut backend, &mut w3).expect("window");
    assert_eq!(sum3.frames_rendered, 4);
    assert_eq!(sum3.presentation, PresentationMode::Window);
    assert!(backend.created_titles[0].contains("play-stealth2d"));
}

#[test]
fn manual_grc1_encode_decode_verify_roundtrip() {
    let cfg = StealthConfig {
        stage: 1,
        seed: 55,
        refresh_rate: RefreshRate::Hz60,
        frames: 40,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: true,
        verify_render_list: true,
        verify_assets: true,
    };
    let mut host = StealthHost::new(cfg.stage, cfg.seed, cfg.refresh_rate, 64, true).expect("host");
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
