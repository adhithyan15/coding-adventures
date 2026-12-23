//! Integration verification suite for `play-duel2d` (`ITEM-37`).
//!
//! Covers:
//! - `GAP1` `AssetPack` canonical roundtrip & `get_by_path()` asset loading
//! - `GRL1` `RenderList` -> `FinalizedFrame` encode/decode parity & rasterizer determinism
//! - Simulated dual-peer rollback convergence (`latency = 0, 2, 4, 6` -> Peer 0 == Peer 1 == Ground Truth, `rollbacks > 0`)
//! - All 3 handcrafted stages playable and deterministic
//! - `--demo` AI-vs-AI Best-of-3 match completion
//! - ASCII interactive mode, `--script` mode, `GRC1` replay log, and mock window backend

#![forbid(unsafe_code)]

use game_asset_pack::{decode as decode_pack, encode as encode_pack, AssetPack};
use game_render_list::{decode as decode_grl, encode as encode_grl, RenderList};
use game_replay_checkpoint::{decode_replay_into, encode_replay_into, ReplayLog};
use game_rollback_net::{InputFrame, AXIS_COUNT};
use play_duel2d::{
    asset_paths, parse_cli_args_os, run_demo_rollback, run_session, run_with_window_backend,
    verify_asset_pack_security, CliAction, Config, DuelSession, DuelWorld, HostRasterizer,
    InputSource, Mode, VerifiedAssets, DEFAULT_SEED, MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS,
    STAGE_COUNT, VIEW_H, VIEW_W,
};
use std::cell::Cell;
use std::ffi::OsString;
use std::io::Cursor;
use window_core::{
    ElementState, Key, LogicalSize, ModifiersState, NamedKey, PhysicalSize, RenderTarget,
    Win32RenderTarget, Window, WindowAttributes, WindowBackend, WindowError, WindowEvent, WindowId,
};

fn cfg(mode: Mode, stage: u8, frames: u32, latency: u8, input: InputSource) -> Config {
    Config {
        mode,
        stage,
        frames,
        seed: DEFAULT_SEED,
        latency,
        input,
        verify_rollback: latency > 0,
        verify_assets: false,
        ascii_every: 30,
    }
}

#[test]
fn gap1_asset_pack_roundtrip_and_canonical_lookup() {
    let assets = verify_asset_pack_security().expect("verified GAP1 assets");
    assert_eq!(assets.pack.len(), 10);

    // Re-encode and decode into a fresh pack to verify canonical determinism.
    let mut wire2 = vec![0_u8; assets.pack.encoded_size().expect("size")];
    let n = encode_pack(&assets.pack, &mut wire2).expect("encode");
    assert_eq!(&wire2[..n], assets.wire_bytes.as_slice());

    let mut decoded = AssetPack::new(32, 32_768).expect("pack");
    decode_pack(&wire2[..n], &mut decoded).expect("decode");
    assert_eq!(decoded, assets.pack);

    for path in [
        asset_paths::FIGHTER_CFG,
        asset_paths::FIGHTER_PALETTES,
        asset_paths::FIGHTER_SPRITES,
        asset_paths::ARENA_TILESET,
        asset_paths::STAGE1_LVL,
        asset_paths::STAGE2_LVL,
        asset_paths::STAGE3_LVL,
        asset_paths::STAGE1_PALETTE,
        asset_paths::STAGE2_PALETTE,
        asset_paths::STAGE3_PALETTE,
    ] {
        assert!(
            decoded.get_by_path(path).is_some(),
            "missing path {path} in verified pack"
        );
    }
}

#[test]
fn grl1_render_list_roundtrip_and_rasterizer_parity() {
    let assets = VerifiedAssets::build_and_verify().expect("assets");
    let mut world = DuelWorld::new(&assets, 1, DEFAULT_SEED).expect("world");
    for t in 0..40_u64 {
        let f0 = play_duel2d::decide_ai_input(&world, 0);
        let f1 = play_duel2d::decide_ai_input(&world, 1);
        world.step_duel_tick(&[f0, f1]).expect("step");
        assert!(world.tick() == t + 1);
    }

    let mut list_a = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH).expect("list");
    let finalized_a = world.emit_render_list(&mut list_a).expect("emit");
    let digest_a = finalized_a.digest();

    let mut wire = vec![0_u8; finalized_a.wire_len()];
    let written = encode_grl(&finalized_a, &mut wire).expect("encode grl1");

    let mut rast_a = HostRasterizer::new();
    let fb_hash_a = rast_a
        .rasterize(&finalized_a, &assets)
        .expect("rasterize a");

    let mut list_b = RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH).expect("list b");
    let finalized_b = decode_grl(&wire[..written], &mut list_b).expect("decode grl1");
    assert_eq!(finalized_b.digest(), digest_a);

    let mut rast_b = HostRasterizer::new();
    let fb_hash_b = rast_b
        .rasterize(&finalized_b, &assets)
        .expect("rasterize b");
    assert_eq!(fb_hash_a, fb_hash_b);

    let fb = rast_b.framebuffer();
    assert_eq!(fb.data.len(), usize::from(VIEW_W) * usize::from(VIEW_H) * 4);
}

#[test]
fn rollback_converges_across_latencies_with_real_rollbacks() {
    let assets = VerifiedAssets::build_and_verify().expect("assets");
    for latency in [0_u8, 2, 4, 6] {
        let report =
            run_demo_rollback(&assets, 1, DEFAULT_SEED, 240, latency, true).expect("rollback run");
        assert!(report.converged, "latency {latency} failed to converge");
        assert_eq!(report.peer0_sha256, report.ground_truth_sha256);
        assert_eq!(report.peer1_sha256, report.ground_truth_sha256);
        if latency == 0 {
            assert_eq!(report.rollbacks, 0);
            assert_eq!(report.resim_frames, 0);
        } else {
            assert!(
                report.rollbacks > 0,
                "expected real rollbacks at latency={latency}, got 0"
            );
            assert!(
                report.resim_frames > 0,
                "expected real resim_frames at latency={latency}, got 0"
            );
        }
    }
}

#[test]
fn all_three_stages_playable_and_demo_completes_match() {
    let assets = VerifiedAssets::build_and_verify().expect("assets");
    for stage in 1..=STAGE_COUNT {
        let report = run_demo_rollback(&assets, stage, DEFAULT_SEED, 360, 4, true)
            .expect("stage demo rollback");
        assert!(report.converged);
        assert!(report.rollbacks > 0);

        let mut reader = Cursor::new(Vec::<u8>::new());
        let mut out_a = Vec::new();
        let mut out_b = Vec::new();
        let c = cfg(Mode::Headless, stage, 240, 4, InputSource::Demo);
        let sum_a = run_session(&c, &mut reader, &mut out_a).expect("run a");
        let sum_b = run_session(&c, &mut reader, &mut out_b).expect("run b");
        assert_eq!(sum_a, sum_b);
        assert_eq!(out_a, out_b);
        assert!(sum_a.rollback_converged);
        assert!(sum_a.rollbacks > 0);
        assert_ne!(sum_a.fb_hash, 0);
        assert_ne!(sum_a.audio_hash, 0);
        assert_ne!(sum_a.render_hash, 0);
        assert_ne!(sum_a.asset_pack_hash, 0);

        if stage == 1 {
            // Stage 1 demo completes a Best-of-3 match cleanly within 240 frames.
            assert!(
                sum_a.p1_wins == 2 || sum_a.p2_wins == 2,
                "expected completed Best-of-3 match on stage 1 in 240 frames, got p1={} p2={}",
                sum_a.p1_wins,
                sum_a.p2_wins
            );
            assert!(sum_a.winner == "p1" || sum_a.winner == "p2");
        }
    }
}

#[test]
fn interactive_ascii_script_and_grc1_replay_work() {
    // 1. Interactive ASCII session with bounded commands.
    let c = cfg(Mode::Ascii, 2, 120, 0, InputSource::Live);
    let mut reader = Cursor::new(b"R:10 M:4\nB:6 P:6\nq\n".to_vec());
    let mut writer = Vec::new();
    let sum = run_session(&c, &mut reader, &mut writer).expect("ascii interactive");
    let text = String::from_utf8(writer).expect("utf8");
    assert!(text.contains("Sky Pillars"));
    assert!(text.contains("play-duel2d mode=ascii"));
    assert_eq!(sum.frames, 26);

    // 2. --script mode + GRC1 ReplayLog encode/decode roundtrip.
    let CliAction::Run(scfg) = parse_cli_args_os(
        [
            "--mode",
            "headless",
            "--stage",
            "3",
            "--frames",
            "60",
            "--script",
            "R:15 RJ:8 M:6 B:6 P:5",
        ]
        .iter()
        .map(OsString::from),
    )
    .expect("cli") else {
        panic!("expected Run");
    };
    let mut sess = DuelSession::new(scfg.stage, scfg.seed, true).expect("session");
    let InputSource::Script(ref script) = scfg.input else {
        panic!("expected script");
    };
    for f in 0..u64::from(scfg.frames) {
        let p1 = script.buttons_at(f);
        let p2 = InputFrame {
            buttons_mask: 0,
            axes: [0; AXIS_COUNT],
        };
        sess.step_frame_with_inputs(p1, p2).expect("step");
    }
    let log = sess.replay_log();
    assert_eq!(log.len(), 60);
    let mut wire = vec![0_u8; log.encoded_size().expect("size")];
    let written = encode_replay_into(log, &mut wire).expect("encode grc1");
    let mut decoded_log = ReplayLog::new(*log.header(), log.capacity()).expect("log");
    decode_replay_into(&wire[..written], &mut decoded_log).expect("decode grc1");
    assert_eq!(decoded_log.len(), 60);
}

struct MockWindow {
    id: WindowId,
}

impl Window for MockWindow {
    fn id(&self) -> WindowId {
        self.id
    }
    fn logical_size(&self) -> LogicalSize {
        LogicalSize::new(640.0, 360.0)
    }
    fn physical_size(&self) -> PhysicalSize {
        PhysicalSize::new(640, 360)
    }
    fn scale_factor(&self) -> f64 {
        1.0
    }
    fn set_title(&self, _title: &str) -> Result<(), WindowError> {
        Ok(())
    }
    fn request_redraw(&self) -> Result<(), WindowError> {
        Ok(())
    }
    fn set_visible(&self, _visible: bool) -> Result<(), WindowError> {
        Ok(())
    }
    fn render_target(&self) -> RenderTarget {
        RenderTarget::Win32(Win32RenderTarget { hwnd: 1 })
    }
}

struct MockBackend {
    step: Cell<u32>,
}

impl WindowBackend for MockBackend {
    type Window = MockWindow;

    fn backend_name(&self) -> &'static str {
        "duel-mock"
    }

    fn create_window(&mut self, _attrs: WindowAttributes) -> Result<Self::Window, WindowError> {
        Ok(MockWindow { id: WindowId(1) })
    }

    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        let s = self.step.get();
        self.step.set(s + 1);
        let id = WindowId(1);
        let mut events = Vec::new();
        match s {
            0 => events.push(WindowEvent::Key {
                window_id: id,
                key: Key::Named(NamedKey::ArrowRight),
                state: ElementState::Pressed,
                modifiers: ModifiersState::default(),
                text: None,
            }),
            5 => events.push(WindowEvent::Key {
                window_id: id,
                key: Key::Character("j".to_string()),
                state: ElementState::Pressed,
                modifiers: ModifiersState::default(),
                text: None,
            }),
            15 => events.push(WindowEvent::CloseRequested { window_id: id }),
            _ => {}
        }
        Ok(events)
    }
}

#[test]
fn mock_window_backend_executes_cleanly() {
    let c = Config {
        mode: Mode::Window,
        stage: 1,
        frames: 30,
        seed: DEFAULT_SEED,
        latency: 0,
        input: InputSource::Live,
        verify_rollback: false,
        verify_assets: false,
        ascii_every: 30,
    };
    let mut backend = MockBackend { step: Cell::new(0) };
    let mut out = Vec::new();
    let sum = run_with_window_backend(&c, &mut backend, &mut out, false).expect("window run");
    assert_eq!(sum.mode, "window");
    assert_eq!(sum.frames, 15);
    assert_ne!(sum.fb_hash, 0);
}
