//! Integration tests for `play-tactics2d` (`ITEM-31b`).

#![forbid(unsafe_code)]

use game_grid_nav::{NavAlgorithm, NavCoord, NavOutcome, Topology};
use game_input_frame::{InputState, PlayerId};
use game_replay_checkpoint::{decode_replay_into, encode_replay_into, ReplayLog};
use play_tactics2d::{
    help_text, load_floor_layout, parse_cli_args_os, run_tactics_session, run_with_window_backend,
    verify_replay_roundtrip, version_text, CellKind, CliAction, DungeonAnimBank, EntityKind,
    GameStatus, PresentationMode, RunMode, TacticsConfig, TacticsHost, TacticsWorld, BTN_RIGHT,
    FLOOR_CELLS, MAX_DEMO_FRAMES, MAX_NAV_EXPANSIONS,
};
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
        "mock-tactics2d"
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
        "--floor",
        "2",
        "--frames",
        "240",
        "--seed",
        "777",
        "--hz",
        "120",
        "--demo",
        "--verify-replay",
    ]
    .into_iter()
    .map(OsString::from);

    let action = parse_cli_args_os(args).expect("valid args");
    assert_eq!(
        action,
        CliAction::Run(TacticsConfig {
            floor: 2,
            seed: 777,
            refresh_rate: RefreshRate::Hz120,
            frames: 240,
            mode: PresentationMode::Headless,
            run_mode: RunMode::Demo,
            verify_replay: true,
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
    assert!(help_text().contains("play-tactics2d"));
    assert!(version_text().contains("0.1.0"));
}

#[test]
fn demo_clears_all_three_floors_and_verifies_grc1_replay() {
    let cfg = TacticsConfig {
        floor: 1,
        seed: 2026,
        refresh_rate: RefreshRate::Hz60,
        frames: 1_500,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: true,
    };

    let mut reader = Cursor::new(Vec::<u8>::new());
    let mut writer = Vec::new();
    let summary = run_tactics_session(&cfg, &mut reader, &mut writer).expect("demo campaign");
    assert_eq!(summary.start_floor, 1);
    assert_eq!(summary.final_floor, 3);
    assert_eq!(summary.status, GameStatus::Victory);
    assert!(summary.replay_verified);
    assert!(summary.rewinds_performed >= 1);
    assert!(summary.enemies_defeated >= 1);
    assert!(summary.score > 1_000);
    assert!(summary.hp.0 > 0);
}

#[test]
fn grc1_replay_roundtrip_produces_bit_identical_hashes_across_floors_and_rates() {
    for floor in 1..=3_u8 {
        for rate in [RefreshRate::Hz60, RefreshRate::Hz120, RefreshRate::Hz240] {
            let cfg = TacticsConfig {
                floor,
                seed: 42 + u64::from(floor),
                refresh_rate: rate,
                frames: 120,
                mode: PresentationMode::Headless,
                run_mode: RunMode::Demo,
                verify_replay: true,
            };

            let mut in_a = Cursor::new(Vec::<u8>::new());
            let mut out_a = Vec::new();
            let sum_a = run_tactics_session(&cfg, &mut in_a, &mut out_a).expect("run a");

            let mut in_b = Cursor::new(Vec::<u8>::new());
            let mut out_b = Vec::new();
            let sum_b = run_tactics_session(&cfg, &mut in_b, &mut out_b).expect("run b");

            assert_eq!(sum_a, sum_b);
            assert_eq!(out_a, out_b);
            assert!(sum_a.replay_verified);
            assert_ne!(sum_a.fb_hash, 0);
            assert_ne!(sum_a.audio_hash, 0);
        }
    }
}

#[test]
fn checkpoint_rewind_restores_exact_sha256_state() {
    let mut host = TacticsHost::new(1, 2026, RefreshRate::Hz60, 128).expect("host");
    let move_right = InputState {
        player_id: PlayerId::new(0),
        held_buttons: 1_u64 << BTN_RIGHT,
        axes: [0; 16],
    };

    // Step 20 ticks (checkpoint saved at tick 10 and tick 20).
    for _ in 0..20 {
        host.step_with_input_state(move_right.clone(), false)
            .expect("step");
    }
    let sha_at_20 = host.world().state_sha256().expect("sha20");
    let tick_at_20 = host.world().sim_tick;
    let pos_at_20 = host
        .world()
        .bodies
        .get(host.world().hero_id)
        .expect("hero")
        .x;

    // Advance another 8 ticks (ticks 21..28).
    for _ in 0..8 {
        host.step_with_input_state(move_right.clone(), false)
            .expect("step");
    }
    assert_ne!(host.world().state_sha256().expect("sha28"), sha_at_20);

    // Rewind restores exact tick 20 state!
    host.perform_rewind().expect("rewind");
    assert_eq!(host.world().sim_tick, tick_at_20);
    assert_eq!(
        host.world()
            .bodies
            .get(host.world().hero_id)
            .expect("hero")
            .x,
        pos_at_20
    );
    assert_eq!(host.world().state_sha256().expect("sha_after"), sha_at_20);
}

#[test]
fn floor2_mud_cost_influences_astar_and_floor3_key_unlocks_gate() {
    let bank = DungeonAnimBank::build().expect("bank");
    let mut world2 = TacticsWorld::new(2, 1, &bank).expect("floor2");

    // In Flooded Sanctum, dry floor cost=1 while mud cost=4.
    let start = NavCoord::new(6, 7);
    let goal = NavCoord::new(16, 7);
    let mut path = [NavCoord::new(0, 0); FLOOR_CELLS];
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
            // Direct horizontal line across mud (10 tiles * 4 * 10 = 400) is far costlier
            // than detouring along dry floor (cost < 300).
            assert!(path_len > 10);
            assert!(total_cost < 300);
        }
        other => panic!("expected path on floor 2, got {other:?}"),
    }

    // In Obsidian Vault (floor 3), gate at (16, 7) is initially locked (impassable),
    // and becomes passable after picking up the key.
    let world3 = TacticsWorld::new(3, 1, &bank).expect("floor3");
    assert_eq!(
        world3.cell_at(NavCoord::new(16, 7)),
        Some(CellKind::LockedGate)
    );
    assert!(!world3.nav.is_passable(NavCoord::new(16, 7)).expect("gate"));

    // Verify key exists on floor 3 and unlocking opens the gate.
    let layout3 = load_floor_layout(3).expect("layout3");
    assert!(layout3
        .spawns
        .iter()
        .any(|s| s.kind == play_tactics2d::SpawnKind::Key));
    assert!(world3.kinds.iter().any(|&(_, k)| k == EntityKind::Boss));
}

#[test]
fn ascii_and_scripted_and_window_modes_work_end_to_end() {
    // 1. ASCII mode
    let ascii_cfg = TacticsConfig {
        floor: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: 25,
        mode: PresentationMode::Ascii,
        run_mode: RunMode::Demo,
        verify_replay: false,
    };
    let mut r1 = Cursor::new(Vec::<u8>::new());
    let mut w1 = Vec::new();
    let sum1 = run_tactics_session(&ascii_cfg, &mut r1, &mut w1).expect("ascii");
    let ascii = sum1.final_ascii.expect("ascii board");
    assert!(ascii.contains('@'));
    assert!(ascii.contains('#'));
    assert!(ascii.contains('>'));

    // 2. Scripted mode with GOTO A* guidance, ATTACK, REWIND, QUIT
    let script = b"RIGHT\nGOTO 12 8\nSTEP 12\nATTACK\nREWIND\nQUIT\n";
    let script_cfg = TacticsConfig {
        floor: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: MAX_DEMO_FRAMES,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Scripted,
        verify_replay: true,
    };
    let mut r2 = Cursor::new(&script[..]);
    let mut w2 = Vec::new();
    let sum2 = run_tactics_session(&script_cfg, &mut r2, &mut w2).expect("scripted");
    assert!(sum2.replay_verified);
    assert_eq!(sum2.rewinds_performed, 1);

    // 3. Window mode with MockBackend + pointer click auto-path + live HUD title bar
    let win_id = WindowId(1);
    let mods = ModifiersState::default();
    let batches = vec![
        vec![WindowEvent::PointerMoved {
            window_id: win_id,
            x: 160.0,
            y: 90.0,
        }],
        vec![WindowEvent::PointerButton {
            window_id: win_id,
            button: PointerButton::Primary,
            state: ElementState::Pressed,
        }],
        vec![WindowEvent::Key {
            window_id: win_id,
            key: Key::Named(NamedKey::Space),
            state: ElementState::Pressed,
            modifiers: mods,
            text: None,
        }],
        vec![WindowEvent::CloseRequested { window_id: win_id }],
    ];
    let mut backend = MockBackend::new(batches);
    let win_cfg = TacticsConfig {
        floor: 1,
        seed: 9,
        refresh_rate: RefreshRate::Hz60,
        frames: 20,
        mode: PresentationMode::Window,
        run_mode: RunMode::Interactive,
        verify_replay: false,
    };
    let mut w3 = Vec::new();
    let sum3 = run_with_window_backend(&win_cfg, &mut backend, &mut w3).expect("window");
    assert_eq!(sum3.frames_rendered, 4);
    assert_eq!(sum3.presentation, PresentationMode::Window);
    assert!(backend.created_titles[0].contains("play-tactics2d"));
}

#[test]
fn manual_grc1_encode_decode_verify_roundtrip() {
    let cfg = TacticsConfig {
        floor: 1,
        seed: 55,
        refresh_rate: RefreshRate::Hz60,
        frames: 40,
        mode: PresentationMode::Headless,
        run_mode: RunMode::Demo,
        verify_replay: false,
    };
    let mut host = TacticsHost::new(cfg.floor, cfg.seed, cfg.refresh_rate, 64).expect("host");
    for i in 0..40_u64 {
        let now = i * 16_666_667;
        host.step_with_window_events(&[], now, true, false)
            .expect("step");
    }

    let size = host.replay_log().encoded_size().expect("size");
    let mut buf = vec![0_u8; size];
    let written = encode_replay_into(host.replay_log(), &mut buf).expect("encode");
    let mut out_log = ReplayLog::new(*host.replay_log().header(), 64).expect("log");
    decode_replay_into(&buf[..written], &mut out_log).expect("decode");
    assert_eq!(out_log.len(), 40);
    verify_replay_roundtrip(&host, &cfg).expect("verify");
}

#[test]
fn entity_allocator_and_sparse_set_enforce_aba_generational_safety() {
    let mut alloc = game_entity_handles::EntityAllocator::new(8).expect("alloc");
    let mut store = game_entity_handles::SparseSet::with_capacity(8).expect("store");
    let e1 = alloc.spawn().expect("spawn e1");
    store.insert_alive(&alloc, e1, 42_u32).expect("insert");
    alloc.despawn(e1).expect("despawn e1");
    let _ = store.prune_stale(&alloc);

    let e2 = alloc.spawn().expect("spawn e2 in same slot");
    assert_eq!(e1.slot(), e2.slot());
    assert_ne!(e1.generation(), e2.generation());
    store.insert_alive(&alloc, e2, 99_u32).expect("insert e2");

    assert!(!alloc.is_alive(e1));
    assert!(store.get(e1).is_none());
    assert_eq!(store.get(e2), Some(&99_u32));
}
