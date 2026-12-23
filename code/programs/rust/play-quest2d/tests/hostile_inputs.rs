use play_quest2d::{
    parse_cli_args_os, parse_script, quest_flags, read_line_bounded, sanitize_echo, CliError,
    HostError, HostRasterizer, QuestSimError, QuestWorld, VerifiedAssets, DEFAULT_SEED, MAX_ARGS,
    MAX_ARG_BYTES, MAX_LINE_DRAIN_BYTES, MAX_RENDER_CLIP_DEPTH, MAX_RENDER_COMMANDS,
    MAX_SCRIPT_BYTES, VIEW_H, VIEW_W,
};
use std::ffi::OsString;
use std::io::Cursor;

#[test]
fn cwe20_cli_rejects_invalid_flags_and_bounds() {
    assert!(matches!(
        parse_cli_args_os([OsString::from("--bogus")]),
        Err(CliError::UnknownFlag(_))
    ));
    assert!(matches!(
        parse_cli_args_os([OsString::from("--region"), OsString::from("9")]),
        Err(CliError::InvalidRegion(_))
    ));
    assert!(matches!(
        parse_cli_args_os([OsString::from("--frames"), OsString::from("0")]),
        Err(CliError::InvalidFrames(_))
    ));
    assert!(matches!(
        parse_cli_args_os([OsString::from("--mode"), OsString::from("invalid")]),
        Err(CliError::InvalidMode(_))
    ));
    assert!(matches!(
        parse_cli_args_os([
            OsString::from("--demo"),
            OsString::from("--script"),
            OsString::from("R:1")
        ]),
        Err(CliError::ConflictingInputFlags)
    ));

    let too_many: Vec<OsString> = (0..=MAX_ARGS).map(|_| OsString::from("--demo")).collect();
    assert!(matches!(
        parse_cli_args_os(too_many),
        Err(CliError::TooManyArguments)
    ));

    let huge = "a".repeat(MAX_ARG_BYTES + 1);
    assert!(matches!(
        parse_cli_args_os([OsString::from(huge)]),
        Err(CliError::ArgumentTooLong)
    ));
}

#[test]
fn cwe22_asset_path_traversal_is_blocked() {
    assert!(game_asset_pack::validate_asset_path("../secret.bin").is_err());
    assert!(game_asset_pack::validate_asset_path("/etc/passwd").is_err());
    assert!(game_asset_pack::validate_asset_path("maps\\region_1.map").is_err());
}

#[test]
fn cwe117_control_characters_are_sanitized() {
    let dirty = "bad\n\r\x1b[31mflag";
    let clean = sanitize_echo(dirty);
    assert!(!clean.contains('\n'));
    assert!(!clean.contains('\r'));
    assert!(!clean.contains('\x1b'));
}

#[test]
fn cwe190_sim_tick_u64_max_does_not_overflow_in_debug_mode() {
    let assets = VerifiedAssets::load_verified().expect("assets");
    let mut world = QuestWorld::new(assets, 1, DEFAULT_SEED).expect("world");
    world.sim_tick = u64::MAX;
    world
        .step_tick(0)
        .expect("step_tick at u64::MAX must wrap cleanly without debug overflow panic");
    assert_eq!(world.sim_tick, 0);
}

#[test]
fn cwe345_corrupt_qst1_snapshot_rejected_atomically() {
    let assets = VerifiedAssets::load_verified().expect("assets");
    let mut world = QuestWorld::new(assets, 1, DEFAULT_SEED).expect("world");
    let before_digest = world.state_digest();

    let mut snap = Vec::new();
    world.save_state(&mut snap).expect("save");
    // Corrupt trailing SHA-256 byte inside embedded GDQ1 payload
    let last = snap.len() - 1;
    snap[last] ^= 0xFF;

    let res = world.load_state(&snap);
    assert!(res.is_err());
    assert_eq!(world.state_digest(), before_digest);
    assert!(matches!(
        world.load_state(b"BAD!"),
        Err(QuestSimError::InvalidSnapshot(_))
    ));
}

#[test]
fn cwe400_and_cwe835_bounded_script_and_stdin_flood_rejected() {
    let oversized_script = "R:1 ".repeat(MAX_SCRIPT_BYTES);
    assert!(parse_script(&oversized_script).is_err());
    assert!(parse_script("").is_err());

    let flood = vec![b'A'; MAX_LINE_DRAIN_BYTES + 1024];
    let mut cursor = Cursor::new(flood);
    let mut line = String::new();
    let res = read_line_bounded(&mut cursor, &mut line);
    assert!(matches!(res, Err(HostError::InputFlood)));
}

#[test]
fn cwe190_intersect_rect_handles_i32_min_without_underflow() {
    let assets = VerifiedAssets::load_verified().expect("assets");
    let mut rl =
        game_render_list::RenderList::new(MAX_RENDER_COMMANDS, MAX_RENDER_CLIP_DEPTH).expect("rl");
    rl.begin_frame(1, VIEW_W, VIEW_H).expect("begin");
    rl.push_clip(0, 0, game_render_list::IntRect::new(20, 20, 100, 100))
        .expect("push clip");
    rl.fill_rect(
        0,
        1,
        game_render_list::IntRect::new(i32::MIN, i32::MIN, 10, 10),
        0xFF_00_00_FF,
    )
    .expect("fill rect");
    rl.pop_clip(0, 2).expect("pop clip");
    let frame = rl.finalize().expect("finalize");
    let mut rast = HostRasterizer::new();
    let hash = rast
        .rasterize(&frame, &assets)
        .expect("rasterize must not underflow on i32::MIN");
    assert_ne!(hash, 0);
}

#[test]
fn cwe345_load_state_with_invalid_region_preserves_state_atomically() {
    let assets = VerifiedAssets::load_verified().expect("assets");
    let mut world = QuestWorld::new(assets.clone(), 1, DEFAULT_SEED).expect("world");
    let before_digest = world.state_digest();

    // Build a snapshot with different quest flags and invalid region_id = 9
    let mut other = QuestWorld::new(assets, 1, DEFAULT_SEED).expect("other");
    other
        .quest
        .set_flag(quest_flags::FLAG_ELDER_SPOKEN, true)
        .expect("set flag");
    let mut snap = Vec::new();
    other.save_state(&mut snap).expect("save");
    snap[4] = 9; // invalid region_id

    let res = world.load_state(&snap);
    assert!(res.is_err(), "invalid region_id must fail");
    assert_eq!(
        world.state_digest(),
        before_digest,
        "load_state must leave QuestWorld untouched on Err"
    );
}
