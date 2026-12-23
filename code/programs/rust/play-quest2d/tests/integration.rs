use play_quest2d::{
    dialogue_nodes, parse_cli_args_os, quest_counters, quest_flags, render_world_ascii,
    run_session, verify_asset_pack_security, verify_quest_pack_security, CliAction, Config,
    HostRasterizer, InputSource, Mode, QuestWorld, VerifiedAssets, BTN_DOWN, BTN_INTERACT, BTN_UP,
    DEFAULT_SEED, MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS,
};
use std::ffi::OsString;

#[test]
fn gap1_and_gdq1_assets_verify_cleanly() {
    let assets = verify_asset_pack_security().expect("GAP1 verification should pass");
    assert_eq!(assets.regions.len(), 3);
    assert!(assets.gap1_wire_bytes > 0);
    assert!(assets.gdq1_wire_bytes > 0);

    let quests = verify_quest_pack_security().expect("GDQ1 verification should pass");
    assert!(quests.dialogue_graph.node_count() >= 10);
}

#[test]
fn demo_region1_reaches_victory_and_is_bit_identical() {
    let cfg = Config {
        mode: Mode::Headless,
        region: 1,
        frames: 180,
        seed: DEFAULT_SEED,
        input: InputSource::Demo,
        verify_replay: true,
        verify_render_list: true,
        verify_assets: true,
        verify_quests: true,
        ascii_every: 30,
    };

    let run1 = run_session(&cfg).expect("first demo run should succeed");
    let run2 = run_session(&cfg).expect("second demo run should succeed");

    assert_eq!(run1, run2, "runs must be bit-identical");
    assert!(
        run1.victory,
        "180-frame demo from region 1 must reach victory"
    );
    assert_eq!(run1.ending_region, 3);
    assert_eq!(run1.shards_collected, 2);
    assert!(run1.guardian_defeated);
    assert!(run1.replay_verified);
    assert!(run1.render_list_verified);
    assert!(run1.replay_wire_bytes > 0);
}

#[test]
fn demo_region2_and_region3_reach_victory() {
    for (region, frames) in [(2u8, 180u32), (3u8, 120u32)] {
        let cfg = Config {
            mode: Mode::Headless,
            region,
            frames,
            seed: DEFAULT_SEED,
            input: InputSource::Demo,
            verify_replay: true,
            verify_render_list: false,
            verify_assets: false,
            verify_quests: false,
            ascii_every: 30,
        };
        let summary = run_session(&cfg).expect("region demo should succeed");
        assert!(summary.victory, "region {region} demo must reach victory");
        assert!(summary.replay_verified);
    }
}

#[test]
fn dialogue_and_hud_menulist_navigation_work() {
    let assets = VerifiedAssets::load_verified().expect("assets");
    let mut world = QuestWorld::new(assets.clone(), 1, DEFAULT_SEED).expect("world");

    // Start Elder dialogue directly and test MenuList navigation
    world
        .dialogue
        .start(
            &world.assets.dialogue_graph,
            dialogue_nodes::ELDER_ENTRY,
            &world.quest,
        )
        .expect("start elder dialogue");

    // Step tick with BTN_INTERACT near Elder after resetting dialogue
    world.dialogue = dialogue_quest_vm::DialogueRunner::new();
    // Move hero adjacent to Elder (6, 5)
    if let Some(body) = world.bodies.get_mut(world.hero_id) {
        body.x = 6 * 16 * 256;
        body.y = 6 * 16 * 256;
    }
    world.step_tick(BTN_INTERACT).expect("open dialogue");
    assert!(world.dialogue.active_node().is_some());
    assert!(world.choice_menu.is_some());

    // Move down then back up in MenuList
    world.step_tick(BTN_DOWN).expect("move down");
    assert_eq!(
        world.choice_menu.as_ref().map(|m| m.selected_index()),
        Some(1)
    );
    world.step_tick(BTN_UP).expect("move up");
    assert_eq!(
        world.choice_menu.as_ref().map(|m| m.selected_index()),
        Some(0)
    );

    // Emit render list with HUD + Dialogue Panel + MenuList and rasterize
    let mut rl =
        game_render_list::RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH).expect("rl");
    let frame = world.emit_render_list(&mut rl).expect("emit render list");
    let mut rast = HostRasterizer::new();
    let fb_hash = rast.rasterize(&frame, &assets).expect("rasterize");
    assert_ne!(fb_hash, 0);

    // Confirm choice 0 (Accept Quest)
    world.step_tick(BTN_INTERACT).expect("confirm choice 0");
    assert!(world
        .quest
        .flag(quest_flags::FLAG_ELDER_SPOKEN)
        .expect("flag"));
    assert!(world
        .quest
        .flag(quest_flags::FLAG_VILLAGE_GATE_OPEN)
        .expect("gate flag"));
    assert_eq!(
        world
            .quest
            .counter(quest_counters::COUNTER_NPCS_HELPED)
            .expect("counter"),
        1
    );
}

#[test]
fn ascii_renderer_and_cli_parsing_work() {
    let assets = VerifiedAssets::load_verified().expect("assets");
    let world = QuestWorld::new(assets, 1, DEFAULT_SEED).expect("world");
    let ascii = render_world_ascii(&world).expect("ascii render");
    assert!(ascii.contains("QUEST2D R1"));

    let action = parse_cli_args_os([
        OsString::from("--mode"),
        OsString::from("headless"),
        OsString::from("--region"),
        OsString::from("2"),
        OsString::from("--frames"),
        OsString::from("120"),
        OsString::from("--demo"),
        OsString::from("--verify-replay"),
    ])
    .expect("cli parse");
    assert!(matches!(action, CliAction::Run(_)));
}
