//! Integration tests: deterministic replay parity, stage completion, brick
//! composition (coyote time, jump buffer, one-way drop-through, springs,
//! checkpoints), and every presentation mode (headless, ASCII, window).

use play_platformer2d::script::{BUTTON_DOWN, BUTTON_JUMP, BUTTON_RIGHT};
use play_platformer2d::{
    autopilot_buttons, parse_script, parse_stage, run_session, run_with_window_backend, Config,
    Game, InputSource, Mode, PlayerIntent, PlayerState, RunSummary, Session, DEFAULT_SEED,
    MAX_ENTITIES, VIEW_H, VIEW_W,
};
use std::cell::RefCell;
use std::io::Cursor;
use std::process::Command;
use window_core::{
    ElementState, Key, LogicalSize, ModifiersState, NamedKey, PhysicalSize, RenderTarget,
    Win32RenderTarget, Window, WindowAttributes, WindowBackend, WindowError, WindowEvent, WindowId,
};

fn config(mode: Mode, stage: u8, frames: u32, input: InputSource) -> Config {
    Config {
        mode,
        stage,
        frames,
        seed: DEFAULT_SEED,
        input,
        ascii_every: 60,
    }
}

fn headless(stage: u8, frames: u32, input: InputSource) -> (RunSummary, String) {
    let mut out = Vec::new();
    let summary = run_session(
        &config(Mode::Headless, stage, frames, input),
        &mut Cursor::new(Vec::new()),
        &mut out,
    )
    .expect("session");
    (summary, String::from_utf8(out).expect("utf8"))
}

#[test]
fn demo_clears_stage_1_deterministically_with_zero_deaths() {
    let (a, out_a) = headless(1, 900, InputSource::Demo);
    let (b, out_b) = headless(1, 900, InputSource::Demo);
    assert!(a.cleared, "demo must clear stage 1: {out_a}");
    assert_eq!(a.deaths, 0);
    assert_eq!(a.player_state, "cleared");
    assert!(a.clear_tick.is_some_and(|t| t < 900));
    assert_eq!(a, b, "bit-identical summaries across runs");
    assert_eq!(out_a, out_b);
}

#[test]
fn every_stage_is_completable_by_the_deterministic_autopilot() {
    for stage in 1..=3u8 {
        let (s, out) = headless(stage, 1_800, InputSource::Demo);
        assert!(s.cleared, "stage {stage} must be completable: {out}");
        assert!(s.coins > 0, "stage {stage} collects coins");
    }
}

#[test]
fn identical_inputs_give_bit_identical_framebuffers_and_state() {
    let script = parse_script("R:40 RJ:18 R:30 N:6 RJ:24 R:60 L:10 RJ:12").expect("script");
    let run = || {
        let mut s = Session::new(2, 99).expect("session");
        for f in 0..script.total_frames() {
            s.step_frame(script.buttons_at(f)).expect("frame");
        }
        let hash = s.render().expect("render");
        (
            hash,
            s.renderer().framebuffer().data.clone(),
            s.game().state_hash(),
            s.game().audio_hash(),
            s.game().body().x,
        )
    };
    let a = run();
    let b = run();
    assert_eq!(a.0, b.0);
    assert!(a.1 == b.1, "framebuffer bytes must match exactly");
    assert_eq!((a.2, a.3, a.4), (b.2, b.3, b.4));
}

#[test]
fn different_inputs_diverge() {
    let (a, _) = headless(1, 120, InputSource::Demo);
    let (b, _) = headless(
        1,
        120,
        InputSource::Script(parse_script("L:120").expect("script")),
    );
    assert_ne!(a.state_hash, b.state_hash);
    assert_ne!(a.player_px, b.player_px);
}

#[test]
fn spring_launch_and_checkpoint_respawn_are_exercised() {
    let mut s2 = Session::new(2, 1).expect("s2");
    for _ in 0..700 {
        let b = autopilot_buttons(s2.game());
        s2.step_frame(b).expect("frame");
    }
    assert!(s2.game().stats().springs >= 1, "stage 2 uses springs");

    let mut s3 = Session::new(3, 1).expect("s3");
    for _ in 0..1_200 {
        let b = autopilot_buttons(s3.game());
        s3.step_frame(b).expect("frame");
    }
    assert!(s3.game().stats().checkpoints >= 1, "stage 3 checkpoints");
    assert!(s3.game().cleared());
}

fn tiny(rows: &[&str]) -> Game {
    let stage = parse_stage("tiny", rows).expect("tiny stage");
    Game::from_stage(9, stage, 5).expect("game")
}

fn settle(g: &mut Game) {
    for _ in 0..30 {
        g.step(PlayerIntent::default()).expect("settle");
    }
    assert!(g.body().grounded);
}

#[test]
fn one_way_planks_support_and_drop_through() {
    let mut g = tiny(&["", "", "P.......G", "---------", "", "", "#########"]);
    settle(&mut g);
    let on_plank_y = g.body().y;
    for _ in 0..20 {
        g.step(PlayerIntent::default()).expect("idle");
    }
    assert_eq!(g.body().y, on_plank_y, "plank supports the player");
    for _ in 0..30 {
        g.step(PlayerIntent::from_buttons(BUTTON_DOWN, 0))
            .expect("drop");
    }
    assert!(
        g.body().y > on_plank_y + 16 * 256,
        "drop-through falls below"
    );
}

#[test]
fn jump_buffer_fires_on_landing() {
    let mut g = tiny(&["", "", "", "", "", "P.......G", "#########"]);
    settle(&mut g);
    // Jump, release, then press again just before touching down.
    g.step(PlayerIntent::from_buttons(BUTTON_JUMP, BUTTON_JUMP))
        .expect("jump");
    let mut buffered_jump = false;
    for t in 0..200 {
        let b = g.body();
        let near_ground = b.vy > 0 && b.y > (6 * 16 - 14 - 6) * 256;
        let intent = if near_ground && !buffered_jump {
            buffered_jump = true;
            PlayerIntent::from_buttons(BUTTON_JUMP, BUTTON_JUMP)
        } else {
            PlayerIntent::default()
        };
        let ev = g.step(intent).expect("step");
        if buffered_jump && ev.jumped {
            assert!(t > 0);
            return;
        }
    }
    panic!("buffered jump never fired");
}

#[test]
fn coyote_time_allows_late_jump_off_a_ledge() {
    let mut g = tiny(&["", "", "", "P...G", "##...", "", "", "", "#####"]);
    settle(&mut g);
    let mut left_ledge_at = None;
    for t in 0..120u32 {
        let airborne = !g.body().grounded;
        if airborne && left_ledge_at.is_none() {
            left_ledge_at = Some(t);
        }
        let late = left_ledge_at.is_some_and(|l| t == l + 2);
        let intent = if late {
            PlayerIntent::from_buttons(BUTTON_RIGHT | BUTTON_JUMP, BUTTON_JUMP)
        } else {
            PlayerIntent::from_buttons(BUTTON_RIGHT, 0)
        };
        let ev = g.step(intent).expect("step");
        if late {
            assert!(ev.jumped, "coyote window should allow the late jump");
            return;
        }
    }
    panic!("never left the ledge");
}

#[test]
fn ascii_mode_prints_periodic_frames_and_summary() {
    let mut out = Vec::new();
    let s = run_session(
        &config(Mode::Ascii, 1, 120, InputSource::Demo),
        &mut Cursor::new(Vec::new()),
        &mut out,
    )
    .expect("ascii");
    let text = String::from_utf8(out).expect("utf8");
    assert_eq!(text.matches("Stage 1: Sunlit Meadow |").count(), 2);
    assert!(text.contains('@'));
    assert!(text.contains("mode=ascii"));
    assert_eq!(s.frames, 120);
}

#[test]
fn interactive_ascii_executes_script_lines() {
    let mut out = Vec::new();
    let input = b"R:30\n\nRJ:10\nbogus!\nq\n".to_vec();
    let s = run_session(
        &config(Mode::Ascii, 1, 600, InputSource::Live),
        &mut Cursor::new(input),
        &mut out,
    )
    .expect("interactive");
    let text = String::from_utf8(out).expect("utf8");
    assert_eq!(s.frames, 41);
    assert!(text.contains("error: input script step 0"));
    assert!(text.contains("input=live"));
}

// ---------------------------------------------------------------------------
// Mock window backend (exercises the full window path on every OS)
// ---------------------------------------------------------------------------

struct MockWindow {
    title: RefCell<String>,
}

impl Window for MockWindow {
    fn id(&self) -> WindowId {
        WindowId(1)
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
    fn request_redraw(&self) -> Result<(), WindowError> {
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
        RenderTarget::Win32(Win32RenderTarget { hwnd: 0 })
    }
}

struct ScriptedBackend {
    frame: u32,
    close_at: u32,
}

fn key(key: Key, state: ElementState) -> WindowEvent {
    WindowEvent::Key {
        window_id: WindowId(1),
        key,
        state,
        modifiers: ModifiersState::default(),
        text: None,
    }
}

impl WindowBackend for ScriptedBackend {
    type Window = MockWindow;
    fn backend_name(&self) -> &'static str {
        "scripted-mock"
    }
    fn create_window(&mut self, attributes: WindowAttributes) -> Result<MockWindow, WindowError> {
        Ok(MockWindow {
            title: RefCell::new(attributes.title),
        })
    }
    fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
        let f = self.frame;
        self.frame += 1;
        let mut ev = Vec::new();
        match f {
            0 => ev.push(key(Key::Named(NamedKey::ArrowRight), ElementState::Pressed)),
            20 => ev.push(key(Key::Named(NamedKey::Space), ElementState::Pressed)),
            32 => ev.push(key(Key::Named(NamedKey::Space), ElementState::Released)),
            _ => {}
        }
        if f == self.close_at {
            ev.push(WindowEvent::CloseRequested {
                window_id: WindowId(1),
            });
        }
        Ok(ev)
    }
}

#[test]
fn window_mode_drives_the_game_from_keyboard_events() {
    let run = || {
        let mut backend = ScriptedBackend {
            frame: 0,
            close_at: 90,
        };
        let mut out = Vec::new();
        let s = run_with_window_backend(
            &config(Mode::Window, 1, 1_000, InputSource::Live),
            &mut backend,
            &mut out,
            false,
        )
        .expect("window run");
        (s, String::from_utf8(out).expect("utf8"))
    };
    let (a, text) = run();
    let (b, _) = run();
    assert_eq!(a.frames, 90, "close request ends the session");
    assert!(a.player_px.0 > 100, "right arrow moved the player: {text}");
    assert!(a.jumps >= 1, "space jumped");
    assert!(text.contains("mode=window"));
    assert_eq!(a, b, "window path is deterministic with synthetic time");
}

#[test]
fn window_mode_demo_and_quit_key() {
    struct QuitBackend(u32);
    impl WindowBackend for QuitBackend {
        type Window = MockWindow;
        fn backend_name(&self) -> &'static str {
            "quit-mock"
        }
        fn create_window(&mut self, a: WindowAttributes) -> Result<MockWindow, WindowError> {
            Ok(MockWindow {
                title: RefCell::new(a.title),
            })
        }
        fn pump_events(&mut self) -> Result<Vec<WindowEvent>, WindowError> {
            self.0 += 1;
            Ok(if self.0 == 50 {
                vec![key(Key::Character("q".into()), ElementState::Pressed)]
            } else {
                Vec::new()
            })
        }
    }
    let mut out = Vec::new();
    let s = run_with_window_backend(
        &config(Mode::Window, 1, 500, InputSource::Demo),
        &mut QuitBackend(0),
        &mut out,
        false,
    )
    .expect("demo window");
    assert_eq!(s.frames, 49);
    assert_eq!(s.input, "demo");
}

#[test]
fn framebuffer_is_fixed_viewport_and_entities_bounded() {
    let mut s = Session::new(3, 4).expect("session");
    for _ in 0..300 {
        let b = autopilot_buttons(s.game());
        s.step_frame(b).expect("frame");
        assert!(s.game().entity_count() <= MAX_ENTITIES);
    }
    let _ = s.render().expect("render");
    let fb = s.renderer().framebuffer();
    assert_eq!(
        (fb.width, fb.height),
        (u32::from(VIEW_W), u32::from(VIEW_H))
    );
    assert_eq!(fb.data.len(), 320 * 180 * 4);
    assert_ne!(s.game().player_state(), PlayerState::Hurt { ticks_left: 0 });
}

#[test]
fn simulation_modules_contain_no_floating_point() {
    for (name, src) in [
        ("game.rs", include_str!("../src/game.rs")),
        ("stages.rs", include_str!("../src/stages.rs")),
        ("script.rs", include_str!("../src/script.rs")),
        ("demo.rs", include_str!("../src/demo.rs")),
        ("art.rs", include_str!("../src/art.rs")),
    ] {
        for ty in ["f32", "f64"] {
            assert!(!src.contains(ty), "{name} must not use {ty}");
        }
    }
}

#[test]
fn binary_headless_demo_output_is_deterministic() {
    let exe = env!("CARGO_BIN_EXE_play-platformer2d");
    let run = || {
        Command::new(exe)
            .args([
                "--mode", "headless", "--stage", "1", "--frames", "180", "--demo",
            ])
            .output()
            .expect("spawn")
    };
    let a = run();
    let b = run();
    assert!(a.status.success());
    assert_eq!(a.stdout, b.stdout);
    let text = String::from_utf8_lossy(&a.stdout);
    assert!(text.starts_with("play-platformer2d mode=headless input=demo stage=1"));
    assert!(text.contains("frames=180 ticks=180"));
    assert!(text.contains("fb_hash=0x"));
}

#[test]
fn binary_help_and_version() {
    let exe = env!("CARGO_BIN_EXE_play-platformer2d");
    let help = Command::new(exe).arg("--help").output().expect("help");
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("USAGE"));
    let ver = Command::new(exe)
        .arg("--version")
        .output()
        .expect("version");
    assert!(String::from_utf8_lossy(&ver.stdout).starts_with("play-platformer2d 0.1.0"));
}
